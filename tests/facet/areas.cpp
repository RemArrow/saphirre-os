// Keeps windows on screens and pushes the pointer from one to the next, with KWin's original code and with ours. Both are
// cut out of window.cpp and pointer_input.cpp and get simple stand-ins for the rest. See tests/facet/compare.sh.
//
// Ours adds things up in another order, so the last digits may differ. KWin notes the time of a movement before it asks
// how long ago the last one was, so its barriers never forget anything. Here, both are told the right time.
#define QT_NO_DEBUG
#include <QtCore>
#include <cmath>

#include "compare.h"
#include "facet/area.h"

using KWin::RectF;

struct LogicalOutput
{
    RectF area;
    RectF geometry() const { return area; }
    RectF geometryF() const { return area; }
};
struct MovedWindow
{
    int what;
    bool isInteractiveMove() const { return what == 1; }
    bool isInteractiveResize() const { return what == 2; }
};
struct Edges
{
    bool near;
    bool inApproachGeometry(const QPoint &) const { return near; }
};
struct Workspace
{
    std::vector<LogicalOutput> outputs;
    MovedWindow moved{0};
    Edges edges{false};
    const MovedWindow *moveResizeWindow() const { return moved.what ? &moved : nullptr; }
    const Edges *screenEdges() const { return &edges; }
    const LogicalOutput *outputAt(const QPointF &place) const
    {
        const auto away = [&](const LogicalOutput &output) {
            const double x = std::clamp(place.x(), output.area.left(), output.area.right() - 1) - place.x();
            const double y = std::clamp(place.y(), output.area.top(), output.area.bottom() - 1) - place.y();
            return x * x + y * y;
        };
        return &*std::ranges::min_element(outputs, {}, away);
    }
};
static Workspace theWorkspace;
static Workspace *workspace() { return &theWorkspace; }
struct Options
{
    double barrier = 100;
    bool corner = true;
    double edgeBarrier() const { return barrier; }
    bool cornerBarrier() const { return corner; }
};
static Options theOptions, *options = &theOptions;

// Windows only take whole steps, as terminals do.
static RectF resizeWithChecks(const RectF &geometry, const QSizeF &size) { return RectF(geometry.topLeft(), QSizeF(std::floor(size.width() / 8) * 8, std::floor(size.height() / 8) * 8)); }

#define STAND_INS                                                                                                                                          \
    struct Window                                                                                                                                          \
    {                                                                                                                                                      \
        RectF frame;                                                                                                                                       \
        RectF moveResizeGeometry() const { return frame; }                                                                                                 \
        RectF keepInArea(RectF geometry, RectF area, bool partial = false) const;                                                                          \
        void checkOffscreenPosition(RectF *geom, const RectF &screenArea);                                                                                 \
        RectF moveToArea(const RectF &geometry, const RectF &oldArea, const RectF &newArea);                                                               \
    };                                                                                                                                                     \
    struct PointerInputRedirection                                                                                                                         \
    {                                                                                                                                                      \
        _Pragma("GCC diagnostic ignored \"-Wreturn-type\"")
#define FUNCTIONS                                                                                                                                          \
    QPointF m_pos;                                                                                                                                         \
    std::chrono::microseconds m_lastMoveTime{0};                                                                                                           \
    QPointF applyEdgeBarrier(const QPointF &pos, const QPointF &relativeMotion, const LogicalOutput *currentOutput, Time time);                            \
    EdgeBarrierType edgeBarrierType(const QPointF &pos, const RectF &lastOutputGeometry) const;                                                            \
    qreal edgeBarrier(EdgeBarrierType type) const;                                                                                                         \
    }

namespace Original
{
using Time = std::chrono::microseconds;
STAND_INS
#include "areas-types.inc"
QPointF m_movementInEdgeBarrier;
EdgeBarrierType m_lastEdgeBarrierType = EdgeBarrierType::NormalBarrier;
FUNCTIONS;
#include "areas-old.inc"
}
namespace KWin
{
using Time = std::chrono::duration<double>;
STAND_INS
#include "areas-types.inc"
const std::unique_ptr<Facet::Barrier> m_barrier = std::make_unique<Facet::Barrier>();
FUNCTIONS;
#include "areas-new.inc"
}

int main()
{
    long checks = 0, crossings = 0, held = 0;
    double largest = 0;
    const auto same = [&](const char *what, std::initializer_list<std::pair<double, double>> numbers) {
        ++checks;
        for (const auto &[before, after] : numbers) {
            const double off = std::abs(before - after);
            largest = std::max(largest, off);
            if (!(off < 1e-7)) {
                if (++differences < 10) {
                    printf("differ: %s, %f and %f\n", what, before, after);
                }
                return;
            }
        }
    };
    const auto sameRect = [&](const char *what, const RectF &before, const RectF &after) {
        same(what, {{before.left(), after.left()}, {before.top(), after.top()}, {before.right(), after.right()}, {before.bottom(), after.bottom()}});
    };
    for (int round = 0; round < 1000000; ++round) {
        const bool whole = roll(2);
        const auto number = [&](double from, double to) {
            const double value = roll(from, to);
            return whole ? std::round(value) : value;
        };
        const RectF window(number(-2000, 3000), number(-1500, 2500), number(1, 2500), number(1, 1800));
        const RectF area(number(-100, 100), number(-100, 100), number(200, 4000), number(200, 2200));
        const RectF other(number(-2000, 4000), number(-1000, 1000), number(200, 4000), number(200, 2200));
        Original::Window before{window};
        KWin::Window after{window};
        const bool partial = roll(2);
        sameRect("kept inside", before.keepInArea(window, area, partial), after.keepInArea(window, area, partial));
        RectF there = window, here = window;
        before.checkOffscreenPosition(&there, area);
        after.checkOffscreenPosition(&here, area);
        sameRect("brought back", there, here);
        const RectF fitting = roll(2) ? window.intersected(area) : window;
        sameRect("other area", before.moveToArea(fitting, area, other), after.moveToArea(fitting, area, other));
    }
    for (int round = 0; round < 4000; ++round) {
        const double width = roll(3) ? 1920 : 1536.5, height = roll(3) ? 1080 : 864;
        theWorkspace.outputs = {{RectF(0, 0, width, height)}, {RectF(width, roll(400) - 200, 1920, 1080)}, {RectF(roll(300), height, 2560, 1440)}};
        theOptions = {roll(4) ? 100. : roll(0., 300.), bool(roll(2))};
        Original::PointerInputRedirection before;
        KWin::PointerInputRedirection after;
        before.m_pos = after.m_pos = QPointF(width / 2, height / 2);
        std::chrono::microseconds time{0};
        double x = 0, y = 0;
        for (int step = 0; step < 500; ++step) {
            if (roll(25) == 0) {
                x = roll(-40., 40.), y = roll(-40., 40.);
                theWorkspace.moved.what = roll(8) ? 0 : 1 + roll(2);
                theWorkspace.edges.near = roll(6) == 0;
            }
            before.m_lastMoveTime = time;
            time += std::chrono::microseconds(roll(200000));
            const QPointF motion = roll(50) ? QPointF(x + roll(-3., 3.), y + roll(-3., 3.)) : QPointF();
            const QPointF target = before.m_pos + motion;
            const LogicalOutput *output = workspace()->outputAt(target);
            const QPointF there = before.applyEdgeBarrier(Original::confineToBoundingBox(target, output->geometry()), motion, output, time);
            const QPointF here = after.applyEdgeBarrier(KWin::confineToBoundingBox(target, output->geometry()), motion, output, time - before.m_lastMoveTime);
            same("pointer", {{there.x(), here.x()}, {there.y(), here.y()}});
            const bool crosses = !workspace()->outputAt(before.m_pos)->area.contains(there);
            crossings += crosses;
            held += !crosses && !workspace()->outputAt(before.m_pos)->area.contains(target);
            before.m_pos = after.m_pos = there;
        }
    }
    printf("%ld checks (the pointer was held %ld times and went on %ld times), largest difference %.1e, %d differ\n", checks, held, crossings, largest, differences);

    printTimesHeader();
    Original::Window before{RectF(1500, 900, 800, 600)};
    KWin::Window after{RectF(1500, 900, 800, 600)};
    const RectF area(0, 0, 1920, 1040), other(1920, 0, 2560, 1400);
    printTimes("keeping a window inside", nanoseconds([&] {
        keep(before.keepInArea(before.frame, area));
    }), nanoseconds([&] {
        keep(after.keepInArea(after.frame, area));
    }));
    printTimes("moving it to another screen", nanoseconds([&] {
        keep(before.moveToArea(before.frame, area, other));
    }), nanoseconds([&] {
        keep(after.moveToArea(after.frame, area, other));
    }));
    return differences != 0;
}
