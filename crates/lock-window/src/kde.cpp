// SPDX-FileCopyrightText: 2004 Chris Howells <howells@kde.org>
// SPDX-FileCopyrightText: 2011, 2015, 2016 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2017, 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2023 Janet Blackquill <uhhadd@gmail.com>
// SPDX-FileCopyrightText: 2026 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
#include "types.h"
#include "saphirre-lock-window/src/main.cxx.h"
#include <KConfigGroup>
#include <KConfigLoader>
#include <KConfigPropertyMap>
#include <KCrash>
#include <KLocalizedQmlContext>
#include <KLocalizedString>
#include <KPackage/PackageLoader>
#include <KProtocolInfo>
#include <KScreenDpms/Dpms>
#include <KSharedConfig>
#include <KUser>
#include <LayerShellQt/Window>
#include <PlasmaQuick/PlasmaQuick>
#include <QClipboard>
#include <QDBusConnection>
#include <QFile>
#include <QGuiApplication>
#include <QKeyEvent>
#include <QMimeData>
#include <QNetworkAccessManager>
#include <QQmlContext>
#include <QQmlNetworkAccessManagerFactory>
#include <QQmlProperty>
#include <QQuickItem>
#include <QRangeModel>
#include <QScreen>
#include <QTimer>
#include <csignal>
#include <sys/signalfd.h>
#include <unistd.h>

static PamAuthenticators *auth;

void PamAuthenticator::tryUnlock() { start(); }
void PamAuthenticator::respond(const QByteArray &bytes) { answer(int(kind), {reinterpret_cast<const uint8_t *>(bytes.constData()), size_t(bytes.size())}); }
void PamAuthenticator::cancel() { stop(int(kind)); }
void PamAuthenticators::startAuthenticating() { start(); }
void PamAuthenticators::stopAuthenticating() { stop(-1); }
void PamAuthenticators::cancel() { stop(selected); }
bool PamAuthenticators::unlocked() const { return ::unlocked(); }
void PamAuthenticators::respond(const QByteArray &bytes) { methods[selected].respond(bytes); }
void PamAuthenticators::choose(Authenticator value) { if (int(value) != selected) select(int(value)); }

void watch(int kind, int fd)
{
    auto &reader = auth->methods[kind].reader;
    if (reader) {
        reader->setEnabled(false);
        reader->deleteLater();
        reader = nullptr;
    }
    if (fd < 0) return;
    reader = new QSocketNotifier(fd, QSocketNotifier::Read, auth);
    QObject::connect(reader, &QSocketNotifier::activated, reader, [kind] { received(kind); });
}

void retry(int kind, uint64_t generation, int millis)
{
    QTimer::singleShot(millis, auth, [=] { expired(kind, generation); });
}

void changed(int kind, Change change, unsigned value, const QString &text)
{
    auto &a = *auth;
    auto &m = a.methods[kind];
    const bool active = kind == a.selected;
    const auto what = active ? PamAuthenticator::None : m.kind;
    auto hadPrompt = [&] {
        if (!a.prompted) { a.prompted = true; Q_EMIT a.hadPromptChanged(); }
    };
    switch (change) {
    case Change::Chosen:
        a.selected = kind;
        // QML hears of it before the rest changes, as with KDE's.
        if (!active) Q_EMIT a.authenticatorChanged();
        a.prompted = a.running = false;
        m.functional = true;
        Q_EMIT a.hadPromptChanged();
        Q_EMIT a.stateChanged();
        Q_EMIT a.promptChanged();
        Q_EMIT a.promptForSecretChanged();
        Q_EMIT a.infoMessageChanged();
        Q_EMIT a.errorMessageChanged();
        Q_EMIT a.busyChanged();
        a.running = true;
        Q_EMIT a.stateChanged();
        break;
    case Change::State: a.running = value; Q_EMIT a.stateChanged(); break;
    case Change::Ready:
        if (!m.ready) { m.ready = true; Q_EMIT m.readyChanged(); }
        break;
    case Change::Busy:
        if (m.working != bool(value)) {
            m.working = value;
            Q_EMIT m.busyChanged();
            if (active) Q_EMIT a.busyChanged();
        }
        break;
    case Change::Answered:
        if (active) hadPrompt();
        break;
    case Change::Secret:
        m.MaskedPrompt(text);
        if (active) { hadPrompt(); Q_EMIT a.promptForSecretChanged(); }
        break;
    case Change::Question:
        m.Prompt(text);
        if (active) { hadPrompt(); Q_EMIT a.promptChanged(); }
        break;
    case Change::Info:
        m.InfoMessage(text);
        if (active) Q_EMIT a.infoMessageChanged();
        else if (kind) { hadPrompt(); Q_EMIT a.noninteractiveInfo(what, &m); }
        break;
    case Change::Error:
        m.ErrorMessage(text);
        if (active) Q_EMIT a.errorMessageChanged();
        else if (kind) Q_EMIT a.noninteractiveError(what, &m);
        break;
    case Change::Delay:
        m.delay = true;
        Q_EMIT m.inPasswordDelayChanged();
        if (active) Q_EMIT a.inPasswordDelayChanged();
        m.StartFailedDelay(value);
        if (active || kind) Q_EMIT a.loginFailedDelayStarted(what, &m, value);
        break;
    case Change::Failed:
    case Change::Absent:
    case Change::Clear:
        if (m.delay) {
            m.delay = false;
            Q_EMIT m.inPasswordDelayChanged();
            if (active) Q_EMIT a.inPasswordDelayChanged();
        }
        if (change == Change::Absent) { m.functional = false; Q_EMIT m.availableChanged(); }
        if (change == Change::Failed) {
            Q_EMIT m.failed();
            if (active || kind) Q_EMIT a.failed(what, &m);
        }
        if (change == Change::Clear) {
            m.question.clear(); m.secret.clear(); m.error.clear(); m.info.clear();
            if (m.ready) { m.ready = false; Q_EMIT m.readyChanged(); }
        }
        break;
    case Change::Types: a.finger = value; Q_EMIT a.authenticatorTypesChanged(); break;
    case Change::Success:
        m.success = true;
        Q_EMIT m.succeeded();
        Q_EMIT a.succeeded();
        // Give a working theme time for its animation. A broken handler cannot keep the user out.
        // Without any question it was no person yet: the theme shows a button.
        if (a.prompted) QTimer::singleShot(1500, qApp, [] { QCoreApplication::exit(0); });
        break;
    }
}

template<> struct QRangeModel::RowOptions<Descriptor> {
    static constexpr auto rowCategory = QRangeModel::RowCategory::MultiRoleItem;
};

static void registerTypes(Windows *windows, unsigned enabled, bool show)
{
    constexpr auto uri = "org.kde.kscreenlocker";
    qmlRegisterUncreatableType<PamAuthenticator>(uri, 1, 0, "Authenticator", "Enum only");
    qmlRegisterUncreatableType<PamAuthenticators>(uri, 1, 0, "Authenticators", "Use authenticator");
    qmlRegisterType<ActiveScreenMonitor>(uri, 1, 0, "ActiveScreenMonitor");
    qmlRegisterSingletonInstance(uri, 1, 0, "LockscreenState", &windows->state);
    const QString icons[] = {"input-keyboard", "fingerprint", "secure-card", "edit-image-face-detect", "database-change-key"};
    const QString names[] = {i18nc("authentication type in unlock dialogs", "Password"), i18nc("authentication type in unlock dialogs", "Fingerprint"),
        i18nc("authentication type in unlock dialogs", "Smartcard"), i18nc("authentication type in unlock dialogs - facial authentication", "Face"),
        i18nc("authentication type in unlock dialogs - universal 2 factor authentication (yubikey etc)", "Universal 2 Factor")};
    std::vector<std::shared_ptr<Descriptor>> rows;
    for (int i : {0, 2, 1, 3, 4}) {
        auto &m = auth->methods[i];
        m.kind = PamAuthenticator::NoninteractiveAuthenticatorType(i);
        QQmlEngine::setObjectOwnership(&m, QQmlEngine::CppOwnership);
        if (!(enabled & (1u << i))) continue;
        auto row = std::make_shared<Descriptor>();
        row->type = PamAuthenticators::Authenticator(i);
        row->icon = icons[i] + "-symbolic";
        row->field = i == 0 || i == 2;
        row->show = i || show;
        row->tooltip = names[i];
        QObject::connect(&m, &PamAuthenticator::availableChanged, row.get(), [d = row.get(), i] {
            // Without a reader next to the password, nothing is wrong with the password.
            if (auth->selected != i) return;
            d->functional = false;
            Q_EMIT d->functionalChanged();
        });
        rows.push_back(row);
    }
    auto *model = new QRangeModel(std::move(rows), windows);
    model->setAutoConnectPolicy(QRangeModel::AutoConnectPolicy::Full);
    qmlRegisterSingletonInstance(uri, 1, 0, "AuthenticatorModel", model);
}

// As in Plasma, QML may fetch local resources only.
class Local : public QNetworkAccessManager {
public:
    using QNetworkAccessManager::QNetworkAccessManager;
    QNetworkReply *createRequest(Operation op, const QNetworkRequest &request, QIODevice *data) override {
        const auto scheme = request.url().scheme();
        if (!KProtocolInfo::isKnownProtocol(scheme) || KProtocolInfo::protocolClass(scheme).compare(":local", Qt::CaseInsensitive)) {
            return QNetworkAccessManager::createRequest(GetOperation, QNetworkRequest());
        }
        return QNetworkAccessManager::createRequest(op, request, data);
    }
};

class Factory : public QQmlNetworkAccessManagerFactory {
    QNetworkAccessManager *create(QObject *parent) override { return new Local(parent); }
};

static KConfigPropertyMap *settings(QObject *owner, const KConfigGroup &group, const QString &path)
{
    QFile file(path);
    return new KConfigPropertyMap(new KConfigLoader(group, path.isEmpty() ? nullptr : &file, owner), owner);
}

static QQuickItem *wallpaper(QQuickView *view, const QString &plugin, const KConfigGroup &group)
{
    const auto package = KPackage::PackageLoader::self()->loadPackage("Plasma/Wallpaper", plugin);
    if (!package.isValid()) return nullptr;
    auto *map = settings(view, group, package.filePath("config", "main.xml"));
    map->setNotify(true);
    if (plugin == "org.kde.image" && !group.hasKey("ForceImageAnimation")) map->insert("ForceImageAnimation", true);
    QQmlComponent component(view->engine(), package.fileUrl("mainscript"));
    auto *context = new QQmlContext(view->engine(), view);
    if (!component.isReady()) { qWarning() << component.errors(); return nullptr; }
    auto *obj = component.beginCreate(context);
    if (!obj) return nullptr;
    obj->setParent(view);
    context->setContextProperty("wallpaper", obj);
    component.setInitialProperties(obj, {{"configuration", QVariant::fromValue(map)}, {"pluginName", plugin},
                                         {"width", view->width()}, {"height", view->height()}});
    component.completeCreate();
    return component.isError() ? nullptr : qobject_cast<QQuickItem *>(obj);
}

static const QUrl fallback("qrc:/Fallback.qml");

static void plain(QQuickView *view, bool locked)
{
    view->setSource(fallback);
    if (!view->rootObject()) _exit(1);
    view->rootObject()->setProperty("locked", locked);
}

static void cover(Windows *windows, QScreen *screen, QQmlEngine *engine, const QUrl &theme, const QString &paper, const KConfigGroup &group)
{
    auto *view = new QQuickView(engine, nullptr);
    windows->views.insert(screen, view);
    view->setColor(Qt::black);
    view->setScreen(screen);
    view->setGeometry(screen->geometry());
    view->setResizeMode(QQuickView::SizeRootObjectToView);
    if (!windows->testing) view->setFlags(Qt::FramelessWindowHint);
    QObject::connect(screen, &QScreen::geometryChanged, view, [view](const QRect &r) {
        if (!r.isEmpty()) view->setGeometry(r);
    });
    auto *item = wallpaper(view, paper, group);
    auto *context = new QQmlContext(engine, view);
    context->setContextProperty("wallpaper", item);
    auto *component = new QQmlComponent(engine, windows->isPlain ? fallback : theme, view);
    QObject *root = component->isReady() ? component->create(context) : nullptr;
    if (!qobject_cast<QQuickItem *>(root)) {
        qWarning() << "Using built-in lock screen" << component->errors();
        delete root;
        plain(view, windows->locked);
    } else {
        view->setContent(theme, component, root);
        QQmlProperty(root, "locked").write(windows->locked);
        if (item) {
            item->setParentItem(view->rootObject());
            item->setZ(-1000);
            QQmlProperty(item, "anchors.fill").write(QVariant::fromValue(view->rootObject()));
        }
    }
    if (qApp->platformName().startsWith("wayland")) {
        if (auto *layer = LayerShellQt::Window::get(view)) {
            layer->setExclusiveZone(-1);
            layer->setLayer(LayerShellQt::Window::LayerTop);
            layer->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityExclusive);
            layer->setScreen(screen);
        }
    }
    QObject::connect(view, &QQuickWindow::frameSwapped, view, [windows, view] {
        if (auto *root = view->rootObject()) QQmlProperty(root, "viewVisible").write(true);
        QTimer::singleShot(0, windows, &Windows::focus);
        auto *clipboard = QGuiApplication::clipboard();
        for (auto mode : {QClipboard::Clipboard, QClipboard::Selection}) {
            auto *data = new QMimeData;
            data->setData("x-kde-lockscreen", "empty");
            clipboard->setMimeData(data, mode);
        }
    }, Qt::ConnectionType(Qt::QueuedConnection | Qt::SingleShotConnection));
    view->show();
    view->raise();
}

void Windows::focus()
{
    QQuickView *active = nullptr;
    for (auto *view : views) {
        if (!testing) view->setKeyboardGrabEnabled(true);
        if (!active || view->geometry().contains(QCursor::pos())) active = view;
    }
    if (active) active->requestActivate();
}

void Windows::lock()
{
    locked = true;
    for (auto *view : views) QQmlProperty(view->rootObject(), "locked").write(true);
}

bool Windows::eventFilter(QObject *object, QEvent *event)
{
    auto *view = qobject_cast<QQuickView *>(object);
    if (!view || !views.values().contains(view)) return false;
    if (event->type() == QEvent::Enter) Q_EMIT state.entered(view);
    if (event->type() != QEvent::KeyPress && event->type() != QEvent::KeyRelease) return false;
    auto *key = static_cast<QKeyEvent *>(event);
    if (event->type() == QEvent::KeyPress) {
        if (key->key() != Qt::Key_F10 || key->modifiers() != Qt::ControlModifier || isPlain) return false;
        // A theme can load successfully and still have a broken password field.
        isPlain = true;
        stop(-1);
        for (auto *v : views) plain(v, locked);
        select(0);
        return true;
    }
    if (key->key() != Qt::Key_Escape) return false;
    if (!testing) {
        auto *dpms = new KScreen::Dpms(this);
        if (!dpms->isSupported()) dpms->deleteLater();
        else {
            connect(dpms, &KScreen::Dpms::hasPendingChangesChanged, dpms, [dpms](bool pending) { if (!pending) dpms->deleteLater(); });
            dpms->switchMode(KScreen::Dpms::Off);
        }
    }
    return true;
}

void Windows::progress(QString icon, int value, int maximum, QString text)
{
    for (auto *view : views) {
        auto *osd = view->rootObject()->findChild<QQuickItem *>("onScreenDisplay");
        if (!osd) continue;
        osd->setProperty("osdMaxValue", maximum);
        osd->setProperty("osdValue", value);
        osd->setProperty("osdAdditionalText", text);
        osd->setProperty("showingProgress", true);
        osd->setProperty("icon", icon);
        QMetaObject::invokeMethod(osd, "show");
    }
}

void Windows::text(QString icon, QString text)
{
    for (auto *view : views) {
        auto *osd = view->rootObject()->findChild<QQuickItem *>("onScreenDisplay");
        if (!osd) continue;
        osd->setProperty("showingProgress", false);
        osd->setProperty("osdValue", text);
        osd->setProperty("icon", icon);
        QMetaObject::invokeMethod(osd, "show");
    }
}

void prepare()
{
    KCrash::setDrKonqiEnabled(false);
    KLocalizedString::setApplicationDomain("kscreenlocker_greet");
    QCoreApplication::setAttribute(Qt::AA_DisableSessionManager);
    auto format = QSurfaceFormat::defaultFormat();
    format.setOption(QSurfaceFormat::ResetNotification);
    QSurfaceFormat::setDefaultFormat(format);
}

void setup(const Order &order)
{
    qApp->setQuitOnLastWindowClosed(false);
    qApp->setQuitLockEnabled(false);
    qApp->setApplicationName("kscreenlocker_greet");
    qApp->setApplicationVersion("0.1");
    qApp->setOrganizationDomain("kde.org");
    auto *windows = new Windows;
    windows->testing = order.testing;
    windows->locked = !order.grace;
    auth = new PamAuthenticators;
    auth->selected = order.selected;
    registerTypes(windows, order.enabled, order.shows_prompt);
    auto engine = PlasmaQuick::globalEngine();
    KLocalization::setupLocalizedContext(engine.get());
    auto *old = engine->networkAccessManagerFactory();
    engine->setNetworkAccessManagerFactory(new Factory);
    delete old;
    QObject::connect(engine.get(), &QQmlEngine::quit, windows, [] { if (unlocked()) QCoreApplication::exit(0); });
    QObject::connect(engine.get(), &QQmlEngine::exit, windows, [](int) { if (unlocked()) QCoreApplication::exit(0); });

    auto package = KPackage::PackageLoader::self()->loadPackage("Plasma/Shell", order.shell);
    auto modern = [](const KPackage::Package &p) { return p.metadata().value(QStringLiteral("X-Plasma-APIVersion"), QStringLiteral("1")).toInt() >= 2; };
    if (!modern(package) && (package.filePath("lockscreenmainscript").contains(package.path()) || !modern(package.fallbackPackage())))
        package.setPath("org.kde.plasma.desktop");
    const auto group = KSharedConfig::openConfig("kscreenlockerrc")->group("Greeter");
    auto *context = engine->rootContext();
    KUser user;
    const auto name = user.property(KUser::FullName).toString();
    context->setContextProperty("kscreenlocker_userName", name.isEmpty() ? user.loginName() : name);
    context->setContextProperty("kscreenlocker_userImage", user.faceIconPath());
    context->setContextProperty("authenticator", auth);
    context->setContextProperty("config", settings(windows, group.group("LnF"), package.filePath("lockscreen", "config.xml")));
    qApp->installEventFilter(windows);
    auto bus = QDBusConnection::sessionBus();
    bus.connect("org.kde.plasmashell", "/org/kde/osdService", "org.kde.osdService", "osdProgress", windows, SLOT(progress(QString,int,int,QString)));
    bus.connect("org.kde.plasmashell", "/org/kde/osdService", "org.kde.osdService", "osdText", windows, SLOT(text(QString,QString)));
    auto *notifier = new QSocketNotifier(order.signal_file, QSocketNotifier::Read, windows);
    QObject::connect(notifier, &QSocketNotifier::activated, windows, [windows, fd = order.signal_file] {
        signalfd_siginfo signal;
        while (read(fd, &signal, sizeof(signal)) == sizeof(signal)) {
            if (signal.ssi_signo == SIGTERM) _exit(1);
            if (signal.ssi_signo == SIGUSR1) {
                // A yes from before this request must not open what was locked after it, for example on the way to sleep.
                if (unlocked()) _exit(1);
                // Nor may one that PAM is still thinking about.
                drop_answer();
                windows->lock();
            }
        }
    });
    if (order.grace > 0) QTimer::singleShot(order.grace, windows, &Windows::lock);
    QTimer::singleShot(0, auth, [selected = order.selected] { select(selected); });
    const auto theme = package.fileUrl("lockscreenmainscript");
    auto add = [=, paper = order.wallpaper](QScreen *screen) {
        auto ready = [=] {
            if (!screen->geometry().isEmpty() && !windows->views.contains(screen))
                cover(windows, screen, engine.get(), theme, paper, group.group("Wallpaper").group(paper));
        };
        QObject::connect(screen, &QScreen::geometryChanged, windows, ready);
        ready();
    };
    QObject::connect(qApp, &QGuiApplication::screenAdded, windows, add);
    QObject::connect(qApp, &QGuiApplication::screenRemoved, windows, [=](QScreen *s) {
        QObject::disconnect(s, nullptr, windows, nullptr);
        delete windows->views.take(s);
        windows->focus();
    });
    for (auto *screen : qApp->screens()) add(screen);
}
