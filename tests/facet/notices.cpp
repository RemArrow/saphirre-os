// Compares how notifications slide in and out and make way for each other in KWin's original with how they do in ours. The whole
// effect takes part, and the original has its springs with it. The windows and everything else are made up and write down what
// they are told. Where a notification slides to is what notice.cpp compares.
// Ours corrects one mistake, and compare.sh does the same there: while a notification both slid and made way, only where each of
// the two takes it was painted again, and not where both take it together.
#include "opengl.h"
#include "things.h"

#include "core/region.h"
#include "facet/notice.h"

#include <QVariant>
#include <QVector3D>
#include <map>
#include <optional>
#include <unordered_map>
#include <variant>

using namespace std::chrono_literals;

namespace KWin
{
static std::string asText(const RectF &rect) { return contents(&rect, sizeof(rect)); }

struct RenderTarget { };
struct RenderView
{
    std::chrono::milliseconds now;
};
struct AnimationClock
{
    std::optional<std::chrono::milliseconds> last;
    void reset() { last.reset(); }
    std::chrono::milliseconds tick(const RenderView *view) { return view->now - std::exchange(last, view->now).value_or(view->now); }
};
struct LogicalOutput
{
    RectF area;
    RectF geometryF() const { return area; }
};
struct RenderViewport
{
    double scale;
    RectF mapToDeviceCoordinates(const RectF &area) const { return area.scaled(scale); }
};
struct WindowPrePaintData
{
    bool isTransformed = false;
    void setTransformed() { isTransformed = true; }
};
struct WindowPaintData
{
    QVector3D by;
    double opacity = 1;
    WindowPaintData &operator+=(const QPointF &way) { return by += QVector3D(way), *this; }
    void multiplyOpacity(double factor) { opacity *= factor; }
};
enum DataRole { WindowForceBlurRole, WindowAddedGrabRole, WindowClosedGrabRole };

struct EffectWindow : Thing
{
    struct Surface
    {
        RectF area;
        const Surface &input() const { return *this; }
        RectF boundingRect() const { return area; }
    };
    enum Kind { Normal, Notice, Critical, Panel } kind;
    int number;
    RectF frame;
    LogicalOutput *on;
    bool hidden = false;
    std::optional<Surface> layer;
    double shadow = 0;
    std::vector<std::string> *notes = nullptr;

    RectF frameGeometry() const { return frame; }
    RectF expandedGeometry() const { return frame.grownBy(QMarginsF(shadow, shadow, shadow, shadow * 2)); }
    QPointF pos() const { return frame.topLeft(); }
    QSizeF size() const { return frame.size(); }
    LogicalOutput *screen() const { return on; }
    bool isHidden() const { return hidden; }
    bool isDock() const { return kind == Panel; }
    bool isNotification() const { return kind == Notice; }
    bool isCriticalNotification() const { return kind == Critical; }
    const Surface *surface() const { return layer ? &*layer : nullptr; }
    const EffectWindow *window() const { return this; }
    const EffectWindow *windowItem() const { return this; }
    QPointF mapFromLocal(const QPointF &point) const { return point + frame.topLeft(); }
    void setData(int role, const QVariant &value) { note("data", role, value.isValid()); }
    void addLayerRepaint(const RectF &area) { note("repaint", area); }
    void windowFrameGeometryChanged(EffectWindow *window, const RectF &old) { tell(&EffectWindow::windowFrameGeometryChanged, window, old); }

    // The effects go through their windows in any order, so these are written down for each window.
    void note(const char *what, const auto &...values)
    {
        std::vector<std::string> all;
        std::swap(card->log, all);
        told(what, number, values...);
        std::swap(card->log, all);
        notes->insert(notes->end(), all.begin(), all.end());
    }
};
struct ItemEffect
{
    ItemEffect(const EffectWindow *) { }
};
struct EffectWindowDeletedRef
{
    EffectWindowDeletedRef(const EffectWindow *) { }
};

struct Effect : Thing { };
struct EffectsHandler : Thing
{
    QList<EffectWindow *> windows;
    double factor = 1;
    bool isWhole = false;

    double animationTimeFactor() const { return factor; }
    bool hasActiveFullScreenEffect() const { return isWhole; }
    bool animationsSupported() const { return true; }
    QList<EffectWindow *> stackingOrder() const { return windows; }
    void prePaintWindow(RenderView *, EffectWindow *window, WindowPrePaintData &data) { told("before", window->number, data.isTransformed); }
    bool paintWindow(const RenderTarget &, const RenderViewport &, EffectWindow *window, int, const Region &clip, WindowPaintData &data)
    {
        const auto rects = clip.rects();
        told("paint", window->number, contents(rects.data(), rects.size() * sizeof(Rect)), contents(&data.by, sizeof(data.by)), contents(&data.opacity, sizeof(double)));
        return true;
    }
    void postPaintScreen() { }
    void windowAdded(EffectWindow *window) { tell(&EffectsHandler::windowAdded, window); }
    void windowClosed(EffectWindow *window) { tell(&EffectsHandler::windowClosed, window); }
};
static EffectsHandler *effects = nullptr;

namespace Original
{
#include "notices-spring.inc"
#include "notices-old.inc"
}
namespace Ours
{
#include "notices-new.inc"
}

template<typename Effect>
struct Side
{
    Card log;
    EffectsHandler world;
    std::map<int, std::vector<std::string>> notes;
    std::vector<std::unique_ptr<EffectWindow>> all;
    std::unique_ptr<Effect> effect;

    void use() { card = &log, effects = &world; }
    Side() { use(), effect = std::make_unique<Effect>(); }
    ~Side() { use(), effect.reset(); }

    void open(EffectWindow::Kind kind, const RectF &frame, LogicalOutput *screen, double shadow, bool isLayer)
    {
        EffectWindow *const window = all.emplace_back(std::make_unique<EffectWindow>()).get();
        window->number = all.size(), window->kind = kind, window->frame = frame, window->on = screen, window->shadow = shadow;
        window->notes = &notes[window->number];
        if (isLayer) {
            window->layer = EffectWindow::Surface{RectF(5, 5, frame.width() - 10, frame.height() - 10)};
        }
        world.windows << window;
        world.windowAdded(window);
    }
    void move(EffectWindow *window, const RectF &to)
    {
        const RectF old = std::exchange(window->frame, to);
        window->windowFrameGeometryChanged(window, old);
    }
    void frame(std::chrono::milliseconds now, double scale)
    {
        RenderView view{now};
        for (const auto &window : all) {
            WindowPrePaintData before;
            effect->prePaintWindow(&view, window.get(), before);
        }
        for (const auto &window : all) {
            WindowPaintData data;
            effect->paintWindow({}, {scale}, window.get(), 0, Region(Rect(0, 0, 4000, 3000)), data);
        }
        effect->postPaintScreen();
    }
    void write()
    {
        for (auto &[number, lines] : notes) {
            card->log.insert(card->log.end(), lines.begin(), lines.end());
            lines.clear();
        }
        told("active", effect->isActive());
    }
};
}

using namespace KWin;

static double number(double from, double to) { return roll(2) ? std::round(roll(from, to)) : roll(from, to); }

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 20000;
    long events = 0, moving = 0, frames = 0, turned = 0;
    for (int round = 0; round < rounds; ++round) {
        LogicalOutput screens[] = {{RectF(0, 0, 1920, 1080)}, {RectF(1920, 100, 1280.5, 800)}};
        Side<Original::SlidingNotificationsEffect> before;
        Side<Ours::SlidingNotificationsEffect> after;
        const auto both = [&](auto &&work) { before.use(), work(before), before.write(), after.use(), work(after), after.write(); };
        std::chrono::milliseconds now(roll(1000));
        const double scale = roll(2) ? 1 : roll(1.0, 3.0);
        if (roll(3) == 0) {
            both([](auto &side) { side.open(EffectWindow::Panel, RectF(0, 1036, 1920, 44), nullptr, 0, true); });
        }
        for (int step = 5 + roll(100); step > 0; --step, ++events) {
            const unsigned which = dice();
            const int count = before.world.windows.size();
            switch (count ? roll(14) : 0) {
            case 0:
            case 1: {
                // Where Plasma shows them, or anywhere
                LogicalOutput *const screen = &screens[roll(4) == 0];
                const RectF &area = screen->area;
                const double width = roll(30) ? number(100, 500) : 0, height = number(40, 300);
                const QPointF at = roll(3) ? QPointF(area.right() - width - 16, area.bottom() - height - 60 * (which >> 10 & 3)) : QPointF(number(area.left() - 50, area.right()), number(area.top() - 50, area.bottom()));
                const auto kind = which & 7 ? EffectWindow::Notice : EffectWindow::Kind(which >> 3 & 3);
                both([&, shadow = roll(2) ? 0 : roll(30.0)](auto &side) { side.open(kind, RectF(at, QSizeF(width, height)), screen, shadow, which & 0x40000); });
                break;
            }
            case 2:
            case 3:
                turned += before.effect->isActive();
                both([&](auto &side) { side.world.windowClosed(side.world.windows.takeAt(which % count)); });
                break;
            case 4:
            case 5: {
                // Also by nearly nothing, and with another size
                const QPointF by = roll(6) == 0 ? QPointF(roll(2) * 1e-13, 0) : roll(2) ? QPointF(0, number(-300, 300)) : QPointF(number(-300, 300), number(-300, 300));
                const QSizeF more = roll(3) ? QSizeF() : roll(2) ? QSizeF(1e-13, 0) : QSizeF(roll(3), number(0, 50));
                both([&](auto &side) {
                    EffectWindow *const window = side.world.windows[which % count];
                    const QSizeF size = window->size() + (more.isValid() ? more : QSizeF(0, 0));
                    side.move(window, RectF(window->pos() + by, size));
                });
                break;
            }
            case 6:
                both([&](auto &side) {
                    if (which & 1) {
                        side.world.isWhole = which % 5 == 1;
                    } else {
                        side.world.factor = std::array{0.0, 0.1, 0.25, 0.5, 1.0, 1.0, 1.0, 3.0}[which >> 1 & 7];
                    }
                    side.world.windows[which % count]->hidden = which >> 8 & 1;
                });
                break;
            case 7: // KWin tells about each window once, but nothing says so.
                both([&](auto &side) { side.world.windowAdded(side.world.windows[which % count]); });
                break;
            default:
                ++frames, moving += before.effect->isActive();
                now += std::chrono::milliseconds(roll(20) ? roll(20) : roll(600));
                both([&](auto &side) { side.frame(now, scale); });
            }
        }
        // In the end, everything rests.
        both([](auto &side) { side.world.factor = 1; });
        for (int i = 0; i < 10; ++i) {
            now += 200ms;
            both([&](auto &side) { side.frame(now, scale); });
        }
        differences += after.effect->isActive();
        compareLogs("notifications", before.log, after.log);
    }
    printf("%d rounds, %ld events, %ld frames, in %ld of them something moved, %ld closed while something moved\n%d differ\n", rounds, events, frames, moving, turned, differences);

    printTimesHeader();
    Side<Original::SlidingNotificationsEffect> before;
    Side<Ours::SlidingNotificationsEffect> after;
    LogicalOutput screen{RectF(0, 0, 1920, 1080)};
    const auto show = [&](auto &side) {
        side.use();
        side.log.writes = false;
        for (int i = 0; i < 4; ++i) {
            side.open(EffectWindow::Notice, RectF(1500, 100 + 200 * i, 400, 180), &screen, 10, false);
        }
        for (int i = 0; i < 60; ++i) {
            side.frame(std::chrono::milliseconds(i * 10), 1);
        }
        side.effect.reset(), side.world.listeners.clear(), side.world.windows.clear(), side.all.clear(), side.notes.clear();
        side.effect = std::make_unique<std::remove_reference_t<decltype(*side.effect)>>();
    };
    printTimes("60 frames of four", nanoseconds([&] { show(before); }), nanoseconds([&] { show(after); }));
    return differences != 0;
}
