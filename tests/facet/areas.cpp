// Keeps windows on screens, with KWin's original code and with ours. Both are cut out of window.cpp and get simple
// stand-ins for the rest. See tests/facet/compare.sh.
//
// Ours adds things up in another order, so the last digits may differ.
#define QT_NO_DEBUG
#include <QtCore>
#include <cmath>

#include "compare.h"
#include "facet/area.h"

using KWin::RectF;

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
    };
namespace Original
{
STAND_INS
#include "areas-old.inc"
}
namespace KWin
{
STAND_INS
#include "areas-new.inc"
}

int main()
{
    long checks = 0;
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
    printf("%ld checks, largest difference %.1e, %d differ\n", checks, largest, differences);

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
