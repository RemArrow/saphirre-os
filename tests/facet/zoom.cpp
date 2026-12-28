// The magnifier for the whole screen: KWin's whole effect against ours, without what draws. Somebody zooms with keys,
// the wheel and fingers, moves the pointer and the focus, changes the settings and plugs screens in and out.
//
// Not compared: a zoom that is a tiny bit above 1 while something pushes it. The original then looks for a point so far
// away that the number doesn't fit, and the picture jumps. Ours takes the edge of the screen. Without any screen, the
// original crashes, and with ours the picture stays where it is. How often one step asks for a new frame or for saving the
// zoom doesn't matter, because only the last time counts. The original asks twice if the last step out goes too far.
//
// These things are wrong with the original, and compare.sh repairs them there:
// - An unknown number for how it follows the pointer means that it doesn't, and the pointer leaves the screen.
// - What pushes it moves too little, so that the pointer can stay beyond the edge until it moves again.
// - The focus and the pointer have the time of the day, which goes back at midnight, or when somebody sets the clock.
// - Where somebody types counts only once that has moved. When the zoom begins with a key, it's there now from the start. With
//   a factor below 1, the key for a smaller zoom begins one and ends it at once, which doesn't count.
#include <QtGui>
#include <map>
#include <memory>
#include <optional>

#define KWIN_BUILD_QACCESSIBILITYCLIENT 1
#include "compare.h"
#include "core/rect.h"
#include "core/region.h"
#include "facet/zoom.h"
#include "signals.h"

using namespace std::chrono_literals;

struct Settings
{
    double factor = 1.2, moving = 20, initial = 1;
    uint tracking = 0, delay = 350;
    bool focus = false, caret = false, upscaler = true;
    int modifiers = Qt::MetaModifier;
};
static double speed = 1;

// How far the original's fixed point has to move so that the pointer comes back by so much
static int pushed(int beyond, double zoom)
{
    const double way = beyond / (zoom - 1);
    return zoom > 1 ? int(way < 0 ? std::floor(way) : std::ceil(way)) : 0;
}

namespace KWin
{
namespace Old
{
#include "zoom-world.inc"
#include "zoom-old.inc"
static std::vector<double> facts(const ZoomEffect &z)
{
    return {z.m_zoom, z.m_targetZoom, z.m_sourceZoom, z.m_prevZoom, double(z.m_xTranslation), double(z.m_yTranslation), double(z.m_prevPoint.x()), double(z.m_prevPoint.y()),
            double(z.m_cursorPoint.x()), double(z.m_cursorPoint.y()), double(z.m_xMove), double(z.m_yMove), double(z.m_focusPoint && z.isActive()), z.m_lastPinchProgress};
}
}
namespace New
{
#include "zoom-world.inc"
#include "zoom-new.inc"
static std::vector<double> facts(const ZoomEffect &z)
{
    const Facet::Zoom &s = z.m_state;
    return {s.zoom, s.target, s.source, s.push.zoom, double(s.translation.x()), double(s.translation.y()), double(s.push.fixed.x()), double(s.push.fixed.y()),
            double(s.pointer.x()), double(s.pointer.y()), double(s.push.movement.x()), double(s.push.movement.y()), double(s.focused && z.isActive()), s.pinch};
}
}
}
using namespace KWin;

enum Deed { Frame, Key, Wheel, Pinch, EndPinch, Glide, Pointer, Caret, Focus, Configure, Screens, Damage, Deeds };
static const char *const names[] = {"frame", "key", "wheel", "pinch", "end of pinch", "glide", "pointer", "caret", "focus", "settings", "screens", "damage"};
struct Event
{
    Deed deed;
    int number;
    double progress;
    QPointF place, before;
    int64_t time;
    Settings settings;
    std::vector<Rect> screens;
};

// Both sides have their own types with the same names, so this is there twice as well.
#define SIDE \
    bool ZoomEffect::paintScreen(const RenderTarget &, const RenderViewport &, int, const Region &, LogicalOutput *) { return true; } \
    static void setUp(EffectsHandler &handler, const std::vector<Rect> &screens) \
    { \
        handler.all.clear(); \
        Rect all; \
        for (const Rect &screen : screens) { \
            handler.all.push_back(std::make_unique<LogicalOutput>(screen)); \
            all = all.united(screen); \
        } \
        handler.size = all.size(); \
    } \
    static std::vector<double> happen(ZoomEffect &zoom, const Event &event) \
    { \
        world->time.count = event.time; \
        world->withPointer = event.deed == Wheel || event.deed == Pinch; \
        switch (event.deed) { \
        case Frame: { \
            ScreenPrePaintData data{0, event.number}; \
            zoom.prePaintScreen(data); \
            zoom.postPaintScreen(); \
            break; \
        } \
        case Key: { \
            static const QString keys[] = {"in", "out", "off", "MoveZoomLeft", "MoveZoomRight", "MoveZoomUp", "MoveZoomDown"}; \
            send(world->actions.at(keys[event.number]), &QAction::triggered); \
            break; \
        } \
        case Wheel: \
            if (zoom.m_axisModifiers) { \
                send(effects->axis[event.number], &QAction::triggered); \
            } \
            break; \
        case Pinch: effects->pinches[event.number](event.progress); break; \
        case EndPinch: send(effects->pinched, &QAction::triggered); break; \
        case Glide: \
            if (zoom.m_timeline.now) { \
                send(&zoom.m_timeline, &QTimeLine::frameChanged, 1); \
            } \
            break; \
        case Pointer: \
            effects->pointer = event.place; \
            send(effects, &EffectsHandler::mouseChanged, event.place, event.before); \
            break; \
        case Caret: \
            world->typing = RectF(event.place.x() - 1, event.place.y() - 8, 2, 16); \
            if (world->caret) { \
                send(world->caret, &TextCaretTracker::moved, event.place); \
            } \
            break; \
        case Focus: \
            if (world->focus) { \
                send(world->focus, &FocusTracker::moved, event.place); \
            } \
            break; \
        case Configure: \
            world->settings = event.settings; \
            zoom.reconfigure(Effect::ReconfigureAll); \
            break; \
        case Screens: \
            send(effects, &EffectsHandler::screenRemoved, effects->all[0].get()); \
            setUp(*effects, event.screens); \
            break; \
        case Damage: send(&effects->window, &EffectWindow::windowDamaged); break; \
        case Deeds: break; \
        } \
        auto result = facts(zoom); \
        result.insert(result.end(), {zoom.configuredZoomFactor(), double(zoom.configuredMouseTracking()), double(zoom.configuredFocusDelay()), zoom.configuredMoveFactor(), \
                                     zoom.targetZoom(), double(zoom.isActive()), double(world->caret != nullptr), double(world->focus != nullptr), \
                                     double(effects->listeners(&EffectsHandler::mouseChanged)), double(std::exchange(effects->repaints, 0) > 0), double(effects->frames), double(std::exchange(world->started, 0) > 0), \
                                     double(world->rested), double(zoom.m_timeline.now)}); \
        return result; \
    }
namespace KWin::Old
{
SIDE
}
namespace KWin::New
{
SIDE
}

static std::vector<Rect> screens()
{
    const int wide = roll(2) ? 1920 : 1 + roll(4000), high = roll(2) ? 1080 : 1 + roll(3000);
    std::vector<Rect> result{Rect(0, 0, wide, high)};
    if (roll(2)) {
        result.push_back(roll(2) ? Rect(wide, roll(300), 1280, 1024) : Rect(roll(300), high, 2560, 1440));
    }
    if (roll(6) == 0) {
        result.push_back(Rect(-800, -600, 800, 600));
    }
    return result;
}

static Settings settings()
{
    static const double factors[] = {0.0, -1.0, 0.5, 1.0, 1.001, 100.0, NAN};
    Settings result;
    result.factor = roll(5) ? roll(1.01, 2.5) : factors[roll(7)];
    result.moving = roll(5) ? roll(1.0, 40.0) : factors[roll(7)];
    result.tracking = roll(12) ? roll(5) : std::array{5u, 77u, UINT_MAX}[roll(3)];
    result.delay = roll(9) ? roll(3) * 350 : std::array{1u, uint(INT_MAX), UINT_MAX}[roll(3)];
    result.focus = roll(2);
    result.caret = roll(2);
    result.upscaler = roll(2);
    result.modifiers = roll(3) ? int(Qt::MetaModifier) : 0;
    result.initial = roll(3) ? 1 : roll(0.0, 8.0);
    return result;
}

int main()
{
    qputenv("KWIN_WAYLAND_ZOOM_FORCE_LEGACY_FOCUS_TRACKING", "1");
    constexpr int rounds = 30000, length = 120;
    long done[Deeds] = {}, moved[5] = {}, left = 0;
    for (int round = 0; round < rounds; ++round) {
        Event event{Deeds, 0, 0, {}, {}, roll(86400000), settings(), screens()};
        speed = std::array{0.0, 0.5, 1.0, 2.0}[roll(4)];
        Old::World before{.settings = event.settings};
        New::World after{.settings = event.settings};
        Old::EffectsHandler theirs;
        New::EffectsHandler our;
        Old::setUp(theirs, event.screens);
        New::setUp(our, event.screens);
        Old::world = &before;
        New::world = &after;
        Old::effects = &theirs;
        New::effects = &our;
        {
            Old::ZoomEffect old;
            New::ZoomEffect ours;
            double fingers = 0;
            int direction = 0;
            for (int i = 0; i < length; ++i) {
                if (i > 0) { // At first, only what the constructors have done
                    const QSize size = theirs.size;
                    const auto place = [&] {
                        const QPointF inside(roll(0.0, size.width()), roll(0.0, size.height()));
                        return roll(4) ? inside : roll(2) ? QPointF(roll(2) * size.width(), inside.y()) : QPointF(inside.x(), roll(2) * size.height());
                    };
                    event.deed = roll(2) ? Frame : Deed(1 + roll(Deeds - 1));
                    if ((event.deed == Configure || event.deed == Screens) && roll(8)) {
                        event.deed = Pointer;
                    }
                    event.time += roll(3) ? roll(400) : 0;
                    event.number = event.deed == Frame ? (roll(20) ? roll(40) : 1000) : event.deed == Key ? roll(7) : roll(2);
                    event.before = roll(9) ? theirs.pointer : event.place;
                    event.place = roll(9) ? place() : theirs.pointer;
                    if (event.deed == Pinch) {
                        if (fingers == 0) {
                            direction = roll(2);
                        }
                        fingers += roll(-0.1, 0.4);
                        event.number = direction;
                        event.progress = fingers;
                    } else if (event.deed == EndPinch) {
                        fingers = 0;
                    } else if (event.deed == Configure) {
                        event.settings = settings();
                    } else if (event.deed == Screens) {
                        event.screens = screens();
                    } else if (event.deed == Frame && ours.configuredMouseTracking() == 2) {
                        // What isn't compared, see above
                        const auto far = [&] {
                            Facet::Zoom trial = ours.m_state;
                            const double last = trial.push.zoom;
                            const Rect nowhere;
                            const auto total = New::Effect::animationTime(std::chrono::milliseconds(Facet::facet_zoom_duration(trial)));
                            Facet::facet_zoom_frame(trial, event.number, total.count(), size, &nowhere, 1);
                            return trial.zoom > 1 && ((last - 1) / (trial.zoom - 1) > 100000 || trial.zoom - 1 < 0.00001);
                        };
                        if (far()) {
                            event.number = 100000; // straight to the end
                            if (far()) {
                                ++left;
                                continue;
                            }
                        }
                    }
                    ++done[event.deed];
                }
                const auto a = Old::happen(old, event), b = New::happen(ours, event);
                if (event.deed == Frame && old.m_mouseTracking < 5u) {
                    moved[old.m_mouseTracking] += old.m_xTranslation != 0;
                }
                if (a != b) {
                    if (++differences <= 5) {
                        printf("differs: round %d, step %d, %s %d:", round, i, i ? names[event.deed] : "start", event.number);
                        for (size_t j = 0; j < a.size(); ++j) {
                            if (a[j] != b[j]) {
                                printf(" [%zu] %.17g, ours %.17g", j, a[j], b[j]);
                            }
                        }
                        printf("\n");
                    }
                    break;
                }
            }
        }
        // The last thing they do is save the zoom.
        differences += before.saved != after.saved || before.initial != after.initial || !after.saved;
    }

    Old::World before{.settings = {.initial = 2, .tracking = 2}};
    New::World after{.settings = {.initial = 2, .tracking = 2}};
    Old::EffectsHandler theirs;
    New::EffectsHandler our;
    Old::setUp(theirs, {Rect(0, 0, 1920, 1080)});
    New::setUp(our, {Rect(0, 0, 1920, 1080)});
    Old::world = &before;
    New::world = &after;
    Old::effects = &theirs;
    New::effects = &our;
    Old::ZoomEffect old;
    New::ZoomEffect ours;
    Old::ScreenPrePaintData dataBefore{0, 1000};
    New::ScreenPrePaintData dataAfter{0, 1000};
    printTimesHeader();
    printTimes("one frame, pushed", nanoseconds([&] { old.prePaintScreen(dataBefore); keep(old); }), nanoseconds([&] { ours.prePaintScreen(dataAfter); keep(ours); }));
    before.settings.tracking = after.settings.tracking = 1;
    old.reconfigure(Old::Effect::ReconfigureAll);
    ours.reconfigure(New::Effect::ReconfigureAll);
    printTimes("one frame, centered", nanoseconds([&] { old.prePaintScreen(dataBefore); keep(old); }), nanoseconds([&] { ours.prePaintScreen(dataAfter); keep(ours); }));

    printf("%d people with a magnifier:", rounds);
    for (int i = 0; i < Deeds; ++i) {
        printf(" %s %ld,", names[i], done[i]);
        differences += !done[i];
    }
    for (long times : moved) {
        differences += !times;
    }
    printf(" moved %ld %ld %ld %ld %ld times, %ld left out: %d differ\n", moved[0], moved[1], moved[2], moved[3], moved[4], left, differences);
    return differences != 0;
}
