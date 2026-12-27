// The slide from one virtual desktop to another: KWin's whole effect against ours, with several screens that slide at the same
// time, fingers that change their mind, and settings that change in between.
//
// KWin uses the setting for going around before it was ever set if a window is on two screens and the first frame of its own one
// hasn't come yet. Nothing is in view then, so nothing depends on it.
#include <QtGui>
#include <cmath>

#include "compare.h"
#include "core/rect.h"
#include "core/region.h"
#include "facet/slide.h"

namespace KWin
{
static std::vector<double> notes;
static int side;
#include "slide-world.inc"
namespace Old
{
#include "slide-old.inc"
}
namespace New
{
#include "slide-new.inc"
}

static double offset() { return roll(4) ? roll(-1.2, 1.2) : roll(3) ? (roll(9) - 4) / 2.0 : roll(-9.0, 9.0); }

static void newDesktops()
{
    world.grid = QPoint(1 + roll(5), 1 + roll(3));
    world.all.clear();
    for (int i = 0, count = std::max(1, world.grid.x() * world.grid.y() - roll(world.grid.x())); i < count; ++i) {
        world.all.push_back(std::make_unique<VirtualDesktop>(QPoint(i % world.grid.x(), i / world.grid.x())));
    }
    world.now = world.all[roll(world.all.size())].get();
}
static VirtualDesktop *anyDesktop() { return world.all[roll(world.all.size())].get(); }
static void newDesktopsOf(EffectWindow &window)
{
    window.desktops.clear();
    for (int i = roll(3); i > 0; --i) {
        window.desktops << anyDesktop();
    }
}
static void newSettings()
{
    static const double factors[] = {1, 1, 0.5, 2, 0, 0.1};
    world.factor = factors[roll(6)];
    world.around = roll(2);
    SlideConfig::across = roll(3) * 20;
    SlideConfig::down = roll(3) * 15;
    SlideConfig::wallpaper = roll(2);
}
static void newWorld()
{
    newDesktops();
    newSettings();
    world.windows.clear();
    world.outputs.clear();
    int x = 0, height = 0;
    for (int i = 0, count = 1 + roll(3); i < count; ++i) {
        const Rect rect(x, roll(200), 800 + roll(2000), 600 + roll(1000));
        x += rect.width();
        height = std::max(height, rect.y() + rect.height());
        world.outputs.push_back(std::make_unique<LogicalOutput>(rect));
    }
    world.size = QSize(x, height);
    for (int i = 0; i < 6; ++i) {
        auto window = std::make_unique<EffectWindow>();
        window->output = world.outputs[roll(world.outputs.size())].get();
        window->wallpaper = roll(4) == 0;
        window->dock = roll(4) == 0;
        newDesktopsOf(*window);
        world.windows.push_back(std::move(window));
    }
}
}
using namespace KWin;

int main()
{
    constexpr int rounds = 20000, length = 200;
    long counts[10] = {}, painted = 0, active = 0, nothing = 0;
    for (int round = 0; round < rounds; ++round) {
        newWorld();
        world.full[0] = world.full[1] = nullptr;
        side = 0;
        auto old = std::make_unique<Old::SlideEffect>();
        side = 1;
        auto ours = std::make_unique<New::SlideEffect>();
        for (int step = 0; step < length; ++step) {
            const int event = roll(100);
            const int kind = event < 5 ? 0 : event < 12 ? 1 : event < 14 ? 2 : event < 16 ? 3 : event < 18 ? 4 : event < 19 ? 5 : event < 20 ? 6 : event < 21 ? 7 : event < 22 ? 8 : 9;
            LogicalOutput *screen = world.outputs[roll(world.outputs.size())].get();
            EffectWindow *window = world.windows[roll(world.windows.size())].get(), *with = roll(3) ? nullptr : window;
            VirtualDesktop *before = world.now;
            const QPointF by(offset(), roll(2) ? 0 : offset());
            const int time = roll(20) ? roll(40) : roll(2000);
            Effect other;
            world.fails = roll(30) ? -1 : roll(6);
            if (kind == 0) {
                world.now = anyDesktop();
            } else if (kind == 5) {
                newSettings();
            } else if (kind == 6) {
                newDesktops();
                for (const auto &window : world.windows) {
                    newDesktopsOf(*window);
                }
            } else if (kind == 7) {
                newDesktopsOf(*window);
            }
            ++counts[kind];
            const auto happen = [&](auto &effect, int which) {
                side = which;
                notes.clear();
                switch (kind) {
                case 0: effect.desktopChanged(before, world.now, with, screen); break;
                case 1: effect.desktopChanging(before, by, with, screen); break;
                case 2: effect.desktopChangingCancelled(); break;
                case 3: effect.windowDeleted(window); break;
                case 4: effect.windowAdded(window); break;
                case 5: effect.reconfigure(Effect::ReconfigureAll); break;
                case 6: effect.finishedSwitching(); break;
                case 8:
                    // Another effect has the screen for a moment.
                    if (!world.full[which]) {
                        world.full[which] = &other;
                        effect.desktopChanged(before, world.now, with, screen);
                        effect.desktopChanging(before, by, with, screen);
                        world.full[which] = nullptr;
                    }
                    break;
                case 9: {
                    ScreenPrePaintData data{.screen = screen, .view = time};
                    effect.prePaintScreen(data);
                    effect.paintScreen({}, {}, 0, {}, screen);
                    for (const auto &window : world.windows) {
                        WindowPaintData data;
                        notes.push_back(effect.paintWindow({}, {}, window.get(), 0, Region(Rect(QPoint(), world.size)), data));
                        notes.insert(notes.end(), {data.x, data.y});
                    }
                    effect.postPaintScreen();
                    break;
                }
                default: break;
                }
                notes.push_back(effect.isActive());
                return notes;
            };
            const auto a = happen(*old, 0), b = happen(*ours, 1);
            active += a.back() != 0;
            painted += std::ranges::count(a, 7);
            nothing += kind == 9 && std::ranges::count(a, 7) < 6;
            bool same = a.size() == b.size() && !memcmp(a.data(), b.data(), a.size() * sizeof(double));
            for (const auto &window : world.windows) {
                same = same && window->marks[0] == window->marks[1];
            }
            if (!same) {
                if (++differences <= 5) {
                    printf("differs: round %d, step %d, event %d:", round, step, kind);
                    for (size_t i = 0; i < std::max(a.size(), b.size()); ++i) {
                        printf(" %.17g|%.17g", i < a.size() ? a[i] : -99, i < b.size() ? b[i] : -99);
                    }
                    printf("\n");
                }
                break;
            }
        }
        side = 0;
        old.reset();
        side = 1;
        ours.reset();
        for (const auto &window : world.windows) {
            differences += !(window->marks[0] == window->marks[1]);
        }
    }

    newWorld();
    Old::SlideEffect old;
    New::SlideEffect ours;
    LogicalOutput *screen = world.outputs[0].get();
    const auto frame = [&](auto &effect, int which) {
        side = which;
        effect.desktopChanging(world.now, QPointF(0.3, 0), nullptr, screen);
        return nanoseconds([&] {
            notes.clear();
            ScreenPrePaintData data{.screen = screen, .view = 5};
            effect.prePaintScreen(data);
            for (const auto &window : world.windows) {
                WindowPaintData data;
                keep(effect.paintWindow({}, {}, window.get(), 0, Region(Rect(QPoint(), world.size)), data));
            }
            effect.postPaintScreen();
        });
    };
    printTimesHeader();
    printTimes("a frame with six windows", frame(old, 0), frame(ours, 1));
    printf("%d desktops, %d events each: to another desktop %ld, by fingers %ld, let go %ld, settings %ld, new desktops %ld, frames %ld, active after %ld, windows painted %ld, frames without some %ld: %d differ\n", rounds, length, counts[0], counts[1], counts[2],
           counts[5], counts[6], counts[9], active, painted, nothing, differences);
    return differences != 0 || !active || !painted || !nothing;
}
