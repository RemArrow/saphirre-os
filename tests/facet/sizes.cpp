// How big windows may be, and where they go when they get maximized, tiled or full screen, or when a screen or a panel
// changes, with KWin's original code and with ours. Both are cut out of window.cpp, x11window.cpp and xdgshellwindow.cpp
// and get simple stand-ins for the rest. The same things happen to the same windows on both sides, and everything they
// do is written down in order. See tests/facet/compare.sh.
//
// The original is not asked where it stops with an error or uses memory that nobody has written to:
// - a window whose smallest size is larger than its biggest one. Arch builds KWin so that std::clamp stops the program
//   then. In ours, the smallest size counts, as for X11 windows. Only KWin's own windows can be like that.
// - the shortcut to the next tile with a mode that has no side. Ours does nothing.
// - an X11 window that is maximized in one direction, when a rule of the user forces it to be maximized in the other one.
//   The original restores it first, the rule makes the same out of that again, and it calls itself until the memory for
//   it is full. Ours goes there directly.
#define QT_NO_DEBUG // as KWin is built for use, without Q_ASSERT
#include <QtCore>
#include <cmath>
#include <deque>
#include <variant>
#include <xcb/xproto.h>

#include "compare.h"
#include "core/rect.h"
#include "effect/globals.h"
#include "facet/area.h"
#include "facet/drag.h"
#include "facet/limits.h"
#include "facet/maximize.h"
#include "facet/tiles.h"
#include "facet/x11.h"

#undef qCDebug
#define qCDebug(category) QNoDebug()
#undef qCWarning
#define qCWarning(category, ...) QNoDebug()

Q_DECLARE_OPERATORS_FOR_FLAGS(KWin::QuickTileMode)
using namespace KWin;
using PlacementCommand = std::variant<QPointF, RectF, MaximizeMode>;

// What a window does, in order.
struct Entry
{
    const char *what;
    std::array<double, 6> numbers;
    bool operator==(const Entry &other) const
    {
        return !strcmp(what, other.what) && std::ranges::equal(numbers, other.numbers, [](double a, double b) { return a == b || (std::isnan(a) && std::isnan(b)); });
    }
};
static std::vector<Entry> *journal = nullptr;
static void note(const char *what, std::initializer_list<double> numbers = {})
{
    if (journal) {
        journal->push_back({what, {}});
        std::ranges::copy(numbers, journal->back().numbers.begin());
    }
}
static void note(const char *what, const RectF &rect) { note(what, {rect.left(), rect.top(), rect.right(), rect.bottom()}); }
static void note(const char *what, const QSizeF &size) { note(what, {size.width(), size.height()}); }
static void note(const char *what, const QPointF &point) { note(what, {point.x(), point.y()}); }
static void note(const char *what, const QSizeF &size, const RectF &rect) { note(what, {size.width(), size.height(), rect.left(), rect.top(), rect.right(), rect.bottom()}); }

struct LogicalOutput
{
    Rect area;
    int number;
    RectF work; // without panels
    Rect geometry() const { return area; }
    RectF geometryF() const { return area; }
};
struct World
{
    enum Direction { DirectionNorth, DirectionEast, DirectionSouth, DirectionWest };
    std::vector<LogicalOutput> screens;
    RectF all, work;
    bool rearranging = false;
    QHash<const LogicalOutput *, Rect> previous;

    QList<LogicalOutput *> outputs()
    {
        QList<LogicalOutput *> list;
        for (auto &screen : screens) {
            list << &screen;
        }
        return list;
    }
    LogicalOutput *outputAt(const QPointF &place)
    {
        return &*std::ranges::min_element(screens, {}, [&](const LogicalOutput &screen) {
            const double x = std::max({screen.area.left() - place.x(), place.x() - screen.area.right() + 1, 0.0});
            const double y = std::max({screen.area.top() - place.y(), place.y() - screen.area.bottom() + 1, 0.0});
            return x * x + y * y;
        });
    }
    // The closest one that starts beyond the edge. Some have none, and then it's the same again.
    LogicalOutput *findOutput(LogicalOutput *from, Direction direction)
    {
        LogicalOutput *best = from;
        double least = 1e9;
        for (auto &screen : screens) {
            const double beyond = direction == DirectionWest ? from->area.left() - screen.area.right() : direction == DirectionEast ? screen.area.left() - from->area.right()
                : direction == DirectionNorth ? from->area.top() - screen.area.bottom() : screen.area.top() - from->area.bottom();
            if (beyond >= 0 && beyond < least) {
                least = beyond;
                best = &screen;
            }
        }
        return best;
    }
    LogicalOutput *xineramaIndexToOutput(int index) { return index < 0 || index >= int(screens.size()) || index == 2 ? nullptr : &screens[index]; }
    RectF clientArea(clientAreaOption option, const LogicalOutput *output) const
    {
        switch (option) {
        case MaximizeArea:
        case PlacementArea:
            return output->work;
        case WorkArea:
            return work;
        case FullArea:
            return all;
        default:
            return output->geometryF();
        }
    }
    template<typename AnyWindow>
    RectF clientArea(clientAreaOption option, const AnyWindow *window) const { return clientArea(option, window->output()); }
    template<typename AnyWindow>
    RectF clientArea(clientAreaOption option, const AnyWindow *, const LogicalOutput *output) const { return clientArea(option, output); }
    template<typename AnyWindow>
    RectF clientArea(clientAreaOption option, const AnyWindow *, const QPointF &place) { return clientArea(option, outputAt(place)); }
    template<typename AnyWindow>
    QPointF adjustWindowPosition(const AnyWindow *, const QPointF &place, bool unrestricted) const { return unrestricted ? place : QPointF(std::round(place.x()), place.y()); }
    bool inRearrange() const { return rearranging; }
    const QHash<const LogicalOutput *, Rect> &previousScreenSizes() const { return previous; }
};

static struct Application
{
    double scale = 1;
    double xwaylandScale() const { return scale; }
} theApplication;
static Application *kwinApp() { return &theApplication; }
namespace Xcb
{
#include "sizes-units.inc"
}
struct Options
{
    bool borderless = false, overlay = false;
    bool borderlessMaximizedWindows() const { return borderless; }
    bool overlayVirtualKeyboardOnWindows() const { return overlay; }
};
static Options theOptions, *options = &theOptions;
struct Cursors
{
    static Cursors *self()
    {
        static Cursors all;
        return &all;
    }
    Cursors *mouse() { return this; }
    QPointF pos() { return QPointF(); }
};
struct Rules
{
    enum Type { Position = 1, Size = 2, MaximizeVert = 4, MaximizeHoriz = 8, Fullscreen = 16 };
    Q_DECLARE_FLAGS(Types, Type)
};
Q_DECLARE_OPERATORS_FOR_FLAGS(Rules::Types)

// What the user decided about a window. Most have no rules.
struct WindowRules
{
    std::optional<QSizeF> least, most, size;
    std::optional<QPointF> place;
    std::optional<bool> ignore, full;
    std::optional<int> tall, wide;
    bool elsewhere = false;
    QSizeF checkMinSize(const QSizeF &size) const { return least.value_or(size); }
    QSizeF checkMaxSize(const QSizeF &size) const { return most.value_or(size); }
    QSizeF checkSize(const QSizeF &other) const { return size.value_or(other); }
    QPointF checkPosition(const QPointF &other) const { return place.value_or(other); }
    RectF checkGeometry(const RectF &rect) const { return RectF(checkPosition(rect.topLeft()), checkSize(rect.size())); }
    bool checkIgnoreGeometry(bool other) const { return ignore.value_or(other); }
    bool checkFullScreen(bool other) const { return full.value_or(other); }
    MaximizeMode checkMaximize(MaximizeMode mode) const { return MaximizeMode(tall.value_or(mode & 1) | wide.value_or(mode & 2)); }
    template<typename Output>
    Output *checkOutput(Output *output) const { return elsewhere ? output - output->number : output; } // the first one
};

struct DecoratedWindow
{
    void maximizedVerticallyChanged(bool now) const { note("frame: vertical", {double(now)}); }
    void maximizedHorizontallyChanged(bool now) const { note("frame: horizontal", {double(now)}); }
    void maximizedChanged(bool now) const { note("frame: maximized", {double(now)}); }
};
struct Decoration
{
    DecoratedWindow inside;
    QMarginsF borders;
    const DecoratedWindow *window() const { return &inside; }
    double borderLeft() const { return borders.left(); }
    double borderTop() const { return borders.top(); }
    double borderRight() const { return borders.right(); }
    double borderBottom() const { return borders.bottom(); }
};
static Decoration theDecoration;

struct NET
{
    enum State { MaxVert = 1 << 2, MaxHoriz = 1 << 3, Max = MaxVert | MaxHoriz, FullScreen = 1 << 9 };
    Q_DECLARE_FLAGS(States, State)
};
struct NETFullscreenMonitors
{
    int top = -1, bottom = 0, left = 0, right = 0;
    bool isSet() const { return top != -1; }
};
struct NetInfo
{
    NET::States now;
    NETFullscreenMonitors monitors;
    NET::States state() const { return now; }
    void setState(NET::States state, NET::States mask)
    {
        note("told the server", {double(state.toInt()), double(mask.toInt())});
        now = (now & ~mask) | state;
    }
    NETFullscreenMonitors fullscreenMonitors() const { return monitors; }
    void setFullscreenMonitors(NETFullscreenMonitors to)
    {
        note("monitors", {double(to.top), double(to.bottom), double(to.left), double(to.right)});
        monitors = to;
    }
};
// WM_NORMAL_HINTS. The program can change them, and then they are read again.
struct Hints
{
    QSize least{0, 0}, most{INT_MAX, INT_MAX};
    uint32_t gravity = 1;
    bool aspect = false, nextAspect = false;
    void fetch() { }
    void read() { aspect = nextAspect; }
    bool hasAspect() const { return aspect; }
    xcb_gravity_t windowGravity() const { return xcb_gravity_t(gravity); }
    QSize minSize() const { return least; }
    QSize maxSize() const { return most; }
};

// All about a window that doesn't depend on whose code it is.
struct Facts
{
    enum FullScreenMode { FullScreenNone, FullScreenNormal } m_fullscreenMode = FullScreenNone;
    RectF m_frameGeometry, m_clientGeometry, m_moveResizeGeometry, m_maximizeGeometryRestore, m_fullscreenGeometryRestore, m_electricGeometryRestore;
    RectF m_virtualKeyboardGeometry, m_keyboardGeometryRestore;
    LogicalOutput *m_output = nullptr, *m_moveResizeOutput = nullptr;
    WindowRules m_rules;
    Hints m_geometryHints;
    QSizeF m_minimumSize, m_maximumSize;
    QMarginsF borders, m_clientFrameExtents;
    const Decoration *m_nextDecoration = nullptr;
    QPointF anchor, offset;
    struct
    {
        QuickTileMode initialQuickTileMode;
    } m_interactiveMoveResize;
    bool decorated = false, special = false, toolbar = false, dock = false, desktop = false, placeable = true, resizable = true, popup = false, maximizable = true, movable = true;
    bool moving = false, pulled = false, unrestricted = false, m_wantsNoDecoration = false, active = false, managed = true, unmanaged = false, fullScreenable = true;

    bool isDeleted() const { return false; }
    bool isSpecialWindow() const { return special; }
    bool isToolbar() const { return toolbar; }
    bool isDock() const { return dock; }
    bool isDesktop() const { return desktop; }
    bool isPlaceable() const { return placeable; }
    bool isResizable() const { return resizable; }
    bool isAppletPopup() const { return popup; }
    bool isMaximizable() const { return maximizable; }
    bool isMovable() const { return movable; }
    bool isInteractiveMove() const { return moving; }
    bool isElectricBorderMaximizing() const { return pulled; }
    bool isUnrestrictedInteractiveMoveResize() const { return unrestricted; }
    bool isActive() const { return active; }
    bool isManaged() const { return managed; }
    bool isUnmanaged() const { return unmanaged; }
    bool isFullScreenable() const { return fullScreenable; }
    QPointF interactiveMoveResizeAnchor() const { return anchor; }
    QPointF interactiveMoveOffset() const { return offset; }
    std::optional<QPointF> confineInteractiveMove(const RectF &) const { return std::nullopt; } // has a comparison of its own
};

namespace Before
{
#include "sizes.inc"
#include "sizes-old.inc"
}
namespace After
{
#include "sizes.inc"
using KWin::Facet::X11::Frame, KWin::Facet::X11::facet_x11_maximize;
#include "sizes-new.inc"
}

static double number(double from, double to) { return roll(2) ? std::round(roll(from, to)) : roll(3) ? std::round(roll(from, to) * 1.25) / 1.25 : roll(from, to); }
static bool rarely(int often = 12) { return roll(often) == 0; }

static World furnish()
{
    static const QSize sizes[]{{1920, 1080}, {2560, 1440}, {1280, 1024}, {1080, 1920}, {1536, 864}};
    World world;
    QPoint next;
    for (int i = 0, count = 1 + roll(3); i < count; ++i) {
        const Rect screen(next, sizes[roll(5)]);
        const auto thick = [] { return roll(3) ? 0 : roll(2) ? 44 : roll(20.0, 90.0); };
        world.screens.push_back({screen, i, RectF(screen).adjusted(thick(), thick(), -thick(), -thick())});
        next = roll(3) ? QPoint(screen.right() + (roll(5) ? 0 : 200), screen.top() + (roll(2) ? 0 : roll(900) - 450)) : QPoint(screen.left() + roll(400) - 200, screen.bottom());
        world.all = world.all.united(RectF(screen));
        world.work = i ? world.work.united(world.screens.back().work) : world.screens.back().work;
    }
    world.rearranging = roll(2);
    return world;
}
static RectF anywhere(const RectF &all)
{
    if (rarely()) {
        return RectF();
    }
    return RectF(number(all.left() - 700, all.right() + 100), number(all.top() - 200, all.bottom() + 100), roll(20) ? number(120, 2800) : number(0, 110), roll(20) ? number(60, 1500) : number(0, 60));
}

static Facts invent(const World &world, bool x11)
{
    const RectF &all = world.all;
    Facts facts;
    facts.m_moveResizeGeometry = roll(10) ? anywhere(all) : world.screens.front().work;
    facts.m_frameGeometry = roll(3) ? facts.m_moveResizeGeometry : anywhere(all);
    facts.m_maximizeGeometryRestore = anywhere(all);
    facts.m_fullscreenGeometryRestore = anywhere(all);
    facts.m_electricGeometryRestore = anywhere(all);
    facts.m_keyboardGeometryRestore = roll(3) ? RectF() : anywhere(all);
    if (rarely()) { // one direction was never saved
        facts.m_maximizeGeometryRestore = roll(2) ? RectF(number(0, 900), 0, number(0, 900), 0) : RectF(0, number(0, 900), 0, number(0, 900));
    }
    facts.decorated = roll(2);
    facts.m_nextDecoration = facts.decorated ? &theDecoration : nullptr;
    facts.borders = roll(3) ? QMarginsF(4, 30, 4, 4) : QMarginsF(number(0, 12), number(0, 60), number(0, 12), number(0, 12));
    facts.m_clientFrameExtents = roll(3) ? QMarginsF() : QMarginsF(number(0, 40), number(0, 40), number(0, 40), number(0, 40));
    if (roll(3)) {
        facts.m_minimumSize = QSizeF(roll(500), roll(400));
        facts.m_maximumSize = roll(2) ? facts.m_minimumSize + QSizeF(roll(900), roll(700)) : QSizeF();
        // What X11 programs ask for can be nonsense.
        facts.m_geometryHints.least = rarely() ? QSize(roll(2000) - 1000, roll(2000) - 1000) : facts.m_minimumSize.toSize();
        facts.m_geometryHints.most = roll(2) ? QSize(std::max(1, roll(2500)), std::max(1, roll(2000))) : QSize(INT_MAX, INT_MAX);
    }
    facts.m_geometryHints.gravity = roll(3) ? 1 : roll(12);
    facts.m_geometryHints.aspect = rarely();
    facts.m_geometryHints.nextAspect = rarely();
    if (!roll(3)) {
        WindowRules &rules = facts.m_rules;
        if (!roll(4)) rules.least = QSizeF(number(0, 700), number(0, 500));
        if (!roll(4)) rules.most = x11 ? QSizeF(number(-5, 1700), number(-5, 1500)) : rules.least.value_or(facts.m_minimumSize) + QSizeF(number(0, 700), number(0, 500));
        if (!roll(6)) rules.size = QSizeF(number(1, 1700), number(1, 1500));
        if (!roll(6)) rules.place = QPointF(number(-500, 1700), number(-500, 1500));
        if (!roll(3)) rules.ignore = roll(2);
        if (!roll(8)) rules.full = roll(2);
        if (!roll(5)) rules.tall = roll(2);
        if (!roll(5)) rules.wide = 2 * roll(2);
        rules.elsewhere = rarely();
    }
    facts.anchor = QPointF(number(all.left(), all.right()), number(all.top(), all.bottom()));
    facts.offset = QPointF(roll(0.0, 1.0), roll(0.0, 1.0));
    static const int modes[]{0, 1, 2, 4, 8, 5, 10, 16};
    facts.m_interactiveMoveResize.initialQuickTileMode = QuickTileMode::fromInt(roll(2) ? 0 : modes[roll(8)]);
    facts.special = rarely(), facts.toolbar = rarely(), facts.dock = rarely(40), facts.desktop = rarely(40), facts.placeable = !rarely(40);
    facts.resizable = !rarely(), facts.popup = rarely(40), facts.maximizable = !rarely(), facts.movable = !rarely();
    facts.moving = rarely(6), facts.pulled = facts.moving && roll(2), facts.unrestricted = rarely(), facts.m_wantsNoDecoration = rarely(6);
    facts.active = roll(2), facts.managed = !rarely(), facts.unmanaged = rarely(60), facts.fullScreenable = !rarely();
    return facts;
}

// Something that happens to a window. It has random numbers for everything that any of them needs.
struct Event
{
    int what;
    QSizeF size;
    RectF rect;
    QPointF place;
    int mode, about, gravity, screen;
    bool yes, again;
    NETFullscreenMonitors monitors;
};
static const char *const names[]{
    "allowed size", "allowed size with a frame", "kept in an area", "resized with checks", "screens or panels changed", "on-screen keyboard", "about to snap",
    "moved with the pointer", "tile shortcut", "next tile shortcut", "tiled", "own tile", "sent to a screen", "maximized", "full screen", // for both kinds
    "place for the session", "new hints", "asked by its program", "monitors", "new and too large", "resized with a gravity", // only for X11
};
static constexpr int forBoth = 15, forX11 = 21;

static Event event(const World &world, bool x11)
{
    const RectF &all = world.all;
    static const int shortcuts[]{1, 2, 4, 8, 1, 2, 4, 8, 5, 6, 9, 10};
    Event e{
        .what = roll(x11 ? forX11 : forBoth),
        .size = rarely() ? QSizeF(number(-90, 5), number(-90, 5)) : QSizeF(number(0, 3000), number(0, 2000)),
        .rect = anywhere(all),
        .place = QPointF(number(all.left() - 90, all.right() + 90), number(all.top() - 90, all.bottom() + 90)),
        .mode = shortcuts[roll(12)],
        .about = roll(2) ? 15 : roll(128),
        .gravity = roll(2) ? 0 : roll(13),
        .screen = roll(int(world.screens.size())),
        .yes = bool(roll(2)),
        .again = bool(roll(2)),
        .monitors = {roll(4) - 1, roll(4) - 1, roll(4) - 1, roll(4) - 1},
    };
    if (e.what == 13 && e.yes) {
        // What tells whether one direction gets the right edges
        e.mode = roll(4);
    } else if (e.what == 13) {
        e.mode = roll(2) ? 0 : 3;
    } else if ((e.what == 8 || e.what == 9) && rarely()) {
        e.mode = roll(e.what == 8 ? 32 : 16); // left and right at the same time and so on
    } else if (e.what == 10) {
        e.mode = rarely() ? roll(32) : roll(5) ? e.mode : 0;
    }
    return e;
}

#define THINGS_THAT_HAPPEN                                                                                                                                                               \
    static void happen(X11Window *x11, XdgToplevelWindow *wayland, const Event &e)                                                                                                       \
    {                                                                                                                                                                                    \
        Window *window = x11 ? static_cast<Window *>(x11) : wayland;                                                                                                                     \
        LogicalOutput *screen = &theWorkspace.screens[e.screen];                                                                                                                         \
        const auto mode = QuickTileMode::fromInt(e.mode);                                                                                                                                \
        switch (e.what) {                                                                                                                                                                \
        case 0: note("result", window->constrainClientSize(e.size)); break;                                                                                                              \
        case 1: note("result", window->constrainFrameSize(e.size)); break;                                                                                                               \
        case 2: {                                                                                                                                                                        \
            note("result", window->keepInArea(e.rect, screen->work, e.yes));                                                                                                             \
            note("in another area", window->moveToArea(e.rect, screen->work, theWorkspace.screens.back().area));                                                                         \
            RectF back = e.rect;                                                                                                                                                         \
            window->checkOffscreenPosition(&back, screen->work);                                                                                                                         \
            note("brought back", back);                                                                                                                                                  \
            break;                                                                                                                                                                       \
        }                                                                                                                                                                                \
        case 3: note("result", window->resizeWithChecks(e.rect, e.size)); break;                                                                                                         \
        case 4: window->checkWorkspacePosition(e.yes ? e.rect : RectF(), e.again ? screen : nullptr); break;                                                                             \
        case 5: window->setVirtualKeyboardGeometry(e.yes ? RectF() : RectF(screen->area.left(), screen->area.bottom() - 400 + e.gravity, screen->area.width(), 400 - e.gravity)); break; \
        case 6:                                                                                                                                                                          \
            window->updateElectricGeometryRestore();                                                                                                                                     \
            note("result", window->m_electricGeometryRestore);                                                                                                                           \
            break;                                                                                                                                                                       \
        case 7: note("result", window->nextInteractiveMoveGeometry(e.rect)); break;                                                                                                      \
        case 8: window->handleQuickTileShortcut(e.yes || e.again ? mode : QuickTileMode()); break;                                                                                       \
        case 9: window->handleCustomQuickTileShortcut(mode); break;                                                                                                                      \
        case 10: window->setQuickTileMode(mode, e.place); break;                                                                                                                         \
        case 11: window->requestTile(e.yes ? theWorkspace.tileManager(screen)->pick(e.place) : nullptr); break;                                                                          \
        case 12: window->sendToOutput(screen); break;                                                                                                                                    \
        case 13: window->maximize(MaximizeMode(e.mode), e.again || e.yes ? RectF() : e.rect); break;                                                                                     \
        case 14: x11 ? x11->setFullScreen(e.yes) : wayland->setFullScreen(e.yes); break;                                                                                                 \
        case 15: note("result", x11->calculateGravitation(e.yes)); break;                                                                                                                \
        case 16: x11->getWmNormalHints(); break;                                                                                                                                         \
        case 17: x11->configureRequest(e.about, e.place.x(), e.place.y(), e.size.width(), e.size.height(), e.gravity, e.yes); break;                                                     \
        case 18: x11->updateFullscreenMonitors(e.monitors); break;                                                                                                                       \
        case 19: x11->firstSize(e.rect, screen->work, false, e.yes, e.again); break;                                                                                                     \
        case 20: note("result", x11->resizeWithChecks(e.rect, e.size, xcb_gravity_t(e.gravity))); break;                                                                                 \
        }                                                                                                                                                                                \
        note("now", window->m_moveResizeGeometry);                                                                                                                                       \
        note("frame", window->m_frameGeometry);                                                                                                                                          \
        note("restore", window->m_maximizeGeometryRestore);                                                                                                                              \
        note("restore from full screen", window->m_fullscreenGeometryRestore);                                                                                                           \
        note("without a keyboard", window->m_keyboardGeometryRestore);                                                                                                                   \
        note("state", {double(window->requestedMaximizeMode()), double(window->isRequestedFullScreen()), double(window->m_requestedTile ? window->m_requestedTile->number : -1)});       \
    }                                                                                                                                                                                    \
    static void enter(const World &world)                                                                                                                                                \
    {                                                                                                                                                                                    \
        theWorkspace = Workspace{world, {}, {}};                                                                                                                                         \
        for (const LogicalOutput &screen : theWorkspace.screens) {                                                                                                                       \
            theWorkspace.managers.emplace_back(screen.work);                                                                                                                             \
        }                                                                                                                                                                                \
    }
namespace Before
{
THINGS_THAT_HAPPEN
}
namespace After
{
THINGS_THAT_HAPPEN
}

// The same window for one side. The start is the same as well: some are maximized, tiled or full screen already.
struct Start
{
    int maximized, tile, tileScreen, asked;
    bool full;
    NETFullscreenMonitors monitors;
};
#define THE_SAME                                                                                                                    \
    template<typename AnyWindow>                                                                                                    \
    static void prepare(AnyWindow &window, const Facts &facts, const Start &start)                                                  \
    {                                                                                                                               \
        static_cast<Facts &>(window) = facts;                                                                                       \
        window.m_output = theWorkspace.outputAt(facts.m_frameGeometry.center());                                                    \
        window.m_moveResizeOutput = theWorkspace.outputAt(facts.m_moveResizeGeometry.center());                                     \
        window.m_tile = start.asked ? nullptr : &theWorkspace.managers.front().tiles.front();                                       \
        window.m_requestedTile = start.tile < 0 ? nullptr : &theWorkspace.managers[start.tileScreen].tiles[start.tile];             \
        if constexpr (std::is_same_v<AnyWindow, X11Window>) {                                                                       \
            window.max_mode = MaximizeMode(start.maximized);                                                                        \
            window.m_fullscreenMode = start.full ? Facts::FullScreenNormal : Facts::FullScreenNone;                                 \
            window.net.monitors = start.monitors;                                                                                   \
            window.net.now = NET::States::fromInt(start.asked << 2);                                                                \
            window.m_clientGeometry = RectF(window.framePosToClientPos(window.pos()), window.frameSizeToClientSize(window.size())); \
        } else {                                                                                                                    \
            window.m_requestedMaximizeMode = MaximizeMode(start.maximized);                                                         \
            window.m_isRequestedFullScreen = start.full;                                                                            \
            window.m_fullScreenRequestedOutput.output = start.asked ? nullptr : &theWorkspace.screens.back();                       \
        }                                                                                                                           \
    }
namespace Before
{
THE_SAME
}
namespace After
{
THE_SAME
}

// What ours does where the original cannot be asked, see the top
static void check(const char *what, bool right)
{
    if (!right) {
        ++differences;
        printf("wrong: %s\n", what);
    }
}
static void checkOurs()
{
    World world;
    world.screens = {{Rect(0, 0, 1920, 1080), 0, RectF(0, 0, 1920, 1040)}};
    world.all = RectF(0, 0, 1920, 1080);
    world.work = RectF(0, 0, 1920, 1040);
    After::enter(world);
    Facts facts;
    facts.m_minimumSize = QSizeF(500, 300);
    facts.m_maximumSize = QSizeF(400, 200);
    facts.m_frameGeometry = facts.m_moveResizeGeometry = RectF(0, 200, 1920, 500);
    facts.m_maximizeGeometryRestore = RectF(300, 100, 800, 600);
    After::XdgToplevelWindow wayland;
    After::prepare(wayland, facts, {0, 9, 0, 0, false, {}}); // in the tile below its middle
    check("a smallest size that is larger than the biggest one", wayland.Window::constrainClientSize(QSizeF(450, 250)) == QSizeF(500, 300));
    std::vector<Entry> list;
    journal = &list;
    wayland.handleCustomQuickTileShortcut(QuickTileFlag::Custom);
    check("the next tile without a side", list.empty());
    facts.m_minimumSize = facts.m_maximumSize = QSizeF();
    for (const bool tall : {true, false}) {
        facts.m_rules.tall = tall;
        facts.m_rules.wide = tall ? 0 : 2;
        facts.m_frameGeometry = facts.m_moveResizeGeometry = tall ? RectF(0, 200, 1920, 500) : RectF(300, 0, 800, 1040);
        After::X11Window x11;
        After::prepare(x11, facts, {tall ? 2 : 1, -1, 0, 0, false, {}});
        x11.maximize(MaximizeMode(tall ? 2 : 1));
        check("a rule for the other direction", x11.max_mode == (tall ? MaximizeVertical : MaximizeHorizontal));
        check("where that puts the window", x11.m_moveResizeGeometry == (tall ? RectF(300, 0, 800, 1040) : RectF(0, 100, 1920, 600)));
        const RectF &now = x11.m_moveResizeGeometry;
        if (differences) {
            printf("    now at %g %g, %g x %g\n", now.x(), now.y(), now.width(), now.height());
        }
    }
    journal = nullptr;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 1000000;
    std::vector<Entry> there, here;
    std::array<long, forX11> happened{}, moved{};
    std::array<int, forX11> wrong{};
    World world;
    LogicalOutput gone{Rect(-3000, 0, 1920, 1080), 0, RectF()};
    for (int round = 0; round < rounds; ++round) {
        if (round % 16 == 0) {
            world = furnish();
            theApplication.scale = roll(2) ? 1 : roll(2) ? 1.25 : roll(2) ? 2 : roll(1.0, 3.0);
            theOptions = {bool(roll(2)), rarely()};
            Before::enter(world);
            After::enter(world);
            // Where the screens were before
            const Rect before = roll(2) ? Rect(0, 0, 1600, 900) : Rect(100, -700, 2560, 1440);
            const auto remember = [&](World &side) {
                side.previous[&gone] = gone.area;
                side.previous[&side.screens.front()] = before;
            };
            remember(Before::theWorkspace);
            remember(After::theWorkspace);
        }
        const bool x11 = roll(5) < 3;
        const Facts facts = invent(world, x11);
        Start start{roll(2) ? 0 : roll(4), roll(3) ? -1 : roll(11), roll(int(world.screens.size())), roll(4), rarely(8), {rarely(3) ? roll(3) : -1, roll(3), roll(3), roll(3)}};
        const MaximizeMode forced = facts.m_rules.checkMaximize(MaximizeRestore);
        if (x11 && (forced == MaximizeVertical || forced == MaximizeHorizontal)) {
            start.maximized = facts.m_rules.checkMaximize(MaximizeMode(start.maximized)); // the original would never end
        }
        Before::X11Window beforeX11;
        After::X11Window afterX11;
        Before::XdgToplevelWindow beforeWayland;
        After::XdgToplevelWindow afterWayland;
        if (x11) {
            Before::prepare(beforeX11, facts, start);
            After::prepare(afterX11, facts, start);
        } else {
            Before::prepare(beforeWayland, facts, start);
            After::prepare(afterWayland, facts, start);
        }
        for (int step = 1 + roll(4); step > 0; --step) {
            const Event e = event(world, x11);
            const auto run = [&](std::vector<Entry> &into, auto &&happen) {
                into.clear();
                journal = &into;
                happen();
                journal = nullptr;
            };
            // Now and then, the window was on a screen that is gone.
            if (e.what == 4 && !e.again && Before::theWorkspace.inRearrange() && roll(2)) {
                run(there, [&] { x11 ? beforeX11.checkWorkspacePosition(e.rect, &gone) : beforeWayland.checkWorkspacePosition(e.rect, &gone); });
                run(here, [&] { x11 ? afterX11.checkWorkspacePosition(e.rect, &gone) : afterWayland.checkWorkspacePosition(e.rect, &gone); });
            } else {
                run(there, [&] { Before::happen(x11 ? &beforeX11 : nullptr, x11 ? nullptr : &beforeWayland, e); });
                run(here, [&] { After::happen(x11 ? &afterX11 : nullptr, x11 ? nullptr : &afterWayland, e); });
            }
            ++happened[e.what];
            moved[e.what] += std::ranges::any_of(there, [](const Entry &entry) { return !strcmp(entry.what, "move and resize"); });
            if (there == here) {
                continue;
            }
            ++wrong[e.what];
            if (++differences <= 5) {
                printf("differ: %s, a window of %s\n", names[e.what], x11 ? "X11" : "Wayland");
                for (size_t i = 0; i < std::max(there.size(), here.size()); ++i) {
                    const auto show = [i](const char *side, const std::vector<Entry> &list) {
                        if (i < list.size()) {
                            const auto &n = list[i].numbers;
                            printf("    %s: %s %.17g %.17g %.17g %.17g %.17g %.17g\n", side, list[i].what, n[0], n[1], n[2], n[3], n[4], n[5]);
                        }
                    };
                    if (i >= there.size() || i >= here.size() || !(there[i] == here[i])) {
                        show("original", there);
                        show("ours", here);
                    }
                }
            }
            break; // from here on, everything would be different
        }
    }
    for (int i = 0; i < forX11; ++i) {
        printf("%-28s %8ld times, %8ld of them moved the window: %d differ\n", names[i], happened[i], moved[i], wrong[i]);
    }
    printf("%d windows, %d differ\n\n", rounds, differences);

    checkOurs();
    printTimesHeader();
    theApplication.scale = 1.25;
    theOptions = {};
    world = World{};
    world.screens = {{Rect(0, 0, 2560, 1440), 0, RectF(0, 0, 2560, 1396)}, {Rect(2560, 200, 1920, 1080), 1, RectF(2560, 200, 1920, 1080)}};
    world.all = RectF(0, 0, 4480, 1440);
    world.work = RectF(0, 0, 4480, 1396);
    Before::enter(world);
    After::enter(world);
    Facts facts;
    facts.m_frameGeometry = facts.m_moveResizeGeometry = facts.m_maximizeGeometryRestore = RectF(300, 300, 900, 700);
    facts.decorated = true;
    facts.m_nextDecoration = &theDecoration;
    facts.borders = QMarginsF(4, 30, 4, 4);
    const Start start{0, -1, 0, 0, false, {}};
    Before::X11Window beforeX11;
    After::X11Window afterX11;
    Before::XdgToplevelWindow beforeWayland;
    After::XdgToplevelWindow afterWayland;
    Before::prepare(beforeX11, facts, start);
    After::prepare(afterX11, facts, start);
    Before::prepare(beforeWayland, facts, start);
    After::prepare(afterWayland, facts, start);
    const QSizeF size(1000, 800);
    const auto time = [&](const char *name, auto &before, auto &after, auto &&work) {
        printTimes(name, nanoseconds([&] { work(before); }), nanoseconds([&] { work(after); }));
    };
    const auto allowed = [&](auto &window) { keep(window.constrainFrameSize(size)); };
    const auto checked = [&](auto &window) { keep(window.resizeWithChecks(window.m_moveResizeGeometry, size)); };
    const auto maximized = [](auto &window) {
        window.maximize(MaximizeFull);
        window.maximize(MaximizeRestore);
    };
    time("allowed size, X11", beforeX11, afterX11, allowed);
    time("allowed size, Wayland", beforeWayland, afterWayland, allowed);
    time("resized with checks, X11", beforeX11, afterX11, checked);
    double x = 0;
    time("asked by its program", beforeX11, afterX11, [&](auto &window) { window.configureRequest(15, 300 + std::fmod(x += 3, 400), 200, 800, 600, 0, false); });
    time("maximized and back, X11", beforeX11, afterX11, maximized);
    time("maximized and back, Wayland", beforeWayland, afterWayland, maximized);
    time("panel changed", beforeWayland, afterWayland, [](auto &window) { window.checkWorkspacePosition(); });
    time("tiled left and right", beforeWayland, afterWayland, [](auto &window) {
        window.handleQuickTileShortcut(QuickTileFlag::Left);
        window.handleQuickTileShortcut(QuickTileFlag::Right);
    });
    return differences != 0;
}
