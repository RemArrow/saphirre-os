// Runs animations and springs and shakes the pointer with KWin's original code and with ours.
// See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"

#include "core/rect.h"
#include "effect/springmotion.h"
#include "effect/timeline.h"
#include "facet/motion.h"
#include "input_event.h"
#include "shakedetector.h"
// Both have the same names, so the original is declared here in a namespace of its own.
#define KWin Original
#include "input_event.h"
#include "original/effect/springmotion.h"
#include "original/effect/timeline.h"
#include "original/shakedetector.h"
#undef KWin

using namespace std::chrono_literals;

static void count(bool same, const char *what)
{
    if (!same && ++differences <= 10) {
        printf("differs: %s\n", what);
    }
}

template<typename TimeLine>
static auto state(const TimeLine &line)
{
    return std::tuple(line.value(), line.progress(), line.elapsed(), line.duration(), line.done(), line.running(), int(line.direction()), int(line.sourceRedirectMode()), int(line.targetRedirectMode()));
}

// Does the same with both.
template<typename Work>
static void both(Original::TimeLine &before, KWin::TimeLine &after, Work &&work)
{
    work(before);
    work(after);
}

static void timelines()
{
    for (int round = 0; round < 60000; ++round) {
        const auto duration = [] { return std::chrono::milliseconds(roll(4) ? 1 + roll(400) : 1 + roll(4)); };
        const auto length = duration();
        const bool backward = roll(2);
        Original::TimeLine before(length, backward ? Original::TimeLine::Backward : Original::TimeLine::Forward);
        KWin::TimeLine after(length, backward ? KWin::TimeLine::Backward : KWin::TimeLine::Forward);
        Original::AnimationClock clockBefore;
        KWin::AnimationClock clockAfter;
        std::chrono::nanoseconds now(roll(3) ? dice() * 1000ll : 0);
        for (int step = 0; step < 40; ++step) {
            // Fast and slow displays, missed frames, no time at all, and time that goes backwards.
            now += std::chrono::nanoseconds(roll(12) ? 100000 + roll(20000000) : roll(3) ? roll(1200000) : roll(2) ? 300000000 : -roll(5000000));
            const uint refresh = roll(3) ? QList<uint>{60000, 59940, 144000, 240000, 30000, 1000, 24}[roll(7)] : 0;
            const auto other = duration();
            const int choice = roll(30), mode = roll(2);
            both(before, after, [&]<typename TimeLine>(TimeLine &line) {
                switch (choice) {
                case 0: line.toggleDirection(); break;
                case 1: line.setDirection(typename TimeLine::Direction(mode)); break;
                case 2: line.setDuration(other); break;
                case 3: line.setElapsed(mode ? other : 0ms); break;
                case 4: line.reset(); break;
                case 5: line.setSourceRedirectMode(typename TimeLine::RedirectMode(mode)); break;
                case 6: line.setTargetRedirectMode(typename TimeLine::RedirectMode(mode)); break;
                case 7: line.setEasingCurve(mode ? QEasingCurve::InOutCubic : QEasingCurve::OutBack); break;
                case 8: { TimeLine copy(line); copy.advance(now, refresh); line = mode ? copy : line; break; }
                default: line.advance(now, refresh);
                }
            });
            count(state(before) == state(after), "timeline");
            count(clockBefore.tick(now, refresh) == clockAfter.tick(now, refresh), "clock");
            if (choice == 0) {
                clockBefore.reset();
                clockAfter.reset();
            }
        }
    }
}

static int shakes()
{
    int shaken = 0;
    for (int round = 0; round < 20000; ++round) {
        Original::ShakeDetector before;
        KWin::ShakeDetector after;
        const quint64 interval = QList<quint64>{1000, 300, 50, 0}[roll(4)];
        const double sensitivity = QList<double>{4, 1.5, 8, 0}[roll(4)];
        before.setInterval(interval);
        after.setInterval(interval);
        before.setSensitivity(sensitivity);
        after.setSensitivity(sensitivity);
        QPointF position(roll(1920), roll(1080)), way(1, 0);
        std::chrono::microseconds now(roll(1000000));
        const double wild = roll(-1.0, 1.0);
        for (int step = 0; step < 120; ++step) {
            if (roll(8) == 0) {
                way = roll(3) ? QPointF(-way.x(), way.y() + roll(-0.2, 0.2)) : QPointF(roll(-1.0, 1.0), roll(-1.0, 1.0));
            }
            position += way * (roll(6) ? 40 : 0.5) * (1 + wild);
            now += std::chrono::microseconds(roll(40) ? roll(16000) : 400000);
            if (roll(300) == 0) {
                before.reset();
                after.reset();
            }
            Original::PointerMotionEvent eventBefore{position, now};
            KWin::PointerMotionEvent eventAfter{position, now};
            const bool result = before.update(&eventBefore);
            shaken += result;
            count(result == after.update(&eventAfter), "shake");
        }
    }
    return shaken;
}

using namespace KWin;
// Returns how many of them came to rest.
static int springs()
{
    int rested = 0;
    for (int round = 0; round < 60000; ++round) {
        // Slack and tight, and no animations at all.
        const double strength = roll(10) ? roll(1.0, 2000.0) : INFINITY, damping = roll(3) ? 1.1 : roll(0.0, 2.0);
        Original::SpringMotion before(strength, damping);
        KWin::SpringMotion after(strength, damping);
        for (int step = 0; step < 40; ++step) {
            const int choice = roll(20);
            const std::chrono::milliseconds time(roll(12) ? roll(40) : roll(600));
            const double value = roll(-3000.0, 3000.0), epsilon = roll(0.0, 3.0);
            const auto each = [&](auto &spring) {
                switch (choice) {
                case 0: spring.setAnchor(value); break;
                case 1: spring.setPosition(value); break;
                case 2: spring.setVelocity(value); break;
                case 3: spring.setEpsilon(epsilon); break;
                default: spring.advance(time);
                }
                return std::tuple(spring.position(), spring.velocity(), spring.anchor(), spring.isMoving());
            };
            const auto result = each(before);
            count(result == each(after), "spring");
            rested += !std::get<3>(result);
        }
    }
    return rested;
}

int main()
{
    timelines();
    const int shaken = shakes();
    const int rested = springs();
    printf("2400000 steps of animations, 2400000 of springs (%d at rest), 2400000 of the pointer (%d shakes): %d differ\n\n", rested, shaken, differences);

    printTimesHeader();
    Original::TimeLine lineBefore(1h);
    KWin::TimeLine lineAfter(1h);
    std::chrono::nanoseconds now = 0ns;
    printTimes("one frame of an animation", nanoseconds([&] { lineBefore.advance(now += 7ms, 144000); keep(lineBefore.value()); }),
               nanoseconds([&] { lineAfter.advance(now += 7ms, 144000); keep(lineAfter.value()); }));
    // Pulled back out each time, so that it never rests.
    Original::SpringMotion springBefore;
    KWin::SpringMotion springAfter;
    const auto pull = [](auto &spring) {
        spring.advance(7ms);
        if (!spring.isMoving()) {
            spring.setAnchor(1000 - spring.anchor());
        }
        keep(spring.position());
    };
    printTimes("one frame of a spring", nanoseconds([&] { pull(springBefore); }), nanoseconds([&] { pull(springAfter); }));
    Original::ShakeDetector shakeBefore;
    KWin::ShakeDetector shakeAfter;
    std::chrono::microseconds time = 0us;
    int step = 0;
    const auto place = [&] { ++step; return QPointF((step / 6 % 2 ? step % 6 : 6 - step % 6) * 3, step % 90); };
    printTimes("pointer moved", nanoseconds([&] { Original::PointerMotionEvent event{place(), time += 4ms}; keep(shakeBefore.update(&event)); }),
               nanoseconds([&] { KWin::PointerMotionEvent event{place(), time += 4ms}; keep(shakeAfter.update(&event)); }));
    return differences != 0;
}
