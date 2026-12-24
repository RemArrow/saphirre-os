// Moves and resizes windows close to others with KWin's original code and with ours. Both are cut out of workspace.cpp
// and get simple windows. See tests/facet/compare.sh.
//
// All positions are multiples of 1/4: the original adds up left edges and widths, which rounds with other fractions.
#include <QtCore>

#include "compare.h"
#include "effect/globals.h"
#include "facet/placement.h"

using namespace KWin;

struct LogicalOutput
{
};

struct Window
{
    RectF frame;
    MaximizeMode maximized = MaximizeRestore;
    bool shown = true, onDesktop = true, onActivity = true, unmanaged = false, background = false, dock = false;

    bool isShown() const { return shown; }
    bool isOnCurrentDesktop() const { return onDesktop; }
    bool isOnCurrentActivity() const { return onActivity; }
    bool isUnmanaged() const { return unmanaged; }
    bool isDesktop() const { return background; }
    bool isDock() const { return dock; }
    bool isSplash() const { return false; }
    bool isNotification() const { return false; }
    bool isCriticalNotification() const { return false; }
    bool isOnScreenDisplay() const { return false; }
    bool isAppletPopup() const { return false; }
    MaximizeMode maximizeMode() const { return maximized; }
    RectF frameGeometry() const { return frame; }
    RectF rect() const { return RectF(QPointF(0, 0), frame.size()); }
    QSizeF size() const { return frame.size(); }
    qreal x() const { return frame.x(); }
    qreal y() const { return frame.y(); }
    qreal width() const { return frame.width(); }
    qreal height() const { return frame.height(); }
};

struct Options
{
    int border = 10, window = 10, center = 0;
    bool overlapping = false;
    int borderSnapZone() const { return border; }
    int windowSnapZone() const { return window; }
    int centerSnapZone() const { return center; }
    bool isSnapOnlyWhenOverlapping() const { return overlapping; }
};
static Options theOptions;
static Options *options = &theOptions;

struct Desk
{
    QList<Window *> m_windows;
    RectF area;
    const LogicalOutput *outputAt(const QPointF &) const { return nullptr; }
    RectF clientArea(int, const Window *, const LogicalOutput *) const { return area; }
    RectF clientArea(int, const Window *, const QPointF &) const { return area; }
};

namespace Original
{
struct Workspace : Desk
{
    QPointF adjustWindowPosition(const Window *window, QPointF pos, bool unrestricted, double snapAdjust) const;
    RectF adjustWindowSize(const Window *window, RectF moveResizeGeom, Gravity gravity) const;
};
#include "snapping-old.inc"
}
namespace KWin
{
struct Workspace : Desk
{
    QPointF adjustWindowPosition(const Window *window, QPointF pos, bool unrestricted, double snapAdjust) const;
    RectF adjustWindowSize(const Window *window, RectF moveResizeGeom, Gravity gravity) const;
};
#include "snapping-new.inc"
}

int main()
{
    Original::Workspace before;
    KWin::Workspace after;
    std::vector<Window> windows;
    int moved = 0, resized = 0, snapped = 0, corners = 0;
    // The original takes the right end of the screen for the largest distance, so that has to be larger than the zones.
    const auto desk = [&](int count) {
        const double grid = roll(3) ? 1 : 0.25;
        const auto place = [&](double from, double to) { return std::round(roll(from, to) / grid) * grid; };
        const RectF area(place(0, 300), place(0, 200), place(500, 1000), place(400, 700));
        windows.assign(count + 1, {});
        QList<Window *> list;
        for (Window &window : windows) {
            window.frame = RectF(place(area.left() - 50, area.right()), place(area.top() - 50, area.bottom()), place(40, 400), place(40, 300));
            window.shown = roll(10);
            window.onDesktop = roll(10);
            window.onActivity = roll(30);
            window.unmanaged = roll(30) == 0;
            window.background = roll(30) == 0;
            window.dock = roll(20) == 0;
            list.append(&window);
        }
        windows[0].maximized = roll(4) ? MaximizeRestore : MaximizeMode(roll(4));
        before.m_windows = after.m_windows = list;
        before.area = after.area = area;
        return grid;
    };
    for (int round = 0; round < 60000; ++round) {
        const double grid = desk(roll(12));
        const auto place = [&](double from, double to) { return std::round(roll(from, to) / grid) * grid; };
        const auto zone = [] { return roll(4) ? roll(40) : 0; };
        theOptions = {zone(), zone(), zone(), roll(3) == 0};
        const Window *window = &windows[0];
        for (int i = 0; i < 12; ++i) {
            const RectF &close = roll(3) ? windows[roll(windows.size())].frame : before.area;
            // Most positions are close to the edge of something.
            const QPointF pos(std::array{close.left(), close.right(), close.right() - window->width(), close.left() - window->width(), close.center().x() - window->width() / 2}[roll(5)] + place(-30, 30),
                              std::array{close.top(), close.bottom(), close.bottom() - window->height(), close.top() - window->height(), close.center().y() - window->height() / 2}[roll(5)] + place(-30, 30));
            const bool unrestricted = roll(2);
            const double adjust = roll(3) ? 1.0 : 2.5;
            const QPointF a = before.adjustWindowPosition(window, pos, unrestricted, adjust);
            const QPointF b = after.adjustWindowPosition(window, pos, unrestricted, adjust);
            ++moved;
            snapped += a != pos;
            corners += a.x() != pos.x() && a.y() != pos.y();
            if ((a.x() != b.x() || a.y() != b.y()) && ++differences < 8) {
                printf("differ: moved to %g %g, original %g %g, ours %g %g\n", pos.x(), pos.y(), a.x(), a.y(), b.x(), b.y());
            }

            RectF size(pos, QSizeF(place(40, 400), place(40, 300)));
            const Gravity gravity = Gravity::Kind(1 + roll(8));
            const RectF c = before.adjustWindowSize(window, size, gravity);
            const RectF d = after.adjustWindowSize(window, size, gravity);
            ++resized;
            snapped += c != size;
            if ((c.left() != d.left() || c.top() != d.top() || c.right() != d.right() || c.bottom() != d.bottom()) && ++differences < 8) {
                printf("differ: resized with gravity %d\n", int(Gravity::Kind(gravity)));
            }
        }
    }
    printf("%d moved, %d resized, %d differ (%d snapped, %d moves in both directions)\n", moved, resized, differences, snapped, corners);

    printTimesHeader();
    theOptions = {};
    for (const int count : {5, 40}) {
        desk(count);
        const Window *window = &windows[0];
        const std::string name = std::to_string(count) + " windows";
        printTimes(("move, " + name).c_str(), nanoseconds([&] {
            keep(before.adjustWindowPosition(window, window->frame.topLeft(), false, 1));
        }), nanoseconds([&] {
            keep(after.adjustWindowPosition(window, window->frame.topLeft(), false, 1));
        }));
        printTimes(("resize, " + name).c_str(), nanoseconds([&] {
            keep(before.adjustWindowSize(window, window->frame, Gravity::BottomRight));
        }), nanoseconds([&] {
            keep(after.adjustWindowSize(window, window->frame, Gravity::BottomRight));
        }));
    }
    return differences != 0;
}
