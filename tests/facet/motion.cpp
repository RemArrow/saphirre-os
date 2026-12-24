// Runs animations, shakes the pointer and moves the magnifier with KWin's original code and with ours.
// See tests/facet/compare.sh.
//
// Not compared: a zoom that ends a tiny bit above 1 while something pushes it. The original then looks for a point so far
// away that the number doesn't fit, and the picture jumps. Ours takes the edge of the screen.
#include <QtCore>
#include <memory>

#include "compare.h"

#include "core/rect.h"
#include "effect/timeline.h"
#include "facet/motion.h"
#include "input_event.h"
#include "shakedetector.h"
// Both have the same names, so the original is declared here in a namespace of its own.
#define KWin Original
#include "input_event.h"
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
constexpr int PAINT_SCREEN_TRANSFORMED = 1;
struct ScreenPrePaintData
{
    int mask = 0;
    int view = 0; // here the time that has gone by
};
struct FakeClock
{
    std::chrono::milliseconds tick(int time) const { return std::chrono::milliseconds(time); }
};
struct Output
{
    Rect rect;
    Rect geometry() const { return rect; }
};
struct Effects
{
    QList<Output *> screens;
    QSize size;
    QSize virtualScreenSize() const { return size; }
    // The closest one, as Workspace::outputAt.
    const Output *screenAt(const QPoint &pos) const
    {
        const Output *best = nullptr;
        qint64 least = std::numeric_limits<qint64>::max();
        for (const Output *output : screens) {
            const Rect &geometry = output->rect;
            const qint64 x = std::clamp(pos.x(), geometry.left(), geometry.right() - 1) - pos.x();
            const qint64 y = std::clamp(pos.y(), geometry.top(), geometry.bottom() - 1) - pos.y();
            if (x * x + y * y < least) {
                least = x * x + y * y;
                best = output;
            }
        }
        return best;
    }
    void prePaintScreen(ScreenPrePaintData &) const { }
};
static Effects world, *const effects = &world;

namespace Before
{
#include "zoom.inc"
#include "zoom-old.inc"
}
namespace After
{
#include "zoom.inc"
#include "zoom-new.inc"
}

static std::array<int, 5> zooms()
{
    std::array<int, 5> moved{};
    for (int round = 0; round < 40000; ++round) {
        const int wide = roll(2) ? 1920 : 1 + roll(4000), high = roll(2) ? 1080 : 1 + roll(3000);
        std::vector<std::unique_ptr<Output>> outputs;
        outputs.push_back(std::make_unique<Output>(Rect(0, 0, wide, high)));
        if (roll(2)) {
            outputs.push_back(std::make_unique<Output>(roll(2) ? Rect(wide, roll(300), 1280, 1024) : Rect(roll(300), high, 2560, 1440)));
        }
        world.screens.clear();
        Rect all;
        for (const auto &output : outputs) {
            world.screens << output.get();
            all = all.united(output->rect);
        }
        world.size = all.size();

        Before::ZoomEffect before;
        After::ZoomEffect after;
        const auto each = [&](auto &&work) {
            work(before);
            work(after);
        };
        const int tracking = roll(5);
        const double factor = roll(1.01, 2.0);
        each([&](auto &zoom) {
            zoom.m_mouseTracking = typename std::remove_reference_t<decltype(zoom)>::MouseTrackingType(tracking);
            zoom.m_zoomFactor = factor;
        });
        for (int frame = 0; frame < 60; ++frame) {
            if (roll(10) == 0) {
                const double target = roll(3) ? std::clamp(before.m_targetZoom * roll(0.5, 2.0), 1.01, 100.0) : 1.0;
                each([&](auto &zoom) {
                    zoom.m_sourceZoom = zoom.m_zoom;
                    zoom.m_targetZoom = target;
                });
            }
            const QPoint cursor = roll(4) ? QPoint(roll(all.width() + 1), roll(all.height() + 1)) : QPoint(roll(2) * all.width(), roll(all.height() + 1));
            const bool focus = roll(6) == 0, unknown = roll(10) == 0;
            const QPoint point(roll(all.width() + 1), roll(all.height() + 1));
            const QTime mouse = unknown ? QTime() : QTime(12, 0, 0, roll(1000)), focused(12, 0, 0, roll(1000));
            const int delay = roll(3) * 350;
            each([&](auto &zoom) {
                zoom.m_cursorPoint = cursor;
                zoom.m_lastMouseEvent = mouse;
                zoom.m_lastFocusEvent = focused;
                zoom.m_focusDelay = delay;
                if (focus) {
                    zoom.m_focusPoint = point;
                }
            });
            int time = roll(20) ? roll(40) : 1000;
            if (before.m_zoom != before.m_targetZoom) {
                const double next = Facet::facet_zoom_step(before.m_zoom, before.m_targetZoom, before.m_sourceZoom, time, before.animationTime(std::chrono::milliseconds(int(150 * factor))).count());
                if (next > 1 && (before.m_prevZoom - 1) / (next - 1) > 100000) {
                    time = 1000; // straight to the end
                }
            }
            ScreenPrePaintData dataBefore{0, time}, dataAfter{0, time};
            before.prePaintScreen(dataBefore);
            after.prePaintScreen(dataAfter);
            moved[tracking] += before.m_xTranslation != 0;
            count(before.state() == after.state() && dataBefore.mask == dataAfter.mask, "zoom");
        }
    }
    return moved;
}

int main()
{
    timelines();
    const int shaken = shakes();
    const auto moved = zooms();
    printf("2400000 steps of animations, 2400000 of the pointer (%d shakes), 2400000 of the magnifier (moved %d %d %d %d %d times): %d differ\n\n",
           shaken, moved[0], moved[1], moved[2], moved[3], moved[4], differences);

    printTimesHeader();
    Original::TimeLine lineBefore(1h);
    KWin::TimeLine lineAfter(1h);
    std::chrono::nanoseconds now = 0ns;
    printTimes("one frame of an animation", nanoseconds([&] { lineBefore.advance(now += 7ms, 144000); keep(lineBefore.value()); }),
               nanoseconds([&] { lineAfter.advance(now += 7ms, 144000); keep(lineAfter.value()); }));
    Original::ShakeDetector shakeBefore;
    KWin::ShakeDetector shakeAfter;
    std::chrono::microseconds time = 0us;
    int step = 0;
    const auto place = [&] { ++step; return QPointF((step / 6 % 2 ? step % 6 : 6 - step % 6) * 3, step % 90); };
    printTimes("pointer moved", nanoseconds([&] { Original::PointerMotionEvent event{place(), time += 4ms}; keep(shakeBefore.update(&event)); }),
               nanoseconds([&] { KWin::PointerMotionEvent event{place(), time += 4ms}; keep(shakeAfter.update(&event)); }));
    Output screen{Rect(0, 0, 1920, 1080)};
    world.screens = {&screen};
    world.size = QSize(1920, 1080);
    Before::ZoomEffect zoomBefore;
    After::ZoomEffect zoomAfter;
    zoomBefore.m_zoom = zoomBefore.m_targetZoom = zoomAfter.m_zoom = zoomAfter.m_targetZoom = 2;
    zoomBefore.m_mouseTracking = Before::ZoomEffect::MouseTrackingPush;
    zoomAfter.m_mouseTracking = After::ZoomEffect::MouseTrackingPush;
    ScreenPrePaintData data;
    printTimes("one frame of the magnifier", nanoseconds([&] { zoomBefore.prePaintScreen(data); keep(zoomBefore); }), nanoseconds([&] { zoomAfter.prePaintScreen(data); keep(zoomAfter); }));
    return differences != 0;
}
