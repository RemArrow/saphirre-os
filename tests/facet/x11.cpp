// What KWin decides about the windows of X11 programs, with its original code and with ours: what a new window gets, which
// requests are granted, who belongs to whom, and who was used last. The functions are cut out of x11window.cpp, events.cpp,
// netinfo.cpp, group.cpp and workspace.cpp, and get simple stand-ins for the rest. The same things happen to the same
// windows on both sides, and everything they do is written down in order. See tests/facet/compare.sh and x11.inc.
//
// Two mistakes of the original are gone in ours, so they are not compared:
// - Windows can end up as dialogs of each other in a circle, for example with two splash screens of a program that each have
//   a dialog of their own. The original then goes round until it crashes. Here it has to be the original that has
//   the circle and ours that doesn't, and nothing that follows is compared.
// - Its search for wrong parents never ends if the parents are already in a circle. No program can bring that about, because
//   every new parent is checked first. Ours stops.
#define QT_NO_DEBUG // as KWin is built for use, without Q_ASSERT
#include <QtCore>
#include <KF6/KWindowSystem/netwm_def.h>
#include <deque>
#include <xcb/sync.h>
#include <xcb/xproto.h>

#include "compare.h"
#include "core/rect.h"
#include "effect/globals.h"
#include "facet/maximize.h"
#include "facet/x11.h"
#include "utils/gravity.h"
#include "utils/serial.h"

#define KWIN_BUILD_ACTIVITIES 1
#define KWIN_BUILD_X11 1
#undef qCDebug
#define qCDebug(category) QNoDebug()
#undef qCWarning
#define qCWarning(...) QNoDebug()
#undef qobject_cast
#define qobject_cast dynamic_cast

// As in KWindowSystem's kxutils.cpp
int NET::timestampCompare(unsigned long time1, unsigned long time2) { return quint32(time1) == quint32(time2) ? 0 : quint32(time1 - time2) < 0x7fffffffU ? 1 : -1; }

namespace KWin
{
enum class DecorationMode { None, Client, Shadow, Server };
}
using namespace KWin;
enum class FocusStealingPreventionLevel { None, Low, Medium, High, Extreme };
#include "x11-session.inc"
static const QPoint invalidPoint(INT_MIN, INT_MIN);

// What a window does, in order.
struct Entry
{
    const char *what;
    std::array<double, 8> numbers;
    bool operator==(const Entry &other) const
    {
        return !strcmp(what, other.what) && std::ranges::equal(numbers, other.numbers, [](double a, double b) { return a == b || (std::isnan(a) && std::isnan(b)); });
    }
};
using Journal = std::vector<Entry>;
static Journal *journal = nullptr;
static void note(const char *what, std::initializer_list<double> numbers = {})
{
    if (journal) {
        journal->push_back({what, {}});
        std::ranges::copy(numbers, journal->back().numbers.begin());
    }
}
static void note(const char *what, const RectF &rect) { note(what, {rect.left(), rect.top(), rect.right(), rect.bottom()}); }

struct VirtualDesktop
{
    int id;
};
static double number(const QList<VirtualDesktop *> &list)
{
    double all = 0;
    for (const VirtualDesktop *desktop : list) {
        all = 10 * all + desktop->id;
    }
    return all;
}
static double number(const QStringList &list)
{
    double all = 0;
    for (const QString &activity : list) {
        all = 128 * all + activity[0].unicode();
    }
    return all;
}
struct LogicalOutput
{
    Rect area;
    Rect geometry() const { return area; }
    RectF geometryF() const { return area; }
};
static LogicalOutput screens[]{{Rect(0, 0, 1920, 1080)}, {Rect(1920, 100, 1280, 1024)}};

// Everything around the windows
static struct Desk
{
    int desktop = 1, active = -1, startedOn = -1;
    bool saving = false, used = false, awake = true, locked = false, frames = true, shadows = false, movable = true, reasonable = true;
    int level = 2, buttons = 0, fingers = 0;
    uint32_t now = 5'000'000, started = 0, serial = 1000;
    double scale = 1;
    std::optional<SessionInfo> session;
    std::vector<uint32_t> emulated;

    // The application, the screen locker and the X server
    uint32_t x11Time() const { return now; }
    uint32_t x11RootWindow() const { return 1; }
    xcb_connection_t *x11Connection() const { return nullptr; }
    double xwaylandScale() const { return scale; }
    bool isScreenLocked() const { return locked; }

    // The devices
    Qt::MouseButtons qtButtonStates() const { return Qt::MouseButtons::fromInt(buttons); }
    const Desk *touch() const { return this; }
    const Desk *pointer() const { return this; }
    int touchPointCount() const { return fingers; }
    void warp(const QPointF &at) const { note("pointer to", {at.x(), at.y()}); }
} desk;
static const Desk *kwinApp() { return &desk; }
static const Desk *waylandServer() { return &desk; }
static const Desk *input() { return &desk; }

struct VirtualDesktopManager
{
    VirtualDesktop list[3]{{1}, {2}, {3}};
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager all;
        return &all;
    }
    VirtualDesktop *desktopForX11Id(int id) { return id > 0 && id <= 3 ? &list[id - 1] : nullptr; }
    VirtualDesktop *currentDesktop(const LogicalOutput *) { return &list[desk.desktop - 1]; }
    void setCurrent(int id, const LogicalOutput *)
    {
        note("to desktop", {double(id)});
        desk.desktop = id;
    }
};
struct Options
{
    enum { MouseMove, MouseUnrestrictedMove, MouseUnrestrictedResize };
    bool interactiveWindowMoveEnabled() const { return desk.movable; }
    bool focusPolicyIsReasonable() const { return desk.reasonable; }
    FocusStealingPreventionLevel focusStealingPreventionLevel() const { return FocusStealingPreventionLevel(desk.level); }
};
static const Options theOptions, *options = &theOptions;
struct Rules
{
    enum { All = 4095 };
};
namespace KDecoration3
{
enum class Style { Titled, Shadow };
}
namespace Decoration
{
struct DecorationBridge
{
    static bool hasPlugin() { return desk.frames; }
    static QList<KDecoration3::Style> supportedStyles() { return desk.shadows ? QList{KDecoration3::Style::Shadow} : QList<KDecoration3::Style>(); }
};
}
static struct Activities
{
    QString current() const { return QStringLiteral("a"); }
} theActivities;
static struct Placement
{
    std::optional<QPointF> place(const void *, const RectF &area) const
    {
        note("place wanted in", area);
        return desk.used ? std::nullopt : std::optional(area.topLeft() + QPointF(40, 50));
    }
} thePlacement;
struct Rooms
{
    QList<LogicalOutput *> outputs() const { return {&screens[0], &screens[1]}; }
    LogicalOutput *xineramaIndexToOutput(int index) const { return index == 0 || index == 1 ? &screens[index] : nullptr; }
    LogicalOutput *activeOutput() const { return &screens[1]; }
    RectF clientArea(clientAreaOption option, const void *, const LogicalOutput *output) const
    {
        const RectF all(0, 0, 3200, 1124);
        return option == FullArea ? all : option == ScreenArea ? output->geometryF() : output->geometryF().adjusted(0, 0, 0, -44);
    }
    RectF clientArea(clientAreaOption option, const void *, const QPointF &at) const { return clientArea(option, nullptr, &screens[at.x() >= 1920]); }
};
struct KStartupInfoId
{
    uint32_t time = 0;
    uint32_t timestamp() const { return time; }
};
struct KStartupInfoData
{
    int screen = -1;
    int xinerama() const { return screen; }
};
struct Atoms
{
    int wm_protocols = 1, net_wm_sync_request = 2, xwayland_xrandr_emulation = 3;
};
static const Atoms theAtoms, *atoms = &theAtoms;
struct Timer
{
    explicit Timer(void *) { }
    void setSingleShot(bool) { }
    void start(int time) { note("timer", {double(time)}); }
    void stop() { note("timer stopped"); }
    void timeout() { }
};
#define QTimer Timer

namespace Xcb
{
#include "x11-units.inc"
// 200 to 204 are inside of a window, and nobody knows 300
struct Tree
{
    uint32_t parent;
    explicit Tree(uint32_t id) : parent(id >= 200 && id < 205 ? (id % 2 ? id - 1 : id / 2 + 1) : id == 300 ? 0 : 1) { note("looked for the parent of", {double(id)}); }
    bool isNull() const { return !parent; }
    const Tree *operator->() const { return this; }
};
struct TransientFor
{
    bool there;
    uint32_t id;
    std::optional<uint32_t> getTransientFor() const { return there ? std::optional(id) : std::nullopt; }
};
static void setTransientFor(uint32_t window, uint32_t to) { note("property", {double(window), double(to)}); }
struct Property
{
    template<typename... T>
    explicit Property(T &&...) { }
    template<typename T>
    std::optional<std::span<T>> array() { return desk.emulated.empty() ? std::nullopt : std::optional(std::span<T>(desk.emulated)); }
};
}
static int configured(xcb_connection_t *, uint32_t window, uint32_t mask, const uint32_t *values)
{
    std::array<double, 5> sent{};
    std::copy_n(values, std::popcount(mask), sent.begin());
    note("configured", {double(window), double(mask), sent[0], sent[1], sent[2], sent[3], sent[4]});
    return 0;
}
#define xcb_configure_window configured

struct NativeGeometry
{
    Rect place;
    Rect rect() const { return place; }
};
struct Client
{
    uint32_t id;
    Rect place;
    operator uint32_t() const { return id; }
    QSize size() const { return place.size(); }
    QPoint position() const { return place.topLeft(); }
    void setGeometry(const Rect &to) { note("moved and resized", RectF(to)); }
    void move(const QPoint &to) { note("moved", {double(to.x()), double(to.y())}); }
    void setBorderWidth(int width) { note("border", {double(width)}); }
    void lower() { note("to the bottom"); }
};
// What the program says about its window
struct Info
{
    NET::States flags;
    WindowType type = WindowType::Normal;
    bool override = false, iconic = false;
    uint32_t leader = 0, used = UINT32_MAX;
    WindowType windowTypeIn(NET::WindowTypes mask) const { return type != WindowType::Unknown && mask & NET::WindowTypeMask(1u << int(type)) ? type : WindowType::Unknown; }
    NET::WindowType windowType(NET::WindowTypes mask) const { return NET::WindowType(override && mask & NET::OverrideMask ? WindowType::Override : windowTypeIn(mask)); }
    NET::States state() const { return flags; }
    NET::MappingState initialMappingState() const { return iconic ? NET::Iconic : NET::Visible; }
    uint32_t groupLeader() const { return leader; }
    uint32_t userTime() const { return used; }
    double opacityF() const { return 0.9; }
    void setState(NET::States state, NET::States mask) { note("told the state", {double(state.toInt()), double(mask.toInt())}); }
    void setDesktop(int id) { note("told the desktop", {double(id)}); }
    void setAllowedActions(NET::Actions actions) { note("told the actions", {double(actions.toInt())}); }
};
struct Motif
{
    bool moves = true, resizes = true, closes = true;
    bool move() const { return moves; }
    bool resize() const { return resizes; }
    bool close() const { return closes; }
};
struct GeometryHints
{
    bool position = false;
    bool hasPosition() const { return position; }
};

// What the user decided about a window. New windows are written down.
struct WindowRules
{
    std::optional<bool> small, ignore, full, state;
    std::optional<QPointF> at;
    std::optional<QSizeF> size;
    std::optional<int> mode, desktop;
    std::optional<FocusStealingPreventionLevel> level;
    template<typename T>
    static T fresh(const char *what, const T &value, bool init, double shown)
    {
        note(what, {shown, double(init)});
        return value;
    }
    bool checkMinimize(bool set) const { return small.value_or(set); }
    bool checkMinimize(bool set, bool init) const { return fresh("rule: minimized", small.value_or(set), init, set); }
    bool checkFullScreen(bool set) const { return full.value_or(set); }
    bool checkFullScreen(bool set, bool init) const { return fresh("rule: full screen", full.value_or(set), init, set); }
    bool checkIgnoreGeometry(bool set, bool init) const { return fresh("rule: place ignored", ignore.value_or(set), init, set); }
    MaximizeMode checkMaximize(MaximizeMode asked) const { return MaximizeMode(mode.value_or(asked)); }
    MaximizeMode checkMaximize(MaximizeMode asked, bool init) const { return fresh("rule: maximized", MaximizeMode(mode.value_or(asked)), init, asked); }
    QPointF checkPosition(const QPointF &place) const { return at.value_or(place); }
    std::optional<QPointF> checkPositionSafe(bool init) const { return fresh("rule: place", at, init, 0); }
    QSizeF checkSize(const QSizeF &other) const { return size.value_or(other); }
    QSizeF checkSize(const QSizeF &other, bool init) const { return fresh("rule: size", size.value_or(other), init, other.width() + other.height() / 8192); }
    QString checkShortcut(const QString &keys, bool init) const { return fresh("rule: shortcut", keys, init, keys.size()); }
    DecorationPolicy checkDecorationPolicy(DecorationPolicy policy, bool init) const { return fresh("rule: frame", policy, init, double(policy)); }
    QStringList checkActivity(const QStringList &list, bool init) const { return fresh("rule: activities", state ? QStringList{QStringLiteral("b")} : list, init, number(list)); }
    LogicalOutput *checkOutput(LogicalOutput *output, bool init) const { return fresh("rule: screen", state ? &screens[0] : output, init, output - screens); }
    QList<VirtualDesktop *> checkDesktops(const QList<VirtualDesktop *> &list, bool init) const
    {
        return fresh("rule: desktops", desktop ? QList{VirtualDesktopManager::self()->desktopForX11Id(*desktop)} : list, init, number(list));
    }
    bool checkKeepAbove(bool set, bool init) const { return fresh("rule: above", state.value_or(set), init, set); }
    bool checkKeepBelow(bool set, bool init) const { return fresh("rule: below", set, init, set); }
    bool checkSkipTaskbar(bool set, bool init) const { return fresh("rule: taskbar", state.value_or(set), init, set); }
    bool checkSkipPager(bool set, bool init) const { return fresh("rule: pager", set, init, set); }
    bool checkSkipSwitcher(bool set, bool init) const { return fresh("rule: switcher", set, init, set); }
    double checkOpacityInactive(double opacity) const { return opacity; }
    FocusStealingPreventionLevel checkFSP(FocusStealingPreventionLevel other) const { return level.value_or(other); }
};

// All about a window that doesn't depend on whose code it is
struct Facts
{
    enum FullScreenMode { FullScreenNone, FullScreenNormal } m_fullscreenMode = FullScreenNone;
    uint32_t id = 0, leader = 0, hint = 0, m_userTime = 0;
    int process = 7;
    QString machine, program, role;
    Info properties;
    Motif m_motif;
    GeometryHints m_geometryHints;
    WindowRules rule;
    bool hinted = false, modern = true, allowed = true, starts = true, decorated = false, activitiesDefined = false, counts = true;
    bool m_unmanaged = false, m_managed = true, m_minimized = false, m_hidden = false, m_hiddenByShowDesktop = false, m_wantsTab = true, m_wantsNoDecoration = false, m_override = false;
    bool wantsNoTask = false, noTask = false, moved = false, resized = false;
    MaximizeMode max_mode = MaximizeRestore;
    DecorationPolicy m_decorationPolicy = DecorationPolicy::ClientPreference;
    Gravity::Kind pulled = Gravity::Center;
    QMarginsF borders, m_clientFrameExtents;
    QSizeF least, most;
    RectF m_frameGeometry, restore, fullRestore;
    Rect native;
    LogicalOutput *m_moveResizeOutput = &screens[0];
    QList<VirtualDesktop *> m_desktops;
    QStringList m_activityList;
    xcb_sync_int64_t counter{};
};
// Something that happens. It has random numbers for everything that any of them needs.
struct Step
{
    int what, who, other, number, mask;
    uint32_t hint, time;
    bool yes;
    QPointF place;
    Rect rect;
    xcb_configure_request_event_t request;
};
struct Knot
{
    std::vector<Facts> windows;
    std::vector<int> groups, parents;
    std::vector<std::vector<int>> dialogs;
};

namespace Before
{
#include "x11.inc"
#include "x11-old.inc"
}
namespace After
{
#include "x11.inc"
using namespace KWin::Facet::X11;
#include "x11-new.inc"
}

static const char *const names[]{
    "another parent", "another group", "closed", "new", "same program", "asks for a state", "asks for a place", "asks for a place in the stack", "says it has the keyboard", "asks for the keyboard", "wants to be moved",
    "used", "what it may do", "in step with its program", "not managed yet", "pretended screen size", "inside and outside", "asked by a panel", "first time",
};
static constexpr int kinds = std::size(names);

static double number(double from, double to) { return roll(2) ? std::round(roll(from, to)) : roll(3) ? std::round(roll(from, to) * 1.25) / 1.25 : roll(from, to); }
static bool rarely(int often = 12) { return roll(often) == 0; }
static uint32_t moment()
{
    static const uint32_t special[]{0, UINT32_MAX, 1, UINT32_MAX - 1, 0x7ffffffe, 0x7fffffff, 0x80000000, 0x80000001};
    return roll(3) ? 4'000'000 + roll(2'000'000) : special[roll(8)];
}
static WindowType kind()
{
    static const int types[]{-1, 0, 1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18};
    return WindowType(rarely(3) ? types[roll(std::size(types))] : roll(2) ? 0 : roll(2) ? 5 : roll(2) ? 9 : -1);
}
static uint32_t whom() { return roll(4) ? 100 + roll(9) : roll(2) ? roll(2) : roll(2) ? 200 + roll(5) : 300; }

static Facts invent(int index)
{
    static const char *const roles[]{"", "main", "main#1", "main#2", "#"};
    Facts facts;
    facts.id = 100 + index;
    facts.leader = roll(3) ? 0 : 50 + roll(2);
    facts.hinted = roll(2);
    facts.hint = facts.hinted ? whom() : 0;
    facts.m_userTime = moment();
    facts.process = rarely() ? 0 : 7 + rarely(3);
    facts.machine = rarely() ? QStringLiteral("other") : QString();
    facts.program = rarely(4) ? QStringLiteral("other") : QString();
    facts.role = QString::fromLatin1(roles[roll(5)]);
    facts.properties = {NET::States::fromInt(rarely(3) ? roll(8192) : 0), kind(), rarely(), rarely(5), roll(3) ? 0u : roll(2) ? 60 + roll(2) : 100 + roll(9), roll(2) ? UINT32_MAX : moment()};
    facts.m_motif = {!rarely(4), !rarely(4), !rarely()};
    facts.m_geometryHints.position = roll(2);
    if (rarely(3)) {
        WindowRules &rules = facts.rule;
        if (!roll(4)) rules.small = roll(2);
        if (!roll(4)) rules.ignore = roll(2);
        if (!roll(4)) rules.full = roll(2);
        if (!roll(4)) rules.state = roll(2);
        if (!roll(4)) rules.at = QPointF(number(-100, 2500), number(-100, 900));
        if (!roll(4)) rules.size = QSizeF(number(1, 2000), number(1, 1200));
        if (!roll(4)) rules.mode = roll(4);
        if (!roll(4)) rules.desktop = 1 + roll(3);
        if (!roll(4)) rules.level = FocusStealingPreventionLevel(roll(5));
    }
    facts.modern = !rarely(4), facts.allowed = roll(2), facts.starts = roll(2), facts.decorated = roll(2), facts.activitiesDefined = roll(2), facts.counts = !rarely(5);
    facts.m_unmanaged = rarely(), facts.m_managed = !rarely(), facts.m_minimized = rarely(4), facts.m_hidden = rarely(), facts.m_hiddenByShowDesktop = rarely();
    facts.m_wantsTab = !rarely(4), facts.m_wantsNoDecoration = rarely(4), facts.wantsNoTask = rarely(), facts.noTask = rarely();
    facts.moved = rarely(), facts.resized = rarely();
    facts.m_fullscreenMode = rarely(6) ? Facts::FullScreenNormal : Facts::FullScreenNone;
    facts.max_mode = MaximizeMode(roll(2) ? 0 : roll(4));
    facts.m_decorationPolicy = DecorationPolicy(roll(2) ? 1 : roll(4));
    facts.pulled = Gravity::Kind(roll(9));
    facts.borders = roll(2) ? QMarginsF(4, 30, 4, 4) : QMarginsF(number(0, 12), number(0, 60), number(0, 12), number(0, 12));
    facts.m_clientFrameExtents = roll(2) ? QMarginsF() : QMarginsF(number(0, 40), number(0, 40), number(0, 40), number(0, 40));
    facts.least = QSizeF(roll(400), roll(300));
    facts.most = roll(3) ? QSizeF(INT_MAX, INT_MAX) : roll(2) ? facts.least : QSizeF(roll(900), roll(700));
    facts.native = Rect(roll(3500) - 200, roll(1500) - 200, 1 + roll(rarely(4) ? 3500 : 1200), 1 + roll(rarely(4) ? 1500 : 800));
    facts.m_frameGeometry = roll(2) ? RectF(facts.native) : RectF(number(-200, 3000), number(-200, 1000), number(1, 2000), number(1, 1200));
    facts.m_moveResizeOutput = &screens[roll(2)];
    for (int i = 0; i < 3; ++i) {
        if (rarely(3)) {
            facts.m_desktops << VirtualDesktopManager::self()->desktopForX11Id(i + 1);
        }
    }
    facts.m_activityList = roll(3) ? QStringList() : roll(2) ? QStringList{QStringLiteral("a")} : QStringList{QStringLiteral("b")};
    facts.counter = {rarely(3) ? INT32_MAX : roll(3), rarely(3) ? UINT32_MAX - roll(4) : uint32_t(roll(9))};
    return facts;
}

static Desk furnish()
{
    Desk desk;
    desk.desktop = 1 + roll(3), desk.active = roll(4) - 1, desk.startedOn = roll(4) - 1;
    desk.saving = rarely(5), desk.used = roll(2), desk.awake = !rarely(), desk.locked = rarely(), desk.frames = !rarely(), desk.shadows = roll(2), desk.movable = !rarely(), desk.reasonable = !rarely();
    desk.level = roll(5), desk.buttons = roll(2) ? 0 : roll(32), desk.fingers = rarely(4);
    desk.now = moment(), desk.started = roll(2) ? 0 : moment(), desk.serial = moment();
    desk.scale = roll(2) ? 1 : roll(2) ? 1.25 : 1.7;
    if (rarely(4)) {
        const auto rect = [] { return RectF(number(-200, 3000), number(-200, 1000), number(1, 2000), number(1, 1200)); };
        SessionInfo &session = desk.session.emplace();
        session.geometry = rect(), session.restore = rect(), session.fsrestore = rect();
        session.maximized = roll(4), session.fullscreen = rarely(4), session.desktop = roll(5), session.minimized = roll(2), session.onAllDesktops = rarely(4);
        session.keepAbove = roll(2), session.keepBelow = roll(2), session.skipTaskbar = roll(2), session.skipPager = roll(2), session.skipSwitcher = roll(2);
        session.decorationPolicy = DecorationPolicy(roll(4)), session.shortcut = roll(2) ? QStringLiteral("F1") : QString(), session.active = roll(2), session.stackingOrder = roll(4) - 1;
        session.opacity = 0.5, session.activities = roll(2) ? QStringList{QStringLiteral("b")} : QStringList();
    }
    if (roll(2)) {
        for (int i = 0, count = roll(13); i < count; ++i) {
            const int sizes[]{0, 0, 640, 480, 1920, 100, 800, 600, 0, 0, 1024, 768};
            desk.emulated.push_back(rarely() ? 7 : sizes[(i + (i < 4 && desk.used ? 4 : 0)) % 12]);
        }
    }
    return desk;
}

static Step step()
{
    Step step{
        .what = roll(3) ? roll(kinds) : roll(5),
        .who = roll(100),
        .other = roll(100),
        .number = int(dice()),
        .mask = int(dice()),
        .hint = whom(),
        .time = moment(),
        .yes = bool(roll(2)),
        .place = QPointF(number(-300, 3500), number(-300, 1500)),
        .rect = Rect(roll(3000), roll(1000), 1 + roll(2000), 1 + roll(1000)),
        .request = {},
    };
    step.number &= INT_MAX;
    step.mask &= roll(2) ? 8191 : INT_MAX;
    if (step.what == 1) {
        step.hint = roll(2) ? 0 : roll(2) ? 60 + roll(2) : 100 + roll(9);
    }
    step.request.stack_mode = roll(5), step.request.parent = 1 + rarely(4), step.request.window = 100 + roll(9), step.request.sibling = roll(2) ? 0 : 100 + roll(9);
    step.request.x = roll(5000) - 1000, step.request.y = roll(5000) - 1000, step.request.width = roll(4000), step.request.height = roll(3000), step.request.border_width = roll(5);
    step.request.value_mask = roll(128);
    return step;
}

static void show(const char *who, const Journal &list)
{
    printf("  %s:\n", who);
    for (const Entry &entry : list) {
        printf("    %-26s", entry.what);
        for (const double number : entry.numbers) {
            printf(" %g", number);
        }
        printf("\n");
    }
}
static long circles = 0;
// Something on both sides, and what they did. Nothing more can be compared if it's not the same.
template<bool follow = true, typename F, typename G>
static bool same(const char *what, const Desk &given, F &&original, G &&ours)
{
    static Journal there, here;
    there.clear(), here.clear();
    desk = given;
    journal = &there;
    original();
    const Desk after = desk;
    desk = given;
    journal = &here;
    ours();
    journal = nullptr;
    const bool wrong = follow && After::circle();
    if (follow && !wrong && Before::circle()) {
        ++circles;
        return false;
    }
    const bool equal = !wrong && there == here && after.desktop == desk.desktop;
    if (!equal && ++differences <= 5) {
        printf("%s: %s\n", what, wrong ? "a circle in ours" : "different");
        const size_t first = std::ranges::mismatch(there, here).in1 - there.begin();
        const auto around = [first](const Journal &list) { return Journal(list.begin() + std::min(list.size(), first - std::min<size_t>(first, 2)), list.begin() + std::min(list.size(), first + 3)); };
        show("original", around(there));
        show("ours", around(here));
    }
    return equal;
}

// What only ours is asked
static void checkOurs()
{
    // Two windows that are each other's parent, and a dialog of the first one
    Knot knot;
    knot.windows = {invent(0), invent(1), invent(2)};
    knot.groups = {0, 0, 0};
    knot.parents = {1, 0, -2};
    knot.dialogs = {{1, 2}, {0}, {}};
    After::tangle(knot);
    After::theWindows[0].checkGroupTransients();
    const bool parent = After::theWindows[2].verifyTransientFor(100, true) == 1; // the whole group
    printf("parents in a circle: %s\n\n", parent ? "found" : "NOT FOUND");
    differences += !parent;
    After::leave();
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 60000;
    long happened[kinds]{}, wrong[kinds]{};
    for (int round = 0; round < rounds; ++round) {
        Desk now = furnish();
        const int count = 1 + roll(8);
        bool equal = true;
        for (int i = 0; i < count && equal; ++i) {
            const Facts facts = invent(i);
            equal = same("a new window", now, [&] { Before::meet(facts); Before::look(); }, [&] { After::meet(facts); After::look(); });
        }
        if (equal && now.active >= 0 && now.active < count) {
            Before::theWorkspace.active = &Before::theWindows[now.active];
            After::theWorkspace.active = &After::theWindows[now.active];
        }
        for (int i = 0; i < 12 && equal; ++i) {
            const Step next = step();
            ++happened[next.what];
            const int before = differences;
            equal = same(names[next.what], now, [&] { Before::happen(next); Before::look(); }, [&] { After::happen(next); After::look(); });
            wrong[next.what] += differences - before;
            now.desktop = desk.desktop;
        }
        Before::leave();
        After::leave();
    }
    for (int i = 0; i < kinds; ++i) {
        printf("%-30s %8ld times, %ld differ\n", names[i], happened[i], wrong[i]);
    }
    printf("%d stories, %d differ, %ld end with a circle in the original\n", rounds, differences, circles);

    // Each one a dialog of the one before: more than twenty are as bad as a circle.
    for (int i = 0; i < 25; ++i) {
        const Facts facts{.id = uint32_t(100 + i), .hint = i ? 99u + i : 0, .hinted = i > 0};
        same("a long chain", {}, [&] { Before::meet(facts); Before::look(); }, [&] { After::meet(facts); After::look(); });
    }
    Before::leave();
    After::leave();

    // Windows that hang together in any way
    const int told = differences;
    const long ended = circles;
    long links = 0, taken = 0;
    for (int round = 0; round < rounds; ++round) {
        Knot knot;
        const int count = 2 + roll(9);
        const bool any = round % 2;
        for (int i = 0; i < count; ++i) {
            knot.windows.push_back(Facts{.id = uint32_t(100 + i)});
            knot.groups.push_back(roll(4) ? 0 : roll(3));
            // The others that came first, or any if only questions are asked. Only one group has dialogs of all its windows, because
            // the groups are checked one after the other.
            knot.parents.push_back(roll(2) ? -1 - (any || !knot.groups.back() ? roll(2) : 0) : any ? roll(count) : i ? roll(i) : -1);
        }
        for (int i = 0; i < count; ++i) {
            auto &dialogs = knot.dialogs.emplace_back();
            for (int other = 0; other < count; ++other) {
                const int parent = knot.parents[other];
                if (any ? rarely(3) : parent == i || (parent == -2 && other != i && knot.groups[i] == knot.groups[other] && rarely(3))) {
                    dialogs.push_back(other);
                }
            }
        }
        Before::tangle(knot);
        After::tangle(knot);
        if (any) {
            same<false>("questions", {}, Before::ask, After::ask);
        } else {
            same("loops", {}, [] { Before::untangle(); Before::look(); }, [] { After::untangle(); After::look(); });
            for (int i = 0; i < count; ++i) {
                links += knot.dialogs[i].size(), taken += knot.dialogs[i].size() - After::theWindows[i].m_transients.size();
            }
        }
        Before::leave();
        After::leave();
    }
    printf("%d knots with %ld dialogs, %ld of them taken away: %d differ, %ld have a circle in the original\n", rounds, links, taken, differences - told, circles - ended);
    checkOurs();

    printTimesHeader();
    desk = {};
    const auto time = [](const char *name, auto &&before, auto &&after) { printTimes(name, nanoseconds(before), nanoseconds(after)); };
    Facts facts;
    facts.borders = QMarginsF(4, 30, 4, 4);
    facts.decorated = true;
    facts.most = QSizeF(INT_MAX, INT_MAX);
    facts.native = Rect(100, 100, 800, 600);
    facts.m_frameGeometry = RectF(100, 100, 808, 634);
    facts.properties.leader = 60;
    // A program with 20 windows, every fourth one a dialog of all that came before
    for (int i = 0; i < 20; ++i) {
        facts.id = 100 + i;
        facts.hinted = i % 4 == 3;
        facts.hint = 1;
        Before::meet(facts);
        After::meet(facts);
    }
    auto &before = Before::theWindows[7];
    auto &after = After::theWindows[7];
    const QPointF at(300, 200);
    time("inside to outside", [&] { keep(before.clientPosToFramePos(at)); }, [&] { keep(after.clientPosToFramePos(at)); });
    time("inside to outside, size", [&] { keep(before.clientSizeToFrameSize(QSizeF(800, 600))); }, [&] { keep(after.clientSizeToFrameSize(QSizeF(800, 600))); });
    time("window type", [&] { keep(before.windowType()); }, [&] { keep(after.windowType()); });
    time("may be resized", [&] { keep(before.isResizable()); }, [&] { keep(after.isResizable()); });
    time("allowed actions", [&] { before.updateAllowedActions(); }, [&] { after.updateAllowedActions(); });
    time("shown or hidden", [&] { before.updateVisibility(); }, [&] { after.updateVisibility(); });
    time("in step with its program", [&] { before.sendSyncRequest(); before.ackSync(); before.finishSync(); }, [&] { after.sendSyncRequest(); after.ackSync(); after.finishSync(); });
    time("time of use", [&] { before.updateUserTime(); keep(before.userTime()); }, [&] { after.updateUserTime(); keep(after.userTime()); });
    time("same program", [&] { keep(Before::X11Window::belongToSameApplication(&before, &Before::theWindows[4])); }, [&] { keep(After::X11Window::belongToSameApplication(&after, &After::theWindows[4])); });
    time("dialog, direct", [&] { keep(Before::theWindows[4].hasTransient(&before, false)); }, [&] { keep(After::theWindows[4].hasTransient(&after, false)); });
    time("dialog, of 20 windows", [&] { keep(Before::theWindows[9].hasTransient(&before, true)); }, [&] { keep(After::theWindows[9].hasTransient(&after, true)); });
    time("loops, 20 windows", [&] { before.checkGroupTransients(); }, [&] { after.checkGroupTransients(); });
    time("a new window", [&] { before.arrive(false); }, [&] { after.arrive(false); });
    Before::leave();
    After::leave();
    return differences != 0;
}
