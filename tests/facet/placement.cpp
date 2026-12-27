// Places windows with KWin's original code and with ours. Both are cut out of placement.cpp and get simple windows.
// See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "facet/placement.h"

using KWin::Rect;
using KWin::RectF;
using PlacementCommand = QPointF;
enum PlacementPolicy { PlacementUnknown };
enum { MaximizeArea };

struct VirtualDesktop
{
};
static VirtualDesktop someDesktop;

struct Window
{
    RectF frame;
    bool client = true, shown = true, onDesktop = true, onActivity = true, above = false, below = false, dock = false, background = false;

    bool isClient() const { return client; }
    bool isShown() const { return shown; }
    bool isOnDesktop(const VirtualDesktop *) const { return onDesktop; }
    bool isOnCurrentActivity() const { return onActivity; }
    bool isDesktop() const { return background; }
    bool isDock() const { return dock; }
    bool keepAbove() const { return above; }
    bool keepBelow() const { return below; }
    bool isOnCurrentDesktop() const { return true; }
    QList<VirtualDesktop *> desktops() const { return {&someDesktop}; }
    int output() const { return 0; }
    RectF frameGeometry() const { return frame; }
    QPointF pos() const { return frame.topLeft(); }
    QSizeF size() const { return frame.size(); }
    qreal x() const { return frame.x(); }
    qreal y() const { return frame.y(); }
    qreal width() const { return frame.width(); }
    qreal height() const { return frame.height(); }
};

struct VirtualDesktopManager
{
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager manager;
        return &manager;
    }
    VirtualDesktop *currentDesktop(int) const { return &someDesktop; }
};

// Both versions get classes of their own, because both define the same functions.
#define CLASSES \
    struct Workspace \
    { \
        QList<Window *> m_windows; \
        RectF area, beside; \
        const QList<Window *> &stackingOrder() const { return m_windows; } \
        QPointF cascadeOffset(const RectF &area) const { return QPointF(area.width() / 48.0, area.height() / 48.0); } \
        RectF clientArea(int, const Window *) const { return area; } \
        RectF clientArea(int, const Window *, const QPointF &pos) const { return area.contains(pos) ? area : beside; } \
        qreal packPositionLeft(const Window *window, qreal oldX, bool leftEdge) const; \
        qreal packPositionRight(const Window *window, qreal oldX, bool rightEdge) const; \
        qreal packPositionUp(const Window *window, qreal oldY, bool topEdge) const; \
        qreal packPositionDown(const Window *window, qreal oldY, bool bottomEdge) const; \
    }; \
    static Workspace *workspace() \
    { \
        static Workspace workspace; \
        return &workspace; \
    } \
    struct Placement \
    { \
        std::optional<PlacementCommand> placeAtRandom(const Window *c, const Rect &area, PlacementPolicy); \
        std::optional<PlacementCommand> placeSmart(const Window *window, const RectF &area, PlacementPolicy); \
        RectF cascadeIfCovering(const Window *window, const RectF &geometry, const RectF &area) const; \
    };

namespace Original
{
CLASSES
#include "placement-old.inc"
}
namespace KWin
{
CLASSES
#include "placement-new.inc"
}

int main()
{
    Original::Placement before;
    KWin::Placement after;
    int checks = 0, cascaded = 0, covering = 0, further = 0;
    const auto check = [&](const char *what, bool good) {
        ++checks;
        if (!good && ++differences < 20) {
            printf("differ: %s in round %d\n", what, checks);
        }
    };
    std::vector<Window> windows;
    const auto desk = [&](int count, bool fractions) {
        const double grid = fractions ? 1 / 1.25 : 40;
        const auto place = [&](double from, double to) { return std::round(roll(from, to) / grid) * grid; };
        const RectF area(place(-2000, 2000), place(-500, 500), place(800, 4000), place(600, 2200));
        windows.assign(count + 1, {});
        for (Window &window : windows) {
            window.frame = RectF(place(area.left() - 100, area.right()), place(area.top() - 100, area.bottom()), grid + place(0, 1400), grid + place(0, 900));
            // Some are exactly where another one is, or a step further.
            if (roll(4) == 0) {
                const QPointF step(area.width() / 48, area.height() / 48);
                window.frame.moveTopLeft(windows[roll(windows.size())].frame.topLeft() + step * roll(3));
            }
            window.client = roll(20);
            window.shown = roll(10);
            window.onDesktop = roll(10);
            window.onActivity = roll(30);
            window.above = roll(8) == 0;
            window.below = roll(8) == 0;
            window.dock = roll(10) == 0;
            window.background = roll(20) == 0;
        }
        if (roll(20) == 0) {
            windows[0].frame.setSize(area.size() * roll(0.9, 1.2));
        }
        QList<Window *> list;
        for (Window &window : windows) {
            list.append(&window);
        }
        std::shuffle(list.begin(), list.end(), dice);
        Original::workspace()->m_windows = KWin::workspace()->m_windows = list;
        Original::workspace()->area = KWin::workspace()->area = area;
        // The next screen, which isn't always there.
        Original::workspace()->beside = KWin::workspace()->beside = roll(3) ? area.translated(area.width() * (roll(3) - 1), area.height() * (roll(3) - 1)) : area;
        return area;
    };

    for (int round = 0; round < 60000; ++round) {
        const RectF area = desk(roll(14), roll(2));
        const Window *window = &windows[0];
        const auto smart = before.placeSmart(window, area, PlacementUnknown);
        covering += smart == area.topLeft();
        check("smart", smart == after.placeSmart(window, area, PlacementUnknown));
        check("random", before.placeAtRandom(window, area.toRect(), PlacementUnknown) == after.placeAtRandom(window, area.toRect(), PlacementUnknown));
        const RectF cascade = before.cascadeIfCovering(window, window->frame, area);
        cascaded += cascade != window->frame;
        check("cascade", cascade == after.cascadeIfCovering(window, window->frame, area));
        for (const bool edge : {true, false}) {
            const auto a = Original::workspace();
            const auto b = KWin::workspace();
            const qreal left = a->packPositionLeft(window, window->frame.left(), edge);
            further += window->frame.left() <= area.left() && left != window->frame.left();
            check("left", left == b->packPositionLeft(window, window->frame.left(), edge));
            check("right", a->packPositionRight(window, window->frame.right(), edge) == b->packPositionRight(window, window->frame.right(), edge));
            check("up", a->packPositionUp(window, window->frame.top(), edge) == b->packPositionUp(window, window->frame.top(), edge));
            check("down", a->packPositionDown(window, window->frame.bottom(), edge) == b->packPositionDown(window, window->frame.bottom(), edge));
        }
    }
    printf("%d places, %d differ (%d windows cascaded, %d in the corner, %d went to the next screen)\n", checks, differences, cascaded, covering, further);

    printTimesHeader();
    for (const int count : {5, 40}) {
        const RectF area = desk(count, true);
        const Window *window = &windows[0];
        const std::string name = std::to_string(count) + " windows";
        printTimes(("smart, " + name).c_str(), nanoseconds([&] {
            keep(before.placeSmart(window, area, PlacementUnknown));
        }), nanoseconds([&] {
            keep(after.placeSmart(window, area, PlacementUnknown));
        }));
        printTimes(("cascade, " + name).c_str(), nanoseconds([&] {
            keep(before.cascadeIfCovering(window, window->frame, area));
        }), nanoseconds([&] {
            keep(after.cascadeIfCovering(window, window->frame, area));
        }));
    }
    return differences != 0;
}
