// What a window tells the task bar about itself, and what it does when the task bar asks for something, with KWin's
// original code and with ours. Both are cut out of window.cpp. What is told first doesn't matter, because nobody can have
// asked for the new window yet, so only the end of that is compared; everything later has to be the same, call by call.
// The original tells of activities in whatever order a QSet has. See tests/facet/compare.sh.
#include <QtCore>
#include <functional>

#include "compare.h"

enum MaximizeMode { MaximizeRestore, MaximizeVertical, MaximizeHorizontal, MaximizeFull };
namespace KWin
{
using ::MaximizeFull;
}
struct Options
{
    enum MouseCommand { MouseMove, MouseResize };
};

static QStringList theLog;
static QString text(bool value) { return value ? QStringLiteral("yes") : QStringLiteral("no"); }
static QString text(int value) { return QString::number(value); }
static QString text(const QString &value) { return value; }
static QString text(const QRect &value) { return QStringLiteral("%1 %2 %3 %4").arg(value.x()).arg(value.y()).arg(value.width()).arg(value.height()); }
static QString text(const QPointF &value) { return QStringLiteral("%1 %2").arg(value.x()).arg(value.y()); }
static void note(const char *what, const auto &...values)
{
    theLog << (QStringList{QLatin1StringView(what)} << (QStringList() << ... << text(values))).join(u' ');
}

// Signals without Qt's compiler for them: every object knows who listens to it, and in which order.
struct Teller
{
    struct Listener
    {
        QByteArray signal;
        std::function<void(const void *)> hear;
        bool once;
    };
    QList<Listener> listeners;

    static QByteArray key(auto signal) { return QByteArray(reinterpret_cast<const char *>(&signal), sizeof(signal)) + typeid(signal).name(); }

    template<typename Sender, typename... Values, typename Receiver, typename Slot>
    static void connect(auto *sender, void (Sender::*signal)(Values...), Receiver *receiver, Slot slot, Qt::ConnectionType type = Qt::AutoConnection)
    {
        const auto hear = [receiver, slot](const void *packed) {
            std::apply([&](const auto &...values) {
                if constexpr (std::is_member_function_pointer_v<Slot>) {
                    if constexpr (std::is_invocable_v<Slot, Receiver *, Values...>) {
                        std::invoke(slot, receiver, values...);
                    } else {
                        std::invoke(slot, receiver);
                    }
                } else if constexpr (std::is_invocable_v<Slot, Values...>) {
                    slot(values...);
                } else {
                    slot();
                }
            }, *static_cast<const std::tuple<Values...> *>(packed));
        };
        sender->listeners << Listener{key(signal), hear, (type & Qt::SingleShotConnection) != 0};
    }

    template<typename Sender, typename... Values>
    void tell(void (Sender::*signal)(Values...), std::type_identity_t<Values>... values)
    {
        const std::tuple<Values...> packed(values...);
        const auto now = listeners;
        const auto name = key(signal);
        listeners.removeIf([&](const Listener &listener) { return listener.once && listener.signal == name; });
        for (const Listener &listener : now) {
            if (listener.signal == name) {
                listener.hear(&packed);
            }
        }
    }
};

struct Screen
{
    int number;
};
struct OutputInterface
{
    Screen screen;
    Screen *handle() { return &screen; }
};
struct VirtualDesktop
{
    QString name;
    QString id() const { return name; }
};

struct PlasmaWindowInterface : Teller
{
    // What it knows in the end.
    QMap<QString, QString> known;
    QStringList activities;
    void set(const char *what, const auto &...values)
    {
        note(what, values...);
        known[QLatin1StringView(what)] = theLog.last();
    }
#define X(name) void name(const auto &value) { set(#name, value); }
    X(setTitle) X(setActive) X(setFullscreen) X(setMaximized) X(setMinimized) X(setDemandsAttention) X(setCloseable) X(setMaximizeable)
    X(setMinimizeable) X(setFullscreenable) X(setIcon) X(setResourceName) X(setAppId) X(setSkipTaskbar) X(setSkipSwitcher) X(setPid) X(setResizable) X(setMovable)
    X(setVirtualDesktopChangeable) X(setNoBorder) X(setCanSetNoBorder) X(setExcludeFromCapture) X(setGeometry) X(setClientGeometry) X(setOnAllDesktops)
#undef X
    void setKeepAbove(bool value) { set("above", value); }
    void setKeepBelow(bool value) { set("below", value); }
    void setApplicationMenuPaths(const QString &name, const QString &path) { set("menu", name, path); }
    void setParentWindow(PlasmaWindowInterface *window) { set("parent", window ? window->objectName : QString()); }
    void addPlasmaVirtualDesktop(const QString &id) { set(qPrintable(QStringLiteral("desktop ") + id)); }
    void addPlasmaActivity(const QString &id)
    {
        if (!activities.contains(id)) {
            activities << id;
            note("activity", id);
        }
    }
    void removePlasmaActivity(const QString &id)
    {
        if (activities.removeOne(id)) {
            note("no activity", id);
        }
    }
    QStringList plasmaActivities() const { return activities; }
    void map() { set("map"); }
    QString objectName;

    void closeRequested() {}
    void moveRequested() {}
    void resizeRequested() {}
    void fullscreenRequested(bool) {}
    void minimizedRequested(bool) {}
    void maximizedRequested(bool) {}
    void keepAboveRequested(bool) {}
    void keepBelowRequested(bool) {}
    void demandsAttentionRequested(bool) {}
    void activeRequested(bool) {}
    void noBorderRequested(bool) {}
    void excludeFromCaptureRequested(bool) {}
    void enterPlasmaVirtualDesktopRequested(const QString &) {}
    void enterNewPlasmaVirtualDesktopRequested() {}
    void leavePlasmaVirtualDesktopRequested(const QString &) {}
    void enterPlasmaActivityRequested(const QString &) {}
    void leavePlasmaActivityRequested(const QString &) {}
    void sendToOutput(OutputInterface *) {}
};

// The desk around the window.
struct Desk
{
    bool there = true;
    PlasmaWindowInterface *made = nullptr;
    QList<VirtualDesktop *> all;
    QPointF at;
    Desk *windowManagement() { return there ? this : nullptr; }
    PlasmaWindowInterface *createWindow(void *, int) { return made = new PlasmaWindowInterface; }
    static Desk *self();
    Desk *pointer() { return this; }
    Desk *mouse() { return this; }
    void warp(const QPointF &to) { note("warp", at = to); }
    QPointF pos() const { return at; }
    void activateWindow(void *, bool force) { note("activate", force); }
    VirtualDesktop *desktopForId(const QString &id) const
    {
        const auto it = std::ranges::find(all, id, &VirtualDesktop::name);
        return it == all.end() ? nullptr : *it;
    }
    int count() const { return all.size(); }
    void setCount(int count) { note("count", count); }
    QList<VirtualDesktop *> desktops() const { return all; }
    void addWindowToDesktop(void *, VirtualDesktop *desktop) { note("goes to", desktop->name); }
    void removeWindowFromDesktop(void *, VirtualDesktop *desktop) { note("leaves", desktop->name); }
};
static Desk theDesk;
Desk *Desk::self() { return &theDesk; }
static Desk *waylandServer() { return &theDesk; }
static Desk *workspace() { return &theDesk; }
static Desk *input() { return &theDesk; }
using Workspace = Desk;
using Cursors = Desk;
using VirtualDesktopManager = Desk;

struct Common : Teller
{
    bool flags[24]{};
    QString texts[8];
    QRectF frame, client;
    MaximizeMode mode = MaximizeRestore;
    Common *parent = nullptr;
    PlasmaWindowInterface *m_windowManagementInterface = nullptr;
    QString m_desktopFileName;
    QList<VirtualDesktop *> m_desktops;
    QStringList m_activityList;

    PlasmaWindowInterface *windowManagementInterface() const { return m_windowManagementInterface; }
    Common *transientFor() const { return parent; }
    MaximizeMode maximizeMode() const { return mode; }
    QRectF frameGeometry() const { return frame; }
    QRectF clientGeometry() const { return client; }
    int internalId() const { return 1; }
    int pid() const { return 4242; }
#define X(name, number) bool name() const { return flags[number]; }
    X(isActive, 0) X(isFullScreen, 1) X(keepAbove, 2) X(keepBelow, 3) X(isMinimized, 4) X(isDemandingAttention, 5) X(isCloseable, 6) X(isMaximizable, 7) X(isMinimizable, 8)
    X(isFullScreenable, 9) X(skipTaskbar, 10) X(skipSwitcher, 11) X(isResizable, 12) X(isMovable, 13) X(noBorder, 14) X(userCanSetNoBorder, 15) X(excludeFromCapture, 16)
    X(readyForPainting, 17) X(isOnAllDesktops, 18)
#undef X
#define X(name, number) QString name() const { return texts[number]; }
    X(caption, 0) X(icon, 1) X(resourceName, 2) X(resourceClass, 3) X(applicationMenuServiceName, 4) X(applicationMenuObjectPath, 5)
#undef X

    void closeWindow() { note("close"); }
    void performMousePressCommand(int command, const QPointF &at) { note("command", command, at); }
    void maximize(MaximizeMode to) { note("maximize", int(to)); }
    void setFullScreen(bool set) { note("full screen", set); }
    void setMinimized(bool set) { note("minimize", set); }
    void setKeepAbove(bool set) { note("above", set); }
    void setKeepBelow(bool set) { note("below", set); }
    void demandAttention(bool set = true) { note("attention", set); }
    void setNoBorder(bool set) { note("no border", set); }
    void setExcludeFromCapture(bool set) { note("exclude", set); }
    void setOnActivity(const QString &activity, bool set) { note("on activity", activity, set); }
    void sendToOutput(Screen *screen) { note("screen", screen->number); }

#define SIGNALS(X)                                                                                                                                            \
    X(skipTaskbarChanged) X(skipSwitcherChanged) X(captionChanged) X(activeChanged) X(fullScreenChanged) X(minimizedChanged) X(maximizedChanged)              \
    X(demandsAttentionChanged) X(iconChanged) X(windowClassChanged) X(desktopFileNameChanged) X(decorationPolicyChanged) X(excludeFromCaptureChanged)         \
    X(transientChanged) X(applicationMenuChanged) X(activitiesChanged) X(readyForPaintingChanged)
#define X(name) void name() {}
    SIGNALS(X)
#undef X
    void keepAboveChanged(bool) {}
    void keepBelowChanged(bool) {}
    void frameGeometryChanged(const QRectF &) {}
    void clientGeometryChanged(const QRectF &) {}
};

namespace Before
{
struct Window : Common
{
    void setupWindowManagementInterface();
};
#include "taskbar-old.inc"
}
namespace After
{
struct Window : Common
{
    void setupWindowManagementInterface();
};
#include "taskbar-new.inc"
}

static Common theParent;
static PlasmaWindowInterface theParentsOwn;
static VirtualDesktop theDesktops[3]{{"one"}, {"two"}, {"three"}};

static void change(Common &window)
{
    std::ranges::generate(window.flags, [] { return roll(2) == 0; });
    std::ranges::generate(window.texts, [] { return QString::number(roll(50)); });
    window.m_desktopFileName = roll(2) ? QString() : QStringLiteral("file %1").arg(roll(9));
    window.frame = QRectF(roll(900), roll(900), 1 + roll(900) / 4.0, 1 + roll(900) / 4.0);
    window.client = window.frame.adjusted(roll(3), roll(9), 0, 0);
    window.mode = MaximizeMode(roll(4));
    window.parent = roll(2) ? &theParent : nullptr;
    theParent.m_windowManagementInterface = roll(3) ? &theParentsOwn : nullptr;
    window.m_desktops.clear();
    window.m_activityList.clear();
    for (int i = 0; i < 3; ++i) {
        if (roll(2)) {
            window.m_desktops << &theDesktops[i];
        }
        if (roll(2)) {
            window.m_activityList.insert(roll(window.m_activityList.size() + 1), QString(QChar(u'a' + roll(4))));
        }
    }
}

static void check(bool same, const char *what, const QStringList &old)
{
    if (!same && ++differences <= 12) {
        printf("differs: %s\n  the original: %s\n  ours: %s\n", what, qPrintable(old.join(u", ")), qPrintable(theLog.join(u", ")));
    }
}

int main(int, char **arguments)
{
    const int rounds = arguments[1] ? atoi(arguments[1]) : 20000;
    theParentsOwn.objectName = QStringLiteral("parent");
    for (VirtualDesktop &desktop : theDesktops) {
        theDesk.all << &desktop;
    }
    long signalled = 0, heard = 0;
    for (int round = 0; round < rounds; ++round) {
        Before::Window before;
        change(before);
        After::Window after;
        static_cast<Common &>(after) = before;
        theDesk.there = roll(20) != 0;
        theLog.clear();
        before.setupWindowManagementInterface();
        QStringList old = std::exchange(theLog, {});
        const std::unique_ptr<PlasmaWindowInterface> one(std::exchange(theDesk.made, nullptr));
        after.setupWindowManagementInterface();
        const std::unique_ptr<PlasmaWindowInterface> two(std::exchange(theDesk.made, nullptr));
        check(!one == !two && before.m_windowManagementInterface == one.get() && after.m_windowManagementInterface == two.get(), "whether there is one", old);
        if (!one || !two) {
            continue;
        }
        check(one->known == two->known && QSet<QString>(one->activities.begin(), one->activities.end()) == QSet<QString>(two->activities.begin(), two->activities.end()),
              "what is told at first", old);

        // The same thing happens to both.
        const auto both = [&](const char *what, const auto &happens, bool sorted = false) {
            theLog.clear();
            const QPointF at = theDesk.at;
            happens(before, *one);
            QStringList old = std::exchange(theLog, {});
            theDesk.at = at;
            happens(after, *two);
            if (sorted) {
                old.sort();
                theLog.sort();
            }
            check(old == theLog, what, old);
            ++signalled;
            heard += !theLog.isEmpty();
        };
        for (int step = 0; step < 4; ++step) {
            change(before);
            const auto listeners = after.listeners;
            const auto interface = after.m_windowManagementInterface;
            static_cast<Common &>(after) = before;
            after.listeners = listeners;
            after.m_windowManagementInterface = interface;
#define X(name) both(#name, [](Common &window, PlasmaWindowInterface &) { window.tell(&Common::name); }, qstrcmp(#name, "activitiesChanged") == 0);
            SIGNALS(X)
#undef X
            both("above", [](Common &window, PlasmaWindowInterface &) { window.tell(&Common::keepAboveChanged, window.keepAbove()); });
            both("below", [](Common &window, PlasmaWindowInterface &) { window.tell(&Common::keepBelowChanged, window.keepBelow()); });
            both("frame", [](Common &window, PlasmaWindowInterface &) { window.tell(&Common::frameGeometryChanged, QRectF()); });
            both("client", [](Common &window, PlasmaWindowInterface &) { window.tell(&Common::clientGeometryChanged, QRectF()); });

            const bool set = roll(2);
#define X(name) both(#name, [](Common &, PlasmaWindowInterface &own) { own.tell(&PlasmaWindowInterface::name); });
            X(closeRequested) X(moveRequested) X(resizeRequested) X(enterNewPlasmaVirtualDesktopRequested)
#undef X
#define X(name) both(#name, [set](Common &, PlasmaWindowInterface &own) { own.tell(&PlasmaWindowInterface::name, set); });
            X(fullscreenRequested) X(minimizedRequested) X(maximizedRequested) X(keepAboveRequested) X(keepBelowRequested) X(demandsAttentionRequested) X(activeRequested)
            X(noBorderRequested) X(excludeFromCaptureRequested)
#undef X
            const QString id = roll(4) ? theDesktops[roll(3)].name : QStringLiteral("none");
#define X(name) both(#name, [&id](Common &, PlasmaWindowInterface &own) { own.tell(&PlasmaWindowInterface::name, id); });
            X(enterPlasmaVirtualDesktopRequested) X(leavePlasmaVirtualDesktopRequested) X(enterPlasmaActivityRequested) X(leavePlasmaActivityRequested)
#undef X
            OutputInterface output{{int(roll(5))}};
            both("sendToOutput", [&output](Common &, PlasmaWindowInterface &own) { own.tell(&PlasmaWindowInterface::sendToOutput, &output); });
        }
    }
    printf("%d windows, %ld signals, something happens after %ld of them, %d differ\n\n", rounds, signalled, heard, differences);
    differences += heard < signalled / 2;

    printTimesHeader();
    Before::Window before;
    After::Window after;
    theDesk.there = true;
    const auto time = [](auto &window) {
        return nanoseconds([&] {
            window.m_windowManagementInterface = nullptr;
            window.listeners.clear();
            window.setupWindowManagementInterface();
            delete std::exchange(theDesk.made, nullptr);
            theLog.clear();
        });
    };
    const double old = time(before);
    printTimes("a new window", old, time(after));
    return differences != 0;
}
