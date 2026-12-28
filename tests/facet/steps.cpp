// Pulls windows that are in a tile, maximized or free, and clicks on them with every mouse command, with KWin's original
// code and with ours. Both functions are cut out of window.cpp; their stand-ins write down what they are told to do. See
// tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "core/rect.h"
#include "effect/globals.h"
#include "facet/click.h"
#include "facet/drag.h"
#include "utils/gravity.h"

using namespace KWin;

#include "steps-commands.inc"

// Everything that a window does, in the order in which it happens.
using Log = std::vector<double>;
static Log theLog;
enum Action { Tiled = 1, Restored, Untiled, Maximized, Moved, Resized, Stepped, Zones, Outline, NoOutline, ZonesReset, Unrestricted, Started, Other };
static void note(Action what, std::initializer_list<double> values = {})
{
    theLog.push_back(what);
    theLog.insert(theLog.end(), values);
}
static void note(Action what, const RectF &rect) { note(what, {rect.left(), rect.top(), rect.right(), rect.bottom()}); }

struct Tile
{
    int directions;
    bool supportsResizeGravity(Gravity gravity) const { return directions >> int(gravity) & 1; }
    void resizeFromGravity(Gravity gravity, double x, double y) { note(Tiled, {double(int(gravity)), x, y}); }
};
struct OutlineWindow
{
    bool active = false;
    RectF rect;
    bool isActive() const { return active; }
    Rect geometry() const { return rect.toRect(); }
    void show(const Rect &to, const Rect &from) { note(Outline, {double(to.left()), double(to.right()), double(from.left()), double(from.right())}); }
    void hide() { note(NoOutline); }
};
// Another window. What it is doesn't matter.
static char beside;
// What is under the pointer: nothing, that window, or the one that is clicked, if it is the last one there.
struct Found
{
    void *who;
    template<typename Window>
    operator Window *() const { return static_cast<Window *>(who); }
};
struct Workspace
{
    OutlineWindow line;
    RectF screen;
    Found below;
    OutlineWindow *outline() { return &line; }
    RectF clientArea(clientAreaOption, const void *, const QPointF &) const { return screen; }
    template<typename... T> void raiseWindow(T...) { note(Other, {1}); }
    template<typename... T> void lowerWindow(T...) { note(Other, {2}); }
    void requestFocus(const void *who) { note(Other, {3, double(who == &beside)}); }
    template<typename... T> void setActiveOutput(T...) { note(Other, {4}); }
    template<typename... T> void showWindowMenu(T...) { note(Other, {5}); }
    template<typename... T> void raiseOrLowerWindow(T...) { note(Other, {6}); }
    template<typename... T> void windowToPreviousDesktop(T...) { note(Other, {7}); }
    template<typename... T> void windowToNextDesktop(T...) { note(Other, {8}); }
    template<typename T> Found windowUnderMouse(T) { return below; }
};
static Workspace theWorkspace;
static Workspace *workspace() { return &theWorkspace; }
struct StackingUpdatesBlocker
{
    explicit StackingUpdatesBlocker(Workspace *) {}
};

struct Facts
{
    RectF frame, next, restore;
    Tile *m_tile = nullptr;
    int grabbed = 0;
    bool resizing = false, moving = false, waiting = false, full = false, resizable = true, m_electricMaximizing = false, m_delayedRaise = false;
    MaximizeMode asked = MaximizeRestore, maximized = MaximizeRestore;
    QuickTileMode quick = QuickTileFlag::None;
    RectF custom;
    bool active = false, movable = true, desktop = false, above = false, below = false;
    double alpha = 1;

    double x() const { return frame.x(); }
    double y() const { return frame.y(); }
    double width() const { return frame.width(); }
    double height() const { return frame.height(); }
    QSizeF size() const { return frame.size(); }
    RectF frameGeometry() const { return frame; }
    RectF moveResizeGeometry() const { return frame; }
    RectF geometryRestore() const { return restore; }
    Gravity interactiveMoveResizeGravity() const { return Gravity::Kind(grabbed); }
    MaximizeMode requestedMaximizeMode() const { return asked; }
    MaximizeMode maximizeMode() const { return maximized; }
    QuickTileMode quickTileMode() const { return quick; }
    RectF nextInteractiveResizeGeometry(const QPointF &) const { return next; }
    RectF nextInteractiveMoveGeometry(const RectF &) const { return next; }
    RectF quickTileGeometry(QuickTileMode, const QPointF &) const { return custom; }
    bool isInteractiveResize() const { return resizing; }
    bool isInteractiveMove() const { return moving; }
    bool isInteractiveMoveResize() const { return resizing || moving; }
    bool isWaitingForInteractiveResizeSync() const { return waiting; }
    bool isRequestedFullScreen() const { return full; }
    bool isResizable() const { return resizable; }
    bool isMovableAcrossScreens() const { return movable; }
    bool isActive() const { return active; }
    bool isDesktop() const { return desktop; }
    bool keepAbove() const { return above; }
    bool keepBelow() const { return below; }
    double opacity() const { return alpha; }
    int output() const { return 0; }
    bool mousePressCommandConsumesEvent(Options::MouseCommand command) const
    {
        note(Other, {22});
        return command & 1;
    }

    void setInteractiveMoveResizeAnchor(const QPointF &at) { note(Other, {10, at.x(), at.y()}); }
    void setInteractiveMoveResizeModifiers(Qt::KeyboardModifiers keys) { note(Other, {11, double(int(keys))}); }
    void setInteractiveMoveResizePointerButtonDown(bool down) { note(Other, {12, double(down)}); }
    void setInteractiveMoveOffset(const QPointF &at) { note(Other, {13, at.x(), at.y()}); }
    void updateInteractiveMoveResizeCursor() { note(Other, {14}); }
    void finishInteractiveMoveResize(bool cancel)
    {
        note(Other, {15, double(cancel)});
        resizing = moving = false;
        frame = next; // Then somebody has hold of another part of it.
    }
    void autoRaise() { note(Other, {16}); }
    void setMinimized(bool set) { note(Other, {17, double(set)}); }
    void setKeepAbove(bool set) { note(Other, {18, double(set)}); }
    void setKeepBelow(bool set) { note(Other, {19, double(set)}); }
    void setOpacity(double value) { note(Other, {20, value}); }
    void closeWindow() { note(Other, {21}); }
    // Nobody looks at it before the window is pulled, so it doesn't matter when it is set.
    void setInteractiveMoveResizeGravity(Gravity gravity) { grabbed = int(gravity); }
    void setUnrestrictedInteractiveMoveResize(bool unrestricted) { note(Unrestricted, {double(unrestricted)}); }
    bool startInteractiveMoveResize()
    {
        note(Started, {double(grabbed), double(m_delayedRaise)});
        return resizable;
    }
    void setGeometryRestore(const RectF &rect) { note(Restored, rect); }
    void setQuickTileModeAtCurrentPosition(QuickTileMode mode) { note(Untiled, {double(int(mode))}); }
    void maximize(int mode, const RectF &rect = RectF())
    {
        note(Maximized, rect);
        theLog.push_back(mode);
    }
    void doInteractiveResizeSync(const RectF &rect) { note(Resized, rect); }
    void move(const QPointF &to) { note(Moved, {to.x(), to.y()}); }
    void interactiveMoveResizeStepped(const RectF &rect) { note(Stepped, rect); }
    void resetQuickTilingMaximizationZones() { note(ZonesReset); }
    void checkQuickTilingMaximizationZones(double x, double y) { note(Zones, {x, y}); }
};
#define WINDOW                                                                                  \
    struct Window : Facts                                                                       \
    {                                                                                           \
        void updateInteractiveMoveResize(const QPointF &global, Qt::KeyboardModifiers modifiers); \
        bool performMousePressCommand(Options::MouseCommand cmd, const QPointF &globalPos);     \
    };
namespace Before
{
WINDOW
#include "steps-old.inc"
}
namespace After
{
WINDOW
#include "steps-new.inc"
}

static double number(double from, double to) { return roll(2) ? std::round(roll(from, to)) : roll(3) ? std::round(roll(from, to) * 1.25) / 1.25 : roll(from, to); }

int main()
{
    std::map<int, long> seen;
    long unrestricted = 0;
    const auto count = [](bool same, const char *what) {
        if (!same && ++differences <= 10) {
            printf("differs: %s\n", what);
        }
    };
    const auto both = [](auto &before, auto &after, auto &&act) {
        theLog.clear();
        act(before);
        Log original = std::exchange(theLog, {});
        act(after);
        return std::pair(std::move(original), theLog);
    };
    for (int round = 0; round < 2000000; ++round) {
        Tile tile{roll(512)};
        Facts facts;
        facts.frame = RectF(number(-500, 3000), number(-100, 1500), number(1, 2000), number(1, 1300));
        facts.restore = RectF(number(-500, 3000), number(-100, 1500), number(1, 2000), number(1, 1300));
        facts.next = facts.frame;
        if (roll(8)) { // Sometimes only in one direction
            const int way = roll(4);
            const double dx = way == 1 ? 0 : number(-300, 300), dy = way == 2 ? 0 : number(-200, 200);
            facts.next = roll(2) ? facts.frame.translated(QPointF(dx, dy)) : facts.frame.adjusted(roll(2) ? dx : 0, roll(2) ? dy : 0, roll(2) ? dx : 0, roll(2) ? dy : 0);
        }
        facts.m_tile = roll(3) ? nullptr : &tile;
        // From 1, because nobody resizes a window by its middle.
        facts.grabbed = 1 + roll(8);
        facts.resizing = roll(2);
        facts.moving = !facts.resizing;
        facts.waiting = roll(20) == 0;
        facts.full = roll(12) == 0;
        facts.resizable = roll(8) != 0;
        facts.asked = MaximizeMode(roll(4));
        facts.maximized = MaximizeMode(roll(4));
        facts.quick = roll(2) ? QuickTileMode(QuickTileFlag::None) : QuickTileMode(QuickTileFlag(1 << roll(7)));
        facts.m_electricMaximizing = roll(2);
        facts.custom = roll(2) ? RectF() : RectF(number(0, 500), number(0, 500), 700, 500);
        theWorkspace.screen = roll(4) ? RectF(0, 0, 1920, 1080) : facts.frame;
        theWorkspace.line = {bool(roll(2)), roll(2) ? facts.custom : RectF(0, 0, 10, 10)};
        Before::Window before{facts};
        After::Window after{facts};
        const QPointF pointer(number(-100, 3000), number(-100, 1500));
        const auto keys = roll(3) ? Qt::NoModifier : Qt::ShiftModifier;
        const auto [original, ours] = both(before, after, [&](auto &window) { window.updateInteractiveMoveResize(pointer, keys); });
        count(original == ours, facts.resizing ? "resized" : "moved");
        // What it did after noting the pointer and the keys, which are the first seven numbers
        seen[original.size() > 7 ? int(original[7]) : 0]++;

        const bool active = roll(2), movable = roll(8), desktop = roll(8) == 0, above = roll(2), below = roll(2);
        const double alpha = roll(3) ? roll(0.0, 1.0) : roll(11) / 10.0;
        for (Facts *facts : {static_cast<Facts *>(&before), static_cast<Facts *>(&after)}) {
            facts->active = active, facts->movable = movable, facts->desktop = desktop, facts->above = above, facts->below = below, facts->alpha = alpha;
        }
        const int under = roll(3);
        theOptions.reasonable = roll(2), theOptions.raises = roll(2);
        const auto command = Options::MouseCommand(roll(Options::MouseActivateRaiseOnReleaseAndPassClick + 1));
        const QPointF inside(facts.frame.left() + roll(0.0, 1.0) * facts.frame.width(), facts.frame.top() + roll(0.0, 1.0) * facts.frame.height());
        auto [asked, done] = both(before, after, [&](auto &window) {
            theWorkspace.below.who = under == 0 ? nullptr : under == 1 ? static_cast<void *>(&beside) : &window;
            theLog.push_back(window.performMousePressCommand(command, inside));
        });
        if (command == Options::MouseActivateRaiseAndUnrestrictedResize && facts.resizable) {
            // Here KWin's original forgets that the window may leave the screen.
            const auto at = std::ranges::search(asked, Log{Unrestricted, 0, Started});
            count(!at.empty(), "original without its mistake");
            if (!at.empty()) {
                at[1] = 1;
                unrestricted++;
            }
        }
        count(asked == done && before.m_delayedRaise == after.m_delayedRaise, "clicked");
    }
    printf("2000000 windows: %ld tiles resized, %ld left a tile while resized, %ld while moved, %ld came loose, %ld moved, %ld resized; %ld may leave the screen, unlike in KWin: %d differ\n\n",
           seen[Tiled], seen[Restored], seen[Untiled], seen[Maximized], seen[Moved], seen[Resized], unrestricted, differences);

    printTimesHeader();
    Facts facts;
    facts.frame = RectF(100, 100, 900, 700);
    facts.next = RectF(110, 100, 890, 700);
    facts.grabbed = Gravity::Left;
    facts.resizing = true;
    facts.asked = MaximizeVertical;
    theLog.reserve(1000);
    Before::Window before{facts};
    After::Window after{facts};
    const auto pull = [](auto &window) {
        theLog.clear();
        window.updateInteractiveMoveResize(QPointF(110, 300), Qt::NoModifier);
        keep(theLog.size());
    };
    printTimes("edge pulled", nanoseconds([&] { pull(before); }), nanoseconds([&] { pull(after); }));
    const auto click = [](auto &window) {
        theLog.clear();
        keep(window.performMousePressCommand(Options::MouseActivateRaiseAndPassClick, QPointF(110, 300)));
    };
    printTimes("clicked", nanoseconds([&] { click(before); }), nanoseconds([&] { click(after); }));
    return differences != 0;
}
