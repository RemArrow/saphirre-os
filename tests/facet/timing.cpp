// Plans frames with KWin's original code and with ours, for displays that behave well and badly. The original function
// is cut out of renderloop.cpp, and gets the time from a variable. See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "facet/timing.h"

#define KWin Original
#include "original/core/renderjournal.h"
#undef KWin

using namespace std::chrono_literals;

namespace Original
{
using KWin::PresentationMode;

struct RenderLoopPrivate
{
    std::chrono::nanoseconds now;
    std::chrono::nanoseconds lastPresentationTimestamp{0};
    std::chrono::nanoseconds nextPresentationTimestamp{0};
    std::chrono::nanoseconds lastPresentNotBefore{0};
    bool wasTripleBuffering = false;
    int doubleBufferingCounter = 0;
    struct
    {
        bool active = false;
        std::optional<std::chrono::nanoseconds> started;
        bool isActive() const { return active; }
        void start(std::chrono::nanoseconds time) { started = time; }
    } compositeTimer;
    RenderJournal renderJournal;
    int refreshRate = 60000;
    std::optional<int> pendingReschedule;
    std::chrono::nanoseconds safetyMargin{0};
    PresentationMode presentationMode = PresentationMode::VSync;
    int maxPendingFrameCount = 1;

    void scheduleRepaint(std::chrono::nanoseconds lastTargetTimestamp, std::chrono::nanoseconds presentNotBefore);
};
#include "scheduleRepaint.inc"
}

int main()
{
    using namespace KWin::Facet;
    int plans = 0, kept = 0;
    for (int display = 0; display < 3000; ++display) {
        Original::RenderLoopPrivate old;
        Schedule schedule;
        old.refreshRate = std::array{60000, 59940, 144000, 240000, 30000, 1000}[roll(6)];
        old.safetyMargin = std::chrono::microseconds(roll(3000));
        old.maxPendingFrameCount = 1 + roll(3);
        std::chrono::nanoseconds now = std::chrono::seconds(roll(100000));
        const std::chrono::nanoseconds interval(1'000'000'000'000 / old.refreshRate);
        const double usual = roll(0.1, 1.6);
        for (int frame = 0; frame < 400; ++frame) {
            if (roll(100) == 0) {
                old.presentationMode = KWin::PresentationMode(roll(4));
            }
            now += roll(50) ? std::chrono::nanoseconds(int64_t(interval.count() * roll(0.0, 1.5))) : std::chrono::nanoseconds(5s);
            old.now = now;
            if (roll(2)) {
                const std::chrono::nanoseconds took(int64_t(interval.count() * usual * roll(0.7, roll(20) ? 1.1 : 3.0)));
                old.renderJournal.add(std::max<std::chrono::nanoseconds>(2ms, took), now);
                facet_schedule_rendered(schedule, took.count(), now.count());
                // A driver that reports a time in the past gets the current one instead.
                const auto presented = roll(30) ? now - std::chrono::microseconds(roll(300)) : now - 3s;
                const bool plausible = facet_schedule_presented(schedule, presented.count(), now.count());
                differences += plausible != (old.lastPresentationTimestamp <= presented);
                old.lastPresentationTimestamp = plausible ? presented : now;
            }
            const auto notBefore = now + std::chrono::nanoseconds(int64_t(interval.count() * roll(-1.0, roll(4) ? 1.0 : 6.0)));
            const auto after = roll(2) ? old.nextPresentationTimestamp : old.lastPresentationTimestamp;
            old.compositeTimer.active = roll(2);
            old.compositeTimer.started.reset();
            old.scheduleRepaint(after, notBefore);

            const Display properties{old.refreshRate, old.maxPendingFrameCount, old.safetyMargin, old.presentationMode};
            int64_t start = 0;
            const bool changed = facet_schedule_plan(schedule, properties, now.count(), after.count(), notBefore.count(), old.compositeTimer.active, start);
            ++plans;
            kept += !changed;
            differences += changed != old.compositeTimer.started.has_value()
                || (changed && start != old.compositeTimer.started->count())
                || schedule.nextPresentation != old.nextPresentationTimestamp
                || schedule.notBefore != old.lastPresentNotBefore
                || schedule.lastPresentation != old.lastPresentationTimestamp
                || schedule.tripleBuffering != old.wasTripleBuffering
                || std::chrono::nanoseconds(facet_schedule_predicted_render_time(schedule)) != old.renderJournal.result();
        }
    }
    printf("%d plans, %d of them unchanged, %d differences\n", plans, kept, differences);
    return differences != 0;
}
