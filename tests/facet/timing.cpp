// Plans frames with KWin's original render loop and with ours, for displays that behave well and badly, while frames are on their
// way, while others are drawn or not wanted, and with a window that decides alone when there is a new picture. Both loops are cut out
// of renderloop.cpp whole. The clock, the timers and the windows are made up. See tests/facet/compare.sh.
#include <QtCore>

#include <fstream>

#include "compare.h"
#include "core/rect.h"
#include "facet/timing.h"

#define KWin Original
#include "original/core/renderjournal.h"
#undef KWin

using namespace std::chrono_literals;

Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtFatalMsg)

namespace World
{
using KWin::PresentationMode;
using KWin::RectF;

struct
{
    std::chrono::nanoseconds time{0};
    std::chrono::steady_clock::time_point now() const { return std::chrono::steady_clock::time_point(time); }
} theClock;

struct QTimerEvent
{
    int id;
    int timerId() const { return id; }
};
struct QObject
{
    virtual ~QObject() = default;
    virtual void timerEvent(QTimerEvent *) {}
    static void connect(auto &&...) {}
};
struct QBasicTimer
{
    int id = 0, starts = 0;
    std::chrono::milliseconds wait{0};
    int timerId() const { return id; }
    void stop() { id = 0; }
    void start(std::chrono::milliseconds time, Qt::TimerType, QObject *) { id = 3; wait = time; ++starts; }
};
struct PreciseTimer
{
    std::optional<std::chrono::nanoseconds> at;
    int starts = 0;
    void timeout() {}
    bool isActive() const { return at.has_value(); }
    void start(std::chrono::nanoseconds time) { at = time; ++starts; }
    void stop() { at.reset(); }
};

struct Item
{
    const Item *parent = nullptr;
    bool isAncestorOf(const Item *item) const
    {
        while (item && item != this) {
            item = item->parent;
        }
        return item;
    }
};
struct SurfaceItem : Item
{
    std::optional<std::chrono::nanoseconds> estimation;
    std::optional<std::chrono::nanoseconds> recursiveFrameTimeEstimation() const { return estimation; }
};
struct OutputLayer
{
};
struct BackendOutput
{
    QString name() const { return {}; }
};
struct LogicalOutput
{
    RectF geometryF() const { return RectF(0, 0, 100, 100); }
};
struct Window
{
    RectF place;
    SurfaceItem *surface;
    Item *item;
    RectF frameGeometry() const { return place; }
    SurfaceItem *surfaceItem() const { return surface; }
    Item *windowItem() const { return item; }
};
struct Workspace
{
    Window *window = nullptr;
    LogicalOutput *screen = nullptr;
    Window *activeWindow() const { return window; }
    LogicalOutput *findOutput(BackendOutput *) const { return screen; }
} theWorkspace;
static bool hasWorkspace = true, isEnding = false;
static Workspace *workspace() { return hasWorkspace ? &theWorkspace : nullptr; }
struct Application
{
    bool isTerminating() const { return isEnding; }
};
static Application *kwinApp() { static Application app; return &app; }

struct RenderTimeSpan
{
    std::chrono::steady_clock::time_point start, end;
};
struct OutputFrame
{
    std::chrono::steady_clock::time_point targetPageflipTime() const { return {}; }
    std::chrono::nanoseconds refreshDuration() const { return {}; }
    std::chrono::nanoseconds predictedRenderTime() const { return {}; }
};
static QDebug operator<<(QDebug debug, PresentationMode mode) { return debug << int(mode); }

#define SIGNALS \
    static int refreshes = 0, shown = 0; \
    void RenderLoop::refreshRateChanged() { ++refreshes; } \
    void RenderLoop::framePresented(RenderLoop *, std::chrono::nanoseconds, PresentationMode) { ++shown; } \
    void RenderLoop::frameRequested(RenderLoop *) {}

namespace Original
{
using ::Original::RenderJournal;
#include "timing-old.inc"
SIGNALS
}
namespace Ours
{
namespace Facet = KWin::Facet;
#include "timing-new.inc"
SIGNALS
}
}

int main(int argc, char **argv)
{
    using namespace World;
    namespace Original = World::Original;
    const int displays = argc > 1 ? atoi(argv[1]) : 6000;
    long plans = 0, kept = 0, waited = 0, delayed = 0, wrong = 0;
    BackendOutput output;
    LogicalOutput screen;
    OutputLayer layer;
    OutputFrame frame;
    Item window, other;
    SurfaceItem surface;
    surface.parent = &window;
    Window active{RectF(10, 10, 20, 20), &surface, &window};
    for (int display = 0; display < displays; ++display) {
        BackendOutput *const mine = roll(20) ? &output : nullptr;
        Original::RenderLoop before(mine);
        Ours::RenderLoop after(mine);
        auto old = Original::RenderLoopPrivate::get(&before);
        auto now = Ours::RenderLoopPrivate::get(&after);
        const auto both = [&](auto &&act) {
            act(before);
            act(after);
        };
        const int rate = std::array{60000, 59940, 144000, 240000, 30000, 1000}[roll(6)];
        const std::chrono::nanoseconds margin = std::chrono::microseconds(roll(3000));
        const int most = 1 + roll(3);
        both([&](auto &loop) {
            loop.setRefreshRate(rate);
            loop.setPresentationSafetyMargin(margin);
            loop.setMaxPendingFrameCount(most);
        });
        theClock.time = std::chrono::seconds(roll(100000));
        std::chrono::nanoseconds interval(1'000'000'000'000 / rate);
        const double usual = roll(0.1, 1.6);
        int inhibited = 0;
        isEnding = false;
        for (int step = 0; step < 600; ++step) {
            theClock.time += roll(100) ? std::chrono::nanoseconds(int64_t(interval.count() * roll(0.0, roll(2) ? 1.5 : 0.1))) : std::chrono::nanoseconds(5s);
            hasWorkspace = roll(50);
            theWorkspace = {roll(10) ? &active : nullptr, roll(20) ? &screen : nullptr};
            active.place = RectF(roll(10) ? 10 : 100, 10, 20, 20);
            active.surface = roll(20) ? &surface : nullptr;
            surface.estimation = roll(10) ? std::optional<std::chrono::nanoseconds>(roll(5) ? 16ms : 40ms) : std::nullopt;
            const int starts = old->compositeTimer.starts, delays = old->delayedVrrTimer.starts;
            switch (roll(12)) {
            case 0:
                if (roll(5) == 0) {
                    const auto mode = PresentationMode(roll(4));
                    both([&](auto &loop) { loop.setPresentationMode(mode); });
                } else if (roll(20) == 0) {
                    const int rate = 1000 + roll(3) * 60000;
                    interval = std::chrono::nanoseconds(1'000'000'000'000 / rate);
                    both([&](auto &loop) { loop.setRefreshRate(rate); });
                } else if (display % 50 == 0 && roll(100) == 0) {
                    isEnding = true;
                }
                break;
            case 1:
                if (inhibited == 0 ? roll(4) == 0 : roll(3) == 0) {
                    ++inhibited;
                    both([](auto &loop) { loop.inhibit(); });
                } else if (inhibited > 0) {
                    --inhibited;
                    both([](auto &loop) { loop.uninhibit(); });
                }
                break;
            case 2:
            case 3:
            case 4: // The timer is due, and a frame gets drawn, or there is one without a timer.
                if (old->compositeTimer.isActive() || roll(10) == 0) {
                    old->compositeTimer.stop();
                    now->compositeTimer.stop();
                    const bool asks = roll(2);
                    both([&](auto &loop) {
                        loop.prepareNewFrame();
                        if (asks) {
                            loop.scheduleRepaint(&other);
                        }
                        loop.newFramePrepared();
                    });
                }
                break;
            case 5:
            case 6:
            case 7:
                if (old->pendingFrameCount > 0) {
                    if (roll(10) == 0) {
                        old->notifyFrameDropped();
                        now->notifyFrameDropped();
                        break;
                    }
                    const std::chrono::nanoseconds took(int64_t(interval.count() * usual * roll(0.7, roll(20) ? 1.1 : 3.0)));
                    const auto time = roll(5) ? std::optional(RenderTimeSpan{theClock.now() - took, theClock.now()}) : std::nullopt;
                    // A driver that reports a time in the past gets the current one instead.
                    const auto presented = roll(30) ? theClock.time - std::chrono::microseconds(roll(300)) : theClock.time - 3s;
                    old->notifyFrameCompleted(presented, time, PresentationMode::VSync, &frame);
                    now->notifyFrameCompleted(presented, time, PresentationMode::VSync, &frame);
                }
                break;
            case 8: {
                World::QTimerEvent event{roll(3)};
                event.id = event.id ? old->delayedVrrTimer.id : 77;
                both([&](auto &loop) { loop.timerEvent(&event); });
                break;
            }
            default: {
                Item *const item = std::array<Item *, 4>{nullptr, &window, &surface, &other}[roll(4)];
                OutputLayer *const changed = roll(3) ? nullptr : &layer;
                const auto notBefore = theClock.now() + std::chrono::nanoseconds(int64_t(interval.count() * roll(-1.0, roll(4) ? 1.0 : 6.0)));
                const auto wish = roll(3) ? std::nullopt : std::optional(notBefore);
                both([&](auto &loop) { loop.scheduleRepaint(item, changed, wish); });
            }
            }
            plans += old->compositeTimer.starts != starts;
            kept += old->compositeTimer.starts == starts && old->compositeTimer.isActive();
            waited += old->pendingReschedule.has_value();
            delayed += old->delayedVrrTimer.starts != delays;
            const bool same = old->compositeTimer.at == now->compositeTimer.at && old->compositeTimer.starts == now->compositeTimer.starts
                && old->delayedVrrTimer.id == now->delayedVrrTimer.id && old->delayedVrrTimer.starts == now->delayedVrrTimer.starts && old->delayedVrrTimer.wait == now->delayedVrrTimer.wait
                && old->pendingFrameCount == now->loop.pending && old->inhibitCount == now->loop.inhibited && old->preparingNewFrame == now->loop.preparing
                && old->pendingReschedule.has_value() == now->loop.waits && (!now->loop.waits || old->pendingReschedule->time_since_epoch().count() == now->loop.wanted)
                && before.lastPresentationTimestamp() == after.lastPresentationTimestamp() && before.nextPresentationTimestamp() == after.nextPresentationTimestamp()
                && old->lastPresentNotBefore == now->loop.schedule.notBefore && old->wasTripleBuffering == now->loop.schedule.tripleBuffering
                && before.predictedRenderTime() == after.predictedRenderTime() && before.refreshRate() == after.refreshRate() && before.repaintDriver() == after.repaintDriver()
                && Original::refreshes == Ours::refreshes && Original::shown == Ours::shown;
            wrong += !same;
        }
    }
    printf("%ld plans, %ld times one was kept, %ld times waited, %ld times a window alone decided: %ld differ\n", plans, kept, waited, delayed, wrong);

    isEnding = false;
    hasWorkspace = true;
    const auto time = [&](auto &loop) {
        return nanoseconds([&] {
            theClock.time += 1ms;
            loop.scheduleRepaint(&other, nullptr, theClock.now() - 3ms);
        });
    };
    Original::RenderLoop before(&output);
    Ours::RenderLoop after(&output);
    printTimesHeader();
    printTimes("ask for a frame", time(before), time(after));
    return wrong != 0;
}
