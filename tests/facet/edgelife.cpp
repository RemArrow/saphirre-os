// The life of the edges of the screen, with KWin's original code and with ours: both whole classes out of screenedge.cpp get
// the same settings, panels, scripts, fingers, desktops and movements, and write down whom they tell what. One thing is
// different on purpose: without effects, KWin's original crashes when the pointer comes near a hidden panel, so here there
// always are some for it. See tests/facet/compare.sh.
#define QT_NO_DEBUG // Parts of a screen can be too small for two corners. Both would stop there, but not in a release build.
#include <QtCore>
#include <span>

#include "compare.h"
#include "core/region.h"
#include "effect/globals.h"
#include "facet/edges.h"
#include "facet/edgeuse.h"

using namespace KWin;
using namespace std::chrono_literals;

// Everything that somebody else is told, in this order.
static std::vector<double> theLog;
static void note(std::initializer_list<double> values) { theLog.insert(theLog.end(), values); }
static void note(double what, const Rect &rect) { note({what, double(rect.left()), double(rect.top()), double(rect.right()), double(rect.bottom())}); }

struct VirtualDesktop
{
};
static VirtualDesktop desktops[9];
struct VirtualDesktopManager
{
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager all;
        return &all;
    }
    QSize matrix{3, 3};
    bool wraps = false;
    int current = 0;
    VirtualDesktopManager &grid() { return *this; }
    QSize size() const { return matrix; }
    VirtualDesktop *currentDesktop(void *) const { return &desktops[current]; }
    bool isNavigationWrappingAround() const { return wraps; }
    VirtualDesktop *move(VirtualDesktop *from, int dx, int dy, bool wrap) const
    {
        const int number = from - desktops;
        int x = number % 3 + dx, y = number / 3 + dy;
        x = wrap ? (x + matrix.width()) % matrix.width() : std::clamp(x, 0, matrix.width() - 1);
        y = wrap ? (y + matrix.height()) % matrix.height() : std::clamp(y, 0, matrix.height() - 1);
        return &desktops[y * 3 + x];
    }
    VirtualDesktop *toLeft(VirtualDesktop *from, bool wrap) const { return move(from, -1, 0, wrap); }
    VirtualDesktop *toRight(VirtualDesktop *from, bool wrap) const { return move(from, 1, 0, wrap); }
    VirtualDesktop *above(VirtualDesktop *from, bool wrap) const { return move(from, 0, -1, wrap); }
    VirtualDesktop *below(VirtualDesktop *from, bool wrap) const { return move(from, 0, 1, wrap); }
    void setCurrent(VirtualDesktop *to, void *)
    {
        current = to - desktops;
        note({1, double(current)});
    }
};
struct LogicalOutput
{
    Rect area;
    Rect geometry() const { return area; }
};
struct Window
{
    int number;
    LogicalOutput *screen = nullptr;
    RectF frame;
    bool allowed = true, resizing = false, full = false, deleted = false;
    bool isDeleted() const { return deleted; }
    bool isInteractiveResize() const { return resizing; }
    bool isFullScreen() const { return full; }
    LogicalOutput *output() const { return screen; }
    RectF frameGeometry() const { return frame; }
    void showOnScreenEdge() { note({2, double(number)}); }
    const Window *rules() const { return this; }
    QList<VirtualDesktop *> checkDesktops(const QList<VirtualDesktop *> &wanted) const { return allowed ? wanted : QList<VirtualDesktop *>{}; }
    void closed() { }
};
// The workspace, the pointer, the seat and the options, all in one.
struct Workspace
{
    static Workspace *self();
    Workspace *pointer() { return this; }
    Workspace *seat() { return this; }
    QList<LogicalOutput *> outputs() const { return screens; }
    Rect geometry() const
    {
        Rect all;
        for (const LogicalOutput *screen : screens) {
            all = all.united(screen->area);
        }
        return all;
    }
    Window *moveResizeWindow() const { return held; }
    Window *activeWindow() const { return active; }
    bool showingDesktop() const { return showing; }
    void setShowingDesktop(bool show) { note({3, double(showing = show)}); }
    bool isConstrained() const { return constrained; }
    bool isDragPointer() const { return dragging; }
    bool areButtonsPressed() const { return pressed; }
    bool isRollOverDesktops() const { return rolls; }
    void warp(const QPointF &to) { note({4, to.x(), to.y()}); }
    QList<LogicalOutput *> screens;
    Window *held = nullptr, *active = nullptr;
    bool showing = false, constrained = false, dragging = false, pressed = false, rolls = false;
};
static Workspace around, *options = &around;
Workspace *Workspace::self() { return &around; }
static Workspace *workspace() { return &around; }
static Workspace *input() { return &around; }
static Workspace *waylandServer() { return &around; }
struct Effects
{
    bool full = false;
    bool activeFullScreenEffect() const { return full; }
    bool hasActiveFullScreenEffect() const { return full; }
};
static Effects theEffects, *effects = &theEffects;

struct QAction
{
    int number;
    void trigger() { note({5, double(number)}); }
    void destroyed() { }
};
struct QDBusMessage
{
    static QString createMethodCall(const QString &service, const QString &path, const QString &interface, const QString &method) { return service + path + interface + method; }
};
struct QDBusConnection
{
    static QDBusConnection sessionBus() { return {}; }
    void asyncCall(const QString &call) { note({6, double(qHash(call, 0) % 1000003)}); }
};
struct OrgFreedesktopScreenSaverInterface
{
    OrgFreedesktopScreenSaverInterface(const QString &, const QString &, QDBusConnection) { }
    bool isValid() const { return true; }
    void Lock() { note({7}); }
};

// The settings file, with "group/name" for each entry. Entries that aren't there mean the usual.
static QMap<QString, QString> settings;
struct KConfigGroup
{
    QString group;
    QString name() const { return group; }
    QString text(const char *entry) const { return settings.value(group + QLatin1Char('/') + QLatin1StringView(entry)); }
    int readEntry(const char *entry, int usual) const { return text(entry).isNull() ? usual : text(entry).toInt(); }
    bool readEntry(const char *entry, bool usual) const { return text(entry).isNull() ? usual : text(entry) == u"true"; }
    QString readEntry(const char *entry, const char *usual) const { return text(entry).isNull() ? QString::fromUtf8(usual) : text(entry); }
};
struct KSharedConfig
{
    using Ptr = KSharedConfig *;
    KConfigGroup group(const QString &name) const { return {name}; }
};
static KSharedConfig theConfig;
struct KConfigWatcher
{
    using Ptr = std::shared_ptr<KConfigWatcher>;
    static Ptr create(KSharedConfig *) { return std::make_shared<KConfigWatcher>(); }
    void configChanged(const KConfigGroup &, const QByteArrayList &) { }
};
struct Application
{
    KSharedConfig *config() { return &theConfig; }
};
static Application *kwinApp()
{
    static Application app;
    return &app;
}

struct ScreenEdgeGestureRecognizer;
struct ScreenEdgeGesture
{
    ScreenEdgeGesture(ScreenEdgeGestureRecognizer *, SwipeDirection to, const RectF &) : direction(to) { }
    void setDirection(SwipeDirection to) { direction = to; }
    void setGeometry(const RectF &to) { geometry = to; }
    void triggered() { }
    void started() { }
    void cancelled() { }
    void progress(const QPointF &, qreal) { }
    SwipeDirection direction;
    RectF geometry;
    std::function<void()> trigger, cancel;
};
struct ScreenEdgeGestureRecognizer
{
    void addGesture(ScreenEdgeGesture *gesture) { note(8, gesture->geometry.toRect()), note({double(int(gesture->direction))}); }
    void removeGesture(ScreenEdgeGesture *gesture) { note(9, gesture->geometry.toRect()), note({double(int(gesture->direction))}); }
};

// What there is of QObject.
struct Teller
{
    std::function<void()> heard, unblock;
    virtual ~Teller() = default;
    template<typename Sender, typename Signal, typename Receiver, typename Slot, typename... More>
    static void connect(Sender *sender, Signal signal, Receiver *, Slot slot, More...)
    {
        if constexpr (std::is_base_of_v<Teller, Sender> && std::is_invocable_v<Slot>) {
            sender->heard = slot;
        } else if constexpr (std::is_same_v<Sender, ScreenEdgeGesture> && std::is_invocable_v<Slot>) {
            (signal == &ScreenEdgeGesture::triggered ? sender->trigger : sender->cancel) = slot;
        }
    }
    static void disconnect(auto...) { }
};
// Scripts say yes if the name of their function starts with it.
struct Meta
{
    static void invokeMethod(QObject *object, const char *slot, bool *answer, ElectricBorder border)
    {
        note({10, double(object->property("number").toInt()), double(border)});
        *answer = slot[0] == 'y';
    }
};
#define QMetaObject Meta
#undef Q_RETURN_ARG
#undef Q_ARG
#define Q_RETURN_ARG(type, value) &value
#define Q_ARG(type, value) value
#define KWIN_BUILD_SCREENLOCKER 1
#define SIGNALS                                                                                                                                \
    void Edge::approaching(ElectricBorder border, qreal factor, const Rect &geometry) { note(11, geometry), note({double(border), factor}); }  \
    void Edge::activatesForTouchGestureChanged() { note({12}), heard(); }                                                                      \
    void ScreenEdges::approaching(ElectricBorder, qreal, const Rect &) { }

namespace Before
{
#include "edgelife-class-old.inc"
SIGNALS
#include "edgelife-old.inc"
}
namespace After
{
#include "edgelife-class-new.inc"
SIGNALS
#include "edgelife-new.inc"
}

static void check(bool same, const char *what)
{
    if (!same && ++differences <= 12) {
        printf("differs: %s\n", what);
    }
}

static LogicalOutput screens[3];
static void someScreens()
{
    around.screens.clear();
    int x = 0;
    for (int i = 1 + roll(3); i > 0; --i) {
        const int width = 300 + roll(3) * 640, height = 200 + roll(3) * 400;
        screens[i - 1].area = Rect(x, roll(3) ? 0 : roll(300), width, height);
        around.screens << &screens[i - 1];
        x += width;
    }
}

static void someSettings()
{
    static const char *borders[] = {"TopLeft", "Top", "TopRight", "Right", "BottomRight", "Bottom", "BottomLeft", "Left"};
    static const char *actions[] = {"None", "ShowDesktop", "LockScreen", "krunner", "ACTIVITYMANAGER", "ApplicationLauncher", "something"};
    const auto set = [](const char *name, const QString &value) {
        if (roll(4)) {
            settings[QLatin1StringView(name)] = value;
        } else {
            settings.remove(QLatin1StringView(name));
        }
    };
    set("ScreenEdges/RemainActiveOnFullscreen", roll(2) ? "true" : "false");
    set("ScreenEdges/TouchTarget", QString::number(roll(3) ? 8 : 1 + roll(30)));
    set("Windows/ElectricBorderDelay", QString::number(roll(3) ? roll(400) : roll(2) ? -roll(100) : 2147483647));
    set("Windows/ElectricBorderCooldown", QString::number(roll(3) ? roll(600) : -roll(1000)));
    set("Windows/ElectricBorders", QString::number(roll(5) - 1));
    set("Windows/ElectricBorderPushbackPixels", QString::number(roll(4)));
    set("Windows/ElectricBorderAllScreenCorner", roll(2) ? "true" : "false");
    for (const char *border : borders) {
        for (const char *group : {"ElectricBorders/", "TouchEdges/"}) {
            set((QByteArray(group) + border).constData(), QString::fromUtf8(actions[roll(2) ? 0 : roll(7)]));
        }
    }
}

static void compare(const Before::ScreenEdges &a, const After::ScreenEdges &b, const char *after)
{
    const auto all = [](const auto &edges) {
        return std::tuple(edges.m_desktopSwitching, edges.m_desktopSwitchingMovingClients, edges.m_cursorPushBackDistance, edges.m_timeThreshold, edges.m_reactivateThreshold,
                          edges.m_virtualDesktopLayout, edges.m_touchTarget, edges.m_remainActiveOnFullscreen, edges.m_allScreenCorners, edges.m_touchCallbacks, edges.m_edges.size());
    };
    check(all(a) == all(b), "all edges together");
    for (size_t i = 0; i < std::min(a.m_edges.size(), b.m_edges.size()); ++i) {
        const auto one = [](const auto &edge) {
            return std::tuple(edge.m_border, edge.m_action, edge.m_touchAction, edge.m_reserved, edge.m_geometry, edge.m_approachGeometry, edge.m_lastTrigger, edge.m_lastReset,
                              edge.m_triggeredPoint, edge.m_callBacks, edge.m_approaching, edge.m_lastApproachingFactor, edge.m_blocked, edge.m_pushBackBlocked, edge.m_client,
                              edge.m_output, edge.m_gesture->direction, edge.m_gesture->geometry, edge.m_touchCallbacks.size());
        };
        check(one(*a.m_edges[i]) == one(*b.m_edges[i]), after);
        for (const auto [x, y] : std::views::zip(a.m_edges[i]->m_touchCallbacks, b.m_edges[i]->m_touchCallbacks)) {
            check(x.touchUpAction() == y.touchUpAction(), "who waits for fingers");
        }
    }
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 10000;
    static const char *names[] = {"screens", "settings", "a script", "a script that leaves", "a panel", "a finger's action", "an action that leaves", "the grid", "a full screen window",
                                  "a finger", "a finger that gives up", "a panel that closes", "the pointer"};
    long told[std::size(names)]{}, steps = 0;
    QObject scripts[3];
    QAction actions[3]{{0}, {1}, {2}};
    for (int i = 0; i < 3; ++i) {
        scripts[i].setProperty("number", i);
    }
    for (int round = 0; round < rounds; ++round) {
        someScreens();
        someSettings();
        Window panels[3]{{0}, {1}, {2}}, held{3}, active{4};
        around.held = around.active = nullptr;
        VirtualDesktopManager::self()->matrix = QSize(1 + roll(3), 1 + roll(3));
        auto a = std::make_unique<Before::ScreenEdges>();
        auto b = std::make_unique<After::ScreenEdges>();
        std::chrono::microseconds now(0);
        QPoint near;
        // The same for both, and what they tell others has to be the same as well.
        const auto both = [&](int what, auto &&act) {
            const auto start = std::pair(VirtualDesktopManager::self()->current, around.showing);
            theLog.clear();
            act(*a);
            const auto end = std::exchange(VirtualDesktopManager::self()->current, start.first);
            const auto log = std::exchange(theLog, {});
            around.showing = start.second;
            act(*b);
            check(log == theLog && end == VirtualDesktopManager::self()->current, names[what]);
            compare(*a, *b, names[what]);
            told[what] += log.size();
            ++steps;
        };
        both(1, [](auto &edges) {
            edges.reconfigure(); // without a file
            edges.setConfig(&theConfig);
            edges.init();
        });
        for (int step = 0; step < 50; ++step) {
            const int what = roll(2) ? 12 : roll(12);
            const ElectricBorder border = ElectricBorder(roll(ElectricNone + 1));
            const int who = roll(3);
            switch (what) {
            case 0:
                someScreens();
                both(what, [](auto &edges) { edges.recreateEdges(); });
                break;
            case 1:
                someSettings();
                both(what, [](auto &edges) { edges.reconfigure(); });
                break;
            case 2: {
                const char *slot = roll(2) ? "yes" : "no";
                both(what, [&](auto &edges) { edges.reserve(border, &scripts[who], slot); });
                break;
            }
            case 3:
                both(what, [&](auto &edges) { edges.unreserve(border, &scripts[who]); });
                break;
            case 4: {
                LogicalOutput *screen = around.screens[roll(around.screens.size())];
                panels[who].screen = screen, panels[who].deleted = roll(10) == 0;
                panels[who].frame = RectF(screen->area).adjusted(roll(0.0, 100.0), roll(0.0, 90.0), -roll(0.0, 100.0), -roll(0.0, 90.0));
                const ElectricBorder side = roll(6) ? ElectricBorder(roll(4) * 2) : border;
                both(what, [&](auto &edges) { note({double(edges.reserve(&panels[who], side))}); });
                break;
            }
            case 5: {
                const bool follows = roll(2);
                both(what, [&](auto &edges) {
                    follows ? edges.reserveTouch(border, &actions[who], [](ElectricBorder, const QPointF &, LogicalOutput *) { }) : edges.reserveTouch(border, &actions[who]);
                });
                break;
            }
            case 6:
                both(what, [&](auto &edges) { edges.unreserveTouch(border, &actions[who]); });
                break;
            case 7:
                VirtualDesktopManager::self()->matrix = QSize(1 + roll(3), 1 + roll(3));
                VirtualDesktopManager::self()->current = 0;
                both(what, [](auto &edges) { edges.updateLayout(); });
                break;
            case 8:
                around.active = roll(4) ? &active : nullptr;
                active.full = roll(4), active.frame = RectF(around.screens[roll(around.screens.size())]->area);
                theEffects.full = roll(5) == 0;
                both(what, [](auto &edges) { edges.checkBlocking(); });
                break;
            case 9:
            case 10:
                if (a->m_edges.size() == b->m_edges.size() && !a->m_edges.empty()) {
                    const size_t which = roll(a->m_edges.size());
                    both(what, [&](auto &edges) { what == 9 ? edges.m_edges[which]->m_gesture->trigger() : edges.m_edges[which]->m_gesture->cancel(); });
                }
                break;
            case 11:
                both(what, [&](auto &edges) { edges.deleteEdgeForClient(&panels[who]); });
                break;
            case 12: {
                if (a->m_edges.empty()) {
                    break;
                }
                if (roll(3) == 0) {
                    around.held = roll(3) ? nullptr : &held;
                    held.resizing = roll(3) == 0, held.allowed = roll(4);
                    around.constrained = roll(12) == 0, around.dragging = roll(8) == 0, around.pressed = around.held || roll(6) == 0;
                    around.rolls = roll(2), VirtualDesktopManager::self()->wraps = roll(2);
                    theEffects.full = roll(8) == 0;
                }
                if (roll(3) == 0) {
                    const Rect edge = a->m_edges[roll(a->m_edges.size())]->m_geometry;
                    near = QPoint(roll(2) ? edge.left() : edge.right() - 1, roll(2) ? edge.top() : edge.bottom() - 1);
                } else if (roll(4) == 0) {
                    near += QPoint(roll(40) - 20, roll(40) - 20);
                }
                now += std::chrono::milliseconds(roll(300));
                const bool again = roll(2);
                both(what, [&](auto &edges) {
                    for (const auto &edge : edges.m_edges) {
                        if (again && edge->unblock) {
                            edge->unblock();
                        }
                    }
                    edges.handlePointerMotion(near, now);
                    note({double(edges.inApproachGeometry(near))});
                });
                break;
            }
            }
        }
        around.held = nullptr;
    }
    printf("%ld changes:", steps);
    for (size_t i = 0; i < std::size(names); ++i) {
        printf(" %s %ld,", names[i], told[i]);
        // A script alone is nothing that anybody else hears of, and panels rarely close while the pointer is near.
        differences += told[i] == 0 && i != 2 && i != 11;
    }
    printf(" %d differ\n\n", differences);

    // Only ours has to survive this.
    {
        After::ScreenEdges edges;
        Window panel{0, around.screens[0], RectF(around.screens[0]->area)};
        around.constrained = around.dragging = around.pressed = false;
        edges.reserve(&panel, ElectricTop);
        effects = nullptr;
        edges.handlePointerMotion(around.screens[0]->area.topLeft() + QPoint(50, 0), 1s);
        effects = &theEffects;
    }

    printTimesHeader();
    someScreens();
    theEffects.full = false;
    for (const char *border : {"Top", "Right", "Bottom", "Left"}) {
        settings[QStringLiteral("ElectricBorders/") + QLatin1StringView(border)] = "krunner";
    }
    Before::ScreenEdges a;
    After::ScreenEdges b;
    a.setConfig(&theConfig), b.setConfig(&theConfig);
    a.init(), b.init();
    const auto read = [](auto &edges) { edges.reconfigure(), theLog.clear(); };
    printTimes("settings read", nanoseconds([&] { read(a); }), nanoseconds([&] { read(b); }));
    std::chrono::microseconds now(0);
    int x = 0;
    const auto move = [&](auto &edges) { edges.handlePointerMotion(QPointF(x++ % 300, 1), now += 8ms), theLog.clear(); };
    printTimes("moving the pointer", nanoseconds([&] { move(a); }), nanoseconds([&] { move(b); }));
    return differences != 0;
}
