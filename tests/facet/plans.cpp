// Gives new windows a place with KWin's original Placement::place() and with ours, with everything that it calls: every policy, dialogs
// with one or more parents, messages, videos in a corner. Cut out of placement.cpp. See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "effect/globals.h"
#include "facet/placement.h"
#include "facet/plan.h"

#include <variant>

using namespace KWin;
#include "plans-policy.inc"
using PlacementCommand = std::variant<QPointF, RectF, MaximizeMode>;

struct VirtualDesktop
{
};
static VirtualDesktop someDesktop;

struct Rules
{
    int policy;
    PlacementPolicy checkPlacement(PlacementPolicy policy) const { return this->policy < 0 ? policy : PlacementPolicy(this->policy); }
};
struct Window
{
    RectF frame;
    Rules theRules{-1};
    WindowType type = WindowType::Normal;
    bool above = false, below = false, onDesktop = true, transient = false, hasSurface = true, picture = false, maximizable = true;
    QList<Window *> parents;
    bool isClient() const { return true; }
    bool isShown() const { return true; }
    bool isOnDesktop(const VirtualDesktop *) const { return onDesktop; }
    bool isOnCurrentActivity() const { return true; }
    bool isOnCurrentDesktop() const { return onDesktop; }
    QList<VirtualDesktop *> desktops() const { return {&someDesktop}; }
    int output() const { return 0; }
    RectF frameGeometry() const { return frame; }
    QPointF pos() const { return frame.topLeft(); }
    QSizeF size() const { return frame.size(); }
    qreal x() const { return frame.x(); }
    qreal y() const { return frame.y(); }
    qreal width() const { return frame.width(); }
    qreal height() const { return frame.height(); }
    bool keepAbove() const { return above; }
    bool keepBelow() const { return below; }
    WindowType windowType() const { return type; }
    bool isDesktop() const { return type == WindowType::Desktop; }
    bool isDock() const { return type == WindowType::Dock; }
    bool isUtility() const { return type == WindowType::Utility; }
    bool isDialog() const { return type == WindowType::Dialog; }
    bool isSplash() const { return type == WindowType::Splash; }
    bool isOnScreenDisplay() const { return type == WindowType::OnScreenDisplay; }
    bool isNotification() const { return type == WindowType::Notification; }
    bool isCriticalNotification() const { return type == WindowType::CriticalNotification; }
    bool isSpecialWindow() const { return isDesktop() || isDock() || isSplash() || type == WindowType::Toolbar; }
    bool isTransient() const { return transient; }
    const void *surface() const { return hasSurface ? this : nullptr; }
    bool isPictureInPicture() const { return picture; }
    bool isMaximizable() const { return maximizable; }
    QList<Window *> mainWindows() const { return parents; }
    const Rules *rules() const { return &theRules; }
    // Not KWin's, but it changes place and size.
    RectF keepInArea(RectF geometry, RectF area) const
    {
        geometry.setSize(geometry.size().boundedTo(area.size()));
        geometry.moveLeft(std::clamp(geometry.left(), area.left(), area.right() - geometry.width()));
        geometry.moveTop(std::clamp(geometry.top(), area.top(), area.bottom() - geometry.height()));
        return geometry;
    }
};

struct VirtualDesktopManager
{
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager it;
        return &it;
    }
    VirtualDesktop *currentDesktop(int) const { return &someDesktop; }
};
struct Options
{
    PlacementPolicy policy;
    Qt::Corner corner;
    int margin;
    PlacementPolicy placement() const { return policy; }
    Qt::Corner pictureInPictureHomeCorner() const { return corner; }
    int pictureInPictureMargin() const { return margin; }
};
static Options theOptions, *options = &theOptions;
struct Cursors
{
    QPointF at;
    static Cursors *self()
    {
        static Cursors it;
        return &it;
    }
    Cursors *mouse() { return this; }
    QPointF pos() const { return at; }
};
struct Workspace
{
    QList<Window *> windows;
    RectF area, beside;
    const QList<Window *> &stackingOrder() const { return windows; }
    QPointF cascadeOffset(const RectF &area) const { return QPointF(area.width() / 48.0, area.height() / 48.0); }
    RectF clientArea(int, const Window *, const QPointF &pos) const { return area.contains(pos) ? area : beside; }
};
static Workspace theWorkspace;
static Workspace *workspace() { return &theWorkspace; }

#define PLACEMENT \
    struct Placement \
    { \
        using Place = std::optional<PlacementCommand>; \
        Place place(const Window *c, const RectF &area); \
        Place placeSmart(const Window *c, const RectF &area, PlacementPolicy next = PlacementUnknown); \
        Place placeCentered(const Window *c, const RectF &area, PlacementPolicy next = PlacementUnknown); \
        Place place(const Window *c, const RectF &area, PlacementPolicy policy, PlacementPolicy nextPlacement = PlacementUnknown); \
        Place placeUnderMouse(const Window *c, const Rect &area, PlacementPolicy next = PlacementUnknown); \
        Place placeOnMainWindow(const Window *c, const Rect &area, PlacementPolicy next = PlacementUnknown); \
        Place placeAtRandom(const Window *c, const Rect &area, PlacementPolicy next = PlacementUnknown); \
        Place placeMaximizing(const Window *c, const Rect &area, PlacementPolicy next = PlacementUnknown); \
        Place placeZeroCornered(const Window *c, const Rect &area, PlacementPolicy next = PlacementUnknown); \
        Place placeDialog(const Window *c, const Rect &area, PlacementPolicy next = PlacementUnknown); \
        Place placeUtility(const Window *c, const Rect &area, PlacementPolicy next = PlacementUnknown); \
        Place placeOnScreenDisplay(const Window *c, const Rect &area); \
        Place placePictureInPicture(const Window *c, const Rect &area); \
        RectF cascadeIfCovering(const Window *c, const RectF &geometry, const RectF &area) const; \
    };

namespace Original
{
PLACEMENT
#include "plans-old.inc"
}
namespace KWin
{
PLACEMENT
#include "plans-new.inc"
}

// Bit for bit.
static bool same(const std::optional<PlacementCommand> &a, const std::optional<PlacementCommand> &b)
{
    if (!a || !b || a->index() != b->index()) {
        return !a && !b;
    }
    if (const auto point = std::get_if<QPointF>(&*a)) {
        return memcmp(point, std::get_if<QPointF>(&*b), sizeof(*point)) == 0;
    }
    return *a == *b;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 400000;
    Original::Placement before;
    KWin::Placement after;
    std::vector<Window> windows;
    int placed = 0, maximized = 0;
    const WindowType types[] = {WindowType::Normal, WindowType::Normal, WindowType::Normal, WindowType::Dialog, WindowType::Dialog, WindowType::Utility, WindowType::Splash, WindowType::OnScreenDisplay,
                                WindowType::Notification, WindowType::CriticalNotification, WindowType::Desktop, WindowType::Dock, WindowType::Toolbar};
    const auto furnish = [&](int count) {
        const double grid = std::array{40.0, 0.8, 1 / 1.5, 0.01}[roll(4)];
        const auto place = [&](double from, double to) { return std::round(roll(from, to) / grid) * grid; };
        const RectF area(place(-2000, 2000), place(-500, 500), place(800, 4000), place(600, 2200));
        windows.assign(count, {});
        for (Window &window : windows) {
            window.frame = RectF(place(area.left() - 100, area.right()), place(area.top() - 100, area.bottom()), grid + place(0, 1400), grid + place(0, 900));
            window.type = types[roll(std::size(types))];
            window.above = roll(8) == 0;
            window.below = roll(8) == 0;
            window.onDesktop = roll(3);
        }
        Window &window = windows[0];
        if (roll(20) == 0) {
            window.frame.setSize(roll(2) ? QSizeF(0, 0) : area.size() * roll(0.9, 1.2));
        }
        window.theRules.policy = roll(4) ? -1 : roll(10);
        window.transient = roll(2);
        window.hasSurface = roll(4);
        window.picture = roll(4) == 0;
        window.maximizable = roll(2);
        for (int parents = window.transient ? roll(4) : 0; parents > 0 && count > 1; --parents) {
            window.parents.append(&windows[1 + roll(count - 1)]);
        }
        theOptions = {PlacementPolicy(roll(10)), Qt::Corner(roll(4)), roll(60)};
        Cursors::self()->at = QPointF(place(area.left() - 50, area.right() + 50), place(area.top() - 50, area.bottom() + 50));
        theWorkspace.windows.clear();
        for (Window &window : windows) {
            theWorkspace.windows.append(&window);
        }
        std::shuffle(theWorkspace.windows.begin(), theWorkspace.windows.end(), dice);
        theWorkspace.area = area;
        theWorkspace.beside = roll(3) ? area.translated(area.width(), 0) : area;
        return area;
    };
    for (int round = 0; round < rounds; ++round) {
        const RectF area = furnish(1 + roll(10));
        const auto first = before.place(&windows[0], area), second = after.place(&windows[0], area);
        placed += first && !std::holds_alternative<MaximizeMode>(*first);
        maximized += first && std::holds_alternative<MaximizeMode>(*first);
        const auto third = before.placeCentered(&windows[0], area), fourth = after.placeCentered(&windows[0], area);
        if ((!same(first, second) || !same(third, fourth)) && ++differences < 8) {
            printf("differ: round %d, type %d, policy %d, rule %d, %d parents\n", round, int(windows[0].type), theOptions.policy, windows[0].theRules.policy, int(windows[0].parents.size()));
        }
    }
    printf("%d windows (%d got a place, %d are maximized), %d differ\n", rounds, placed, maximized, differences);

    printTimesHeader();
    for (const auto &[name, policy, type] : {std::tuple{"smart", PlacementSmart, WindowType::Normal}, {"centered", PlacementCentered, WindowType::Normal}, {"dialog", PlacementCentered, WindowType::Dialog}, {"message", PlacementCentered, WindowType::Notification}}) {
        const RectF area = furnish(10);
        theOptions.policy = policy;
        Window &window = windows[0];
        window.type = type;
        window.frame.setSize(QSizeF(600, 400));
        window.theRules.policy = -1;
        window.transient = type == WindowType::Dialog;
        window.picture = false;
        window.parents = window.transient ? QList<Window *>{&windows[1]} : QList<Window *>();
        printTimes(name, nanoseconds([&] {
            keep(before.place(&window, area));
        }), nanoseconds([&] {
            keep(after.place(&window, area));
        }));
    }
    return differences != 0;
}
