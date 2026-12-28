/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2010 Rohan Prabhu <rohan@rohanprabhu.com>
    SPDX-FileCopyrightText: 2011 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "scripting.h"
// own
#include "dbuscall.h"
#include "desktopbackgrounditem.h"
#include "effect/quickeffect.h"
#include "gesturehandler.h"
#include "screenedgehandler.h"
#include "scriptedquicksceneeffect.h"
#include "scripting_logging.h"
#include "scriptingutils.h"
#include "shortcuthandler.h"
#include "virtualdesktopmodel.h"
#include "windowmodel.h"
#include "windowthumbnailitem.h"
#include "workspace_wrapper.h"

#include "core/output.h"
#include "core/rect.h"
#include "facet/scripting.h"
#include "input.h"
#include "options.h"
#include "tiles/tilemanager.h"
#include "virtualdesktops.h"
#include "window.h"
#include "workspace.h"
// KDE
#include <KConfigGroup>
#include <KConfigPropertyMap>
#include <KLocalizedContext>
#include <KLocalizedQmlContext>
#include <KPackage/PackageLoader>
// Qt
#include <QDBusConnection>
#include <QDBusPendingCallWatcher>
#include <QDebug>
#include <QFutureWatcher>
#include <QMenu>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickWindow>
#include <QSettings>
#include <QStandardPaths>
#include <QtConcurrentRun>

#include <algorithm>

#include "scriptadaptor.h"

// Any object of a script that has such numbers does for a rectangle, a place or a size.
template<typename T, typename Number>
static void convertObjects(const auto &...names)
{
    if (QMetaType::hasRegisteredConverterFunction<QJSValue, T>()) {
        return;
    }
    QMetaType::registerConverter<QJSValue, T>([names...](const QJSValue &object) {
        const auto number = [&](const QString &name) -> Number {
            const QJSValue value = object.property(name);
            if constexpr (std::is_same_v<Number, int>) {
                return value.toInt();
            } else {
                return value.toNumber();
            }
        };
        return T{number(names)...};
    });
}

template<typename From, typename To>
static void convertRectangles()
{
    if (!QMetaType::hasRegisteredConverterFunction<From, To>()) {
        QMetaType::registerConverter<From, To>([](const From &rect) {
            return To(rect.x(), rect.y(), rect.width(), rect.height());
        });
    }
}

static const QString s_x = QStringLiteral("x"), s_y = QStringLiteral("y"), s_width = QStringLiteral("width"), s_height = QStringLiteral("height");

KWin::AbstractScript::AbstractScript(int id, QString scriptName, QString pluginName, QObject *parent)
    : QObject(parent)
    , m_scriptId(id)
    , m_fileName(scriptName)
    , m_pluginName(pluginName)
    , m_running(false)
{
    if (m_pluginName.isNull()) {
        m_pluginName = scriptName;
    }

    new ScriptAdaptor(this);
    QDBusConnection::sessionBus().registerObject(QStringLiteral("/Scripting/Script") + QString::number(scriptId()), this, QDBusConnection::ExportAdaptors);
}

KWin::AbstractScript::~AbstractScript()
{
}

KConfigGroup KWin::AbstractScript::config() const
{
    return kwinApp()->config()->group(QLatin1StringView("Script-") + m_pluginName);
}

void KWin::AbstractScript::stop()
{
    deleteLater();
}

KWin::ScriptTimer::ScriptTimer(QObject *parent)
    : QTimer(parent)
{
}

KWin::Script::Script(int id, QString scriptName, QString pluginName, QObject *parent)
    : AbstractScript(id, scriptName, pluginName, parent)
    , m_engine(new QJSEngine(this))
    , m_starting(false)
    , m_hooks(ScriptHooks::Kind::Script, this, m_engine, "slotBorderActivated")
{
    // TODO: Remove in kwin 6. We have these converters only for compatibility reasons.
    convertObjects<QRect, int>(s_x, s_y, s_width, s_height);
    convertObjects<QRectF, double>(s_x, s_y, s_width, s_height);
    convertObjects<QPoint, int>(s_x, s_y);
    convertObjects<QPointF, double>(s_x, s_y);
    convertObjects<QSize, int>(s_width, s_height);
    convertObjects<QSizeF, double>(s_width, s_height);
}

KWin::Script::~Script()
{
}

void KWin::Script::run()
{
    if (running() || m_starting) {
        return;
    }

    if (calledFromDBus()) {
        m_invocationContext = message();
        setDelayedReply(true);
    }

    m_starting = true;
    QFutureWatcher<QByteArray> *watcher = new QFutureWatcher<QByteArray>(this);
    connect(watcher, &QFutureWatcherBase::finished, this, &Script::slotScriptLoadedFromFile);
    watcher->setFuture(QtConcurrent::run(&KWin::Script::loadScriptFromFile, this, fileName()));
}

QByteArray KWin::Script::loadScriptFromFile(const QString &fileName)
{
    QFile file(fileName);
    if (!file.open(QIODevice::ReadOnly)) {
        return QByteArray();
    }
    QByteArray result(file.readAll());
    return result;
}

void KWin::Script::slotScriptLoadedFromFile()
{
    QFutureWatcher<QByteArray> *watcher = dynamic_cast<QFutureWatcher<QByteArray> *>(sender());
    if (!watcher) {
        // not invoked from a QFutureWatcher
        return;
    }
    if (watcher->result().isNull()) {
        // do not load empty script
        deleteLater();
        watcher->deleteLater();

        if (m_invocationContext.type() == QDBusMessage::MethodCallMessage) {
            auto reply = m_invocationContext.createErrorReply("org.kde.kwin.Scripting.FileError", QString("Could not open %1").arg(fileName()));
            QDBusConnection::sessionBus().send(reply);
            m_invocationContext = QDBusMessage();
        }

        return;
    }

    // Install console functions (e.g. console.assert(), console.log(), etc).
    m_engine->installExtensions(QJSEngine::ConsoleExtension);

    // Make the timer visible to QJSEngine.
    QJSValue timerMetaObject = m_engine->newQMetaObject(&ScriptTimer::staticMetaObject);
    m_engine->globalObject().setProperty("QTimer", timerMetaObject);

    // Expose enums.
    m_engine->globalObject().setProperty(QStringLiteral("KWin"), m_engine->newQMetaObject(&QtScriptWorkspaceWrapper::staticMetaObject));

    // Make the options object visible to QJSEngine.
    QJSValue optionsObject = m_engine->newQObject(options);
    QJSEngine::setObjectOwnership(options, QJSEngine::CppOwnership);
    m_engine->globalObject().setProperty(QStringLiteral("options"), optionsObject);

    // Make the workspace visible to QJSEngine.
    QJSValue workspaceObject = m_engine->newQObject(workspace()->scripting()->workspaceWrapper());
    QJSEngine::setObjectOwnership(workspace()->scripting()->workspaceWrapper(), QJSEngine::CppOwnership);
    m_engine->globalObject().setProperty(QStringLiteral("workspace"), workspaceObject);

    QJSValue self = m_engine->newQObject(this);
    QJSEngine::setObjectOwnership(this, QJSEngine::CppOwnership);

    static const QStringList globalProperties{
        QStringLiteral("readConfig"),
        QStringLiteral("callDBus"),

        QStringLiteral("registerShortcut"),
        QStringLiteral("registerScreenEdge"),
        QStringLiteral("unregisterScreenEdge"),
        QStringLiteral("registerTouchScreenEdge"),
        QStringLiteral("unregisterTouchScreenEdge"),
        QStringLiteral("registerUserActionsMenu"),
    };

    for (const QString &propertyName : globalProperties) {
        m_engine->globalObject().setProperty(propertyName, self.property(propertyName));
    }

    // Inject assertion functions. It would be better to create a module with all
    // this assert functions or just deprecate them in favor of console.assert().
    QJSValue result = m_engine->evaluate(QStringLiteral(R"(
        function assert(condition, message) {
            console.assert(condition, message || 'Assertion failed');
        }
        function assertTrue(condition, message) {
            console.assert(condition, message || 'Assertion failed');
        }
        function assertFalse(condition, message) {
            console.assert(!condition, message || 'Assertion failed');
        }
        function assertNull(value, message) {
            console.assert(value === null, message || 'Assertion failed');
        }
        function assertNotNull(value, message) {
            console.assert(value !== null, message || 'Assertion failed');
        }
        function assertEquals(expected, actual, message) {
            console.assert(expected === actual, message || 'Assertion failed');
        }
    )"));
    Q_ASSERT(!result.isError());

    result = m_engine->evaluate(QString::fromUtf8(watcher->result()), fileName());
    if (result.isError()) {
        qCWarning(KWIN_SCRIPTING, "%s:%d: error: %s", qPrintable(fileName()),
                  result.property(QStringLiteral("lineNumber")).toInt(),
                  qPrintable(result.property(QStringLiteral("message")).toString()));
        deleteLater();
    }

    if (m_invocationContext.type() == QDBusMessage::MethodCallMessage) {
        auto reply = m_invocationContext.createReply();
        QDBusConnection::sessionBus().send(reply);
        m_invocationContext = QDBusMessage();
    }

    watcher->deleteLater();
    setRunning(true);
    m_starting = false;
}

QVariant KWin::Script::readConfig(const QString &key, const QVariant &defaultValue)
{
    return config().readEntry(key, defaultValue);
}

void KWin::Script::callDBus(const QString &service, const QString &path, const QString &interface,
                            const QString &method, const QJSValue &arg1, const QJSValue &arg2,
                            const QJSValue &arg3, const QJSValue &arg4, const QJSValue &arg5,
                            const QJSValue &arg6, const QJSValue &arg7, const QJSValue &arg8,
                            const QJSValue &arg9)
{
    QJSValueList jsArguments{arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8, arg9};
    jsArguments.removeIf([](const QJSValue &argument) {
        return argument.isUndefined();
    });

    QJSValue callback;
    if (!jsArguments.isEmpty() && jsArguments.last().isCallable()) {
        callback = jsArguments.takeLast();
    }

    QVariantList dbusArguments;
    dbusArguments.reserve(jsArguments.count());
    for (const QJSValue &jsArgument : std::as_const(jsArguments)) {
        dbusArguments << jsArgument.toVariant();
    }

    QDBusMessage message = QDBusMessage::createMethodCall(service, path, interface, method);
    message.setArguments(dbusArguments);

    const QDBusPendingCall call = QDBusConnection::sessionBus().asyncCall(message);
    if (callback.isUndefined()) {
        return;
    }

    QDBusPendingCallWatcher *watcher = new QDBusPendingCallWatcher(call, this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, callback](QDBusPendingCallWatcher *self) {
        self->deleteLater();

        if (self->isError()) {
            qCWarning(KWIN_SCRIPTING) << "Received D-Bus message is error:" << self->error().message();
            return;
        }

        QJSValueList arguments;
        const QVariantList reply = self->reply().arguments();
        for (const QVariant &variant : reply) {
            arguments << m_engine->toScriptValue(dbusToVariant(variant));
        }

        QJSValue(callback).call(arguments);
    });
}

bool KWin::Script::registerShortcut(const QString &objectName, const QString &text, const QString &keySequence, const QJSValue &callback)
{
    return m_hooks.addShortcut(objectName, text, keySequence, callback);
}

bool KWin::Script::registerScreenEdge(int edge, const QJSValue &callback)
{
    return m_hooks.addEdge(edge, callback);
}

bool KWin::Script::unregisterScreenEdge(int edge)
{
    return m_hooks.removeEdge(edge);
}

bool KWin::Script::registerTouchScreenEdge(int edge, const QJSValue &callback)
{
    return m_hooks.addTouchEdge(edge, callback);
}

bool KWin::Script::unregisterTouchScreenEdge(int edge)
{
    return m_hooks.removeTouchEdge(edge);
}

void KWin::Script::registerUserActionsMenu(const QJSValue &callback)
{
    if (!callback.isCallable()) {
        m_engine->throwError(QStringLiteral("User action handler must be callable"));
        return;
    }
    m_userActionsMenuCallbacks.append(callback);
}

QList<QAction *> KWin::Script::actionsForUserActionMenu(KWin::Window *client, QMenu *parent)
{
    QList<QAction *> actions;
    Facet::MenuReading reading;
    // A copy, because what is called can register more.
    const QJSValueList callbacks = m_userActionsMenuCallbacks;
    for (const QJSValue &callback : callbacks) {
        const QJSValue result = QJSValue(callback).call({m_engine->toScriptValue(client)});
        if (result.isError() || !result.isObject()) {
            continue;
        }
        if (QAction *action = menuEntry(result, parent, 0, reading)) {
            actions << action;
        }
    }
    if (reading.isOver) {
        qCWarning(KWIN_SCRIPTING) << fileName() << "has a menu that never ends, or almost";
    }
    return actions;
}

bool KWin::Script::slotBorderActivated(ElectricBorder border)
{
    return m_hooks.callEdge(border);
}

QAction *KWin::Script::menuEntry(const QJSValue &entry, QMenu *parent, uint depth, Facet::MenuReading &reading)
{
    const QString title = entry.property(QStringLiteral("text")).toString();
    if (title.isEmpty()) {
        return nullptr;
    }

    const QJSValue items = entry.property(QStringLiteral("items"));
    if (items.isUndefined()) {
        const QJSValue callback = entry.property(QStringLiteral("triggered"));
        if (!callback.isCallable()) {
            return nullptr;
        }
        const bool checkable = entry.property(QStringLiteral("checkable")).toBool();
        const bool checked = entry.property(QStringLiteral("checked")).toBool();
        QAction *action = new QAction(title, parent);
        action->setCheckable(checkable);
        action->setChecked(checked);
        connect(action, &QAction::triggered, this, [this, action, callback]() {
            QJSValue(callback).call({m_engine->toScriptValue(action)});
        });
        return action;
    }

    const int length = items.isArray() ? items.property(QStringLiteral("length")).toInt() : 0;
    if (!length) {
        return nullptr;
    }
    QMenu *menu = new QMenu(title, parent);
    for (int i = 0; i < length && Facet::facet_script_reads_menu(reading, depth); ++i) {
        const QJSValue value = items.property(QString::number(i));
        if (!value.isObject()) {
            continue;
        }
        if (QAction *action = menuEntry(value, menu, depth + 1, reading)) {
            menu->addAction(action);
        }
    }
    return menu->menuAction();
}

KWin::DeclarativeScript::DeclarativeScript(int id, QString scriptName, QString pluginName, QObject *parent)
    : AbstractScript(id, scriptName, pluginName, parent)
    , m_context(new QQmlContext(workspace()->scripting()->declarativeScriptSharedContext(), this))
    , m_component(new QQmlComponent(workspace()->scripting()->qmlEngine(), this))
{
    m_context->setContextProperty(QStringLiteral("KWin"), new JSEngineGlobalMethodsWrapper(this));
}

KWin::DeclarativeScript::~DeclarativeScript()
{
}

void KWin::DeclarativeScript::run()
{
    if (running()) {
        return;
    }

    m_component->loadUrl(QUrl::fromLocalFile(fileName()));
    if (m_component->isLoading()) {
        connect(m_component, &QQmlComponent::statusChanged, this, &DeclarativeScript::createComponent);
    } else {
        createComponent();
    }
}

void KWin::DeclarativeScript::createComponent()
{
    if (m_component->isError()) {
        qCWarning(KWIN_SCRIPTING) << "Component failed to load: " << m_component->errors();
    } else {
        if (QObject *object = m_component->create(m_context)) {
            object->setParent(this);
        }
    }
    setRunning(true);
}

KWin::JSEngineGlobalMethodsWrapper::JSEngineGlobalMethodsWrapper(KWin::DeclarativeScript *parent)
    : QObject(parent)
    , m_script(parent)
{
}

KWin::JSEngineGlobalMethodsWrapper::~JSEngineGlobalMethodsWrapper()
{
}

QVariant KWin::JSEngineGlobalMethodsWrapper::readConfig(const QString &key, QVariant defaultValue)
{
    return m_script->config().readEntry(key, defaultValue);
}

KWin::Scripting::Scripting()
    : m_qmlEngine(new QQmlEngine(this))
    , m_declarativeScriptSharedContext(new QQmlContext(m_qmlEngine, this))
    , m_workspaceWrapper(new QtScriptWorkspaceWrapper(this))
    , m_scriptsLock(new QRecursiveMutex)
{
    // For plain JavaScript extensions. There's no Rect factory function, we accept any object
    // with x, y, width, and height properties as rects.
    convertObjects<Rect, int>(s_x, s_y, s_width, s_height);
    convertObjects<RectF, double>(s_x, s_y, s_width, s_height);

    // For QML extensions.
    convertRectangles<QRect, Rect>();
    convertRectangles<Rect, QRect>();
    convertRectangles<QRectF, RectF>();
    convertRectangles<RectF, QRectF>();

    m_qmlEngine->setProperty("_kirigamiTheme", QStringLiteral("KirigamiPlasmaStyle"));
    m_qmlEngine->rootContext()->setContextObject(new KLocalizedQmlContext(m_qmlEngine));
    QDBusConnection::sessionBus().registerObject(QStringLiteral("/Scripting"), this, QDBusConnection::ExportScriptableContents | QDBusConnection::ExportScriptableInvokables);
    connect(Workspace::self(), &Workspace::configChanged, this, &Scripting::start);
    connect(Workspace::self(), &Workspace::workspaceInitialized, this, &Scripting::start);
}

void KWin::Scripting::start()
{
    const LoadScriptList scriptsToLoad = queryScriptsToLoad();
    for (const auto &[isJavaScript, script] : scriptsToLoad) {
        isJavaScript ? loadScript(script.first, script.second) : loadDeclarativeScript(script.first, script.second);
    }

    runScripts();
}

LoadScriptList KWin::Scripting::queryScriptsToLoad()
{
    KSharedConfig::Ptr _config = kwinApp()->config();
    static bool s_started = false;
    if (s_started) {
        _config->reparseConfiguration();
    } else {
        s_started = true;
    }
    QMap<QString, QString> pluginStates = KConfigGroup(_config, QStringLiteral("Plugins")).entryMap();

    LoadScriptList scriptsToLoad;

    const auto offers = KPackage::PackageLoader::self()->listPackages(QStringLiteral("KWin/Script"), QStringLiteral("kwin/scripts/"));
    for (const KPluginMetaData &service : offers) {
        const QString pluginName = service.pluginId();
        const QString value = pluginStates.value(pluginName + QLatin1StringView("Enabled"), QString());
        const Facet::ScriptPlan plan = Facet::facet_script_plan(value, !value.isNull(), service.isEnabledByDefault(), service.value(QStringLiteral("X-Plasma-API")), isScriptLoaded(pluginName));
        if (plan == Facet::ScriptPlan::Unload) {
            unloadScript(pluginName);
        }
        if (plan == Facet::ScriptPlan::Unload || plan == Facet::ScriptPlan::Nothing) {
            continue;
        }
        const bool javaScript = plan == Facet::ScriptPlan::JavaScript;
        // The file we want to load depends on the specified API. We could check if one or the other file exists, but that is more error prone and causes IO overhead
        const QString relScriptPath = QLatin1StringView("kwin/scripts/") + pluginName + QLatin1StringView("/contents/") + (javaScript ? QLatin1StringView("code/main.js") : QLatin1StringView("ui/main.qml"));
        const QString file = QStandardPaths::locate(QStandardPaths::GenericDataLocation, relScriptPath);
        if (file.isEmpty()) {
            qCDebug(KWIN_SCRIPTING) << "Could not find script file for " << pluginName;
            continue;
        }
        scriptsToLoad << qMakePair(javaScript, qMakePair(file, pluginName));
    }

    return scriptsToLoad;
}

bool KWin::Scripting::isScriptLoaded(const QString &pluginName) const
{
    return findScript(pluginName) != nullptr;
}

KWin::AbstractScript *KWin::Scripting::findScript(const QString &pluginName) const
{
    QMutexLocker locker(m_scriptsLock.get());
    for (AbstractScript *script : std::as_const(scripts)) {
        if (script->pluginName() == pluginName) {
            return script;
        }
    }
    return nullptr;
}

bool KWin::Scripting::unloadScript(const QString &pluginName)
{
    QMutexLocker locker(m_scriptsLock.get());
    AbstractScript *script = findScript(pluginName);
    if (script) {
        script->deleteLater();
    }
    return script;
}

void KWin::Scripting::runScripts()
{
    QMutexLocker locker(m_scriptsLock.get());
    for (int i = 0; i < scripts.size(); i++) {
        scripts.at(i)->run();
    }
}

// The number is also the name of the script on D-Bus. When others have gone, one that is still there can have the next one.
static int freeId(const QList<KWin::AbstractScript *> &scripts)
{
    int id = scripts.size();
    while (std::ranges::contains(scripts, id, &KWin::AbstractScript::scriptId)) {
        ++id;
    }
    return id;
}

template<typename AnyScript>
int KWin::Scripting::load(const QString &filePath, const QString &pluginName)
{
    QMutexLocker locker(m_scriptsLock.get());
    if (isScriptLoaded(pluginName)) {
        return -1;
    }
    const int id = freeId(scripts);
    auto script = new AnyScript(id, filePath, pluginName, this);
    // It isn't a script any more by then, only something to look for.
    connect(script, &QObject::destroyed, this, [this, script] {
        QMutexLocker locker(m_scriptsLock.get());
        scripts.removeAll(script);
    });
    scripts.append(script);
    return id;
}

int KWin::Scripting::loadScript(const QString &filePath, const QString &pluginName)
{
    return load<Script>(filePath, pluginName);
}

int KWin::Scripting::loadDeclarativeScript(const QString &filePath, const QString &pluginName)
{
    return load<DeclarativeScript>(filePath, pluginName);
}

KWin::Scripting::~Scripting()
{
    QDBusConnection::sessionBus().unregisterObject(QStringLiteral("/Scripting"));
}

QList<QAction *> KWin::Scripting::actionsForUserActionMenu(KWin::Window *c, QMenu *parent)
{
    QList<QAction *> actions;
    for (AbstractScript *s : std::as_const(scripts)) {
        // TODO: Allow declarative scripts to add their own user actions.
        if (Script *script = qobject_cast<Script *>(s)) {
            actions << script->actionsForUserActionMenu(c, parent);
        }
    }
    return actions;
}

#include "moc_scripting.cpp"
