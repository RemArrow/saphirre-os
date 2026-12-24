// Cuts parts of windows with KWin's original code and with ours, which has to give exactly the same numbers.
// Both are cut out of scene/itemgeometry.cpp. See tests/facet/compare.sh.
//
// The original never returns if cells have no size, so there are always at least 1 x 1 cells. It also makes additional
// parts without a size when lines don't come out exactly. Ours leaves those out, so they are only counted here.
#define QT_NO_DEBUG // Otherwise it stops at those.
#include <QtCore>
#include <cstring>
#include <span>

#include "compare.h"
#include "facet/quads.h"

using KWin::RectF;
namespace Original
{
#include "quads-types.inc"
#include "quads-old.inc"
}
namespace KWin
{
#include "quads-new.inc"
}

template<typename Quad, typename Vertex>
static Quad makeQuad(const std::array<double, 16> &numbers)
{
    Quad quad;
    for (int i = 0; i < 4; ++i) {
        quad[i] = Vertex(numbers[i * 4], numbers[i * 4 + 1], numbers[i * 4 + 2], numbers[i * 4 + 3]);
    }
    return quad;
}

int main()
{
    int parts = 0, empty = 0;
    const auto check = [&](const char *what, const Original::WindowQuadList &all, const KWin::WindowQuadList &after, const Original::WindowQuadList &input) {
        Original::WindowQuadList before;
        for (const auto &part : all) {
            const bool asBefore = std::ranges::any_of(input, [&](const auto &quad) {
                return std::memcmp(&quad, &part, sizeof(quad)) == 0;
            });
            if (asBefore || (part[0].x() < part[1].x() && part[0].y() < part[3].y())) {
                before.append(part);
            } else {
                ++empty;
            }
        }
        parts += before.size();
        // As numbers and not as bytes, because 0 and -0 are the same place.
        const auto numbers = [](const auto &quads) {
            return std::span(reinterpret_cast<const double *>(quads.data()), quads.size() * 16);
        };
        if (!std::ranges::equal(numbers(before), numbers(after))) {
            if (++differences < 10) {
                printf("differ: %s, %d and %d parts\n", what, int(before.size()), int(after.size()));
            }
        }
    };
    const int rounds = 60000;
    for (int round = 0; round < rounds; ++round) {
        Original::WindowQuadList before;
        KWin::WindowQuadList after;
        const bool whole = roll(2);
        const auto number = [&](double from, double to) {
            const double value = roll(from, to);
            return whole ? std::round(value) : value;
        };
        for (int i = roll(5); i > 0; --i) {
            const double left = number(-50, 300), top = number(-50, 300);
            const double right = left + (roll(12) ? number(0, 200) : 0), bottom = top + (roll(12) ? number(0, 200) : 0);
            std::array<double, 16> numbers{left, top, roll(0., 1.), roll(0., 1.), right, top, roll(0., 1.), roll(0., 1.),
                                           right, bottom, roll(0., 1.), roll(0., 1.), left, bottom, roll(0., 1.), roll(0., 1.)};
            before.append(makeQuad<Original::WindowQuad, Original::WindowVertex>(numbers));
            after.append(makeQuad<KWin::WindowQuad, KWin::WindowVertex>(numbers));
        }
        const int cell = 5 + roll(80), columns = 1 + roll(25), rows = 1 + roll(25);
        check("grid", before.makeGrid(cell), after.makeGrid(cell), before);
        // Nothing to divide if everything is on one line.
        const bool flat = std::ranges::all_of(before, [&](const auto &quad) {
            return quad.left() == quad.right() || quad.top() == quad.bottom();
        });
        if (!flat) {
            check("regular grid", before.makeRegularGrid(columns, rows), after.makeRegularGrid(columns, rows), before);
        }
        const double at = number(-60, 500);
        check("split down", before.splitAtX(at), after.splitAtX(at), before);
        check("split across", before.splitAtY(at), after.splitAtY(at), before);
    }
    printf("%d rounds, %d parts, %d differ (without %d empty ones of the original)\n", rounds, parts, differences, empty);

    printTimesHeader();
    const std::array<double, 16> window{0, 0, 0, 0, 1280, 0, 1, 0, 1280, 800, 1, 1, 0, 800, 0, 1};
    Original::WindowQuadList before;
    KWin::WindowQuadList after;
    before.append(makeQuad<Original::WindowQuad, Original::WindowVertex>(window));
    after.append(makeQuad<KWin::WindowQuad, KWin::WindowVertex>(window));
    printTimes("wobbly window, 20 x 20", nanoseconds([&] {
        keep(before.makeRegularGrid(20, 20));
    }), nanoseconds([&] {
        keep(after.makeRegularGrid(20, 20));
    }));
    printTimes("magic lamp, cells of 40", nanoseconds([&] {
        keep(before.makeGrid(40));
    }), nanoseconds([&] {
        keep(after.makeGrid(40));
    }));
    return differences != 0;
}
