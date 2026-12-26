// Compare the motion sent to old clients, including reversals, timeouts and interleaved axes.
#include <QtCore>
#include "compare.h"
#include "facet/wheel.h"

using namespace KWin;
struct Seat
{
    std::chrono::milliseconds now{};
    auto timestamp() const { return now; }
} seat;

namespace Before
{
struct PointerInterfacePrivate
{
#include "axis.inc"
    AxisAccumulator axisAccumulator;
    Seat *seat = &::seat;
};
#include "wheel-old.inc"
}
namespace After
{
struct PointerInterfacePrivate
{
    Facet::Wheel wheels[2]{};
    Seat *seat = &::seat;
};
#include "wheel-new.inc"
}

int main()
{
    Before::PointerInterfacePrivate before;
    After::PointerInterfacePrivate after;
    int units = 0;
    auto turn = [&](auto &pointer, auto orientation, double delta) {
        int distance = 0, clicks = 0;
        updateAccumulators(orientation, delta, units, &pointer, distance, clicks);
        return std::pair(distance, clicks);
    };
    const int turns[] = {1, 15, 30, 59, 60, 61, 119, 120, 121, 239, 300};
    for (int i = 0; i < 1000000; ++i) {
        units = turns[roll(std::size(turns))] * (roll(4) ? 1 : -1);
        seat.now += std::chrono::milliseconds(roll(9) ? roll(20) : 999 + roll(3));
        const auto orientation = roll(2) ? Qt::Vertical : Qt::Horizontal;
        const double delta = units * roll(0., 1.);
        differences += turn(before, orientation, delta) != turn(after, orientation, delta);
    }
    printf("1000000 wheel turns: %d differ\n", differences);
    units = 15;
    printTimesHeader();
    printTimes("wheel turn", nanoseconds([&] { keep(turn(before, Qt::Vertical, 1.5)); }), nanoseconds([&] { keep(turn(after, Qt::Vertical, 1.5)); }));
    return differences != 0;
}
