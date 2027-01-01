// Compares how KWin's original effects for windows that step back do that with how ours do: dimming inactive windows, pointing
// out some and making the others faint, small pictures in the corner, and turning black with the screens. So do the rings
// around fingers and where the glow at an edge of the screen goes. Nearly all of these effects takes part. What is around them
// is made up and writes down what it is told.
// Ours corrects one mistake, and compare.sh does the same there: the space between the small pictures pushed the upper ones off
// the screen.
// Not compared: small pictures of windows that all have no size at all. The original divides by zero there and makes an int of
// the result, which can be anything. Here every window is at least half a pixel wide.
#include "opengl.h"
#include "things.h"

#include "facet/aside.h"
#include "facet/pointer.h"

#include <QMap>
#include <QKeySequence>
#include <QPainter>
#include <QUuid>
#include <QVector2D>

Q_LOGGING_CATEGORY(KWIN_HIGHLIGHTWINDOW, "highlight")

namespace KWin
{
using namespace std::chrono_literals;

// The order in a real one comes from addresses, which are different on both sides. Here the older window is always first.
template<typename Key, typename T> using QHash = QMap<Key, T>;

struct Region
{
    std::vector<Rect> all;
    Region() = default;
    Region(const Rect &rect) : all{rect} { }
    Region &operator+=(const Region &other) { return all.insert(all.end(), other.all.begin(), other.all.end()), *this; }
    bool intersects(const Rect &rect) const { return std::ranges::any_of(all, [&](const Rect &one) { return one.intersects(rect); }); }
};
static std::string asText(const Rect &rect) { return contents(&rect, sizeof(rect)); }

struct EffectWindow;
struct EffectWindowGroup
{
    QList<EffectWindow *> all;
    QList<EffectWindow *> members() const { return all; }
};
struct LogicalOutput { };
struct QAction;
struct EffectWindow : Thing
{
    int number = 0;
    unsigned kind = 0; // what it is, one bit for each
    EffectWindowGroup *together = nullptr;
    QSizeF extent;
    LogicalOutput *where = nullptr;
    QUuid id;

    bool is(int bit) const { return kind >> bit & 1; }
    const EffectWindowGroup *group() const { return together; }
    bool isDock() const { return is(0); }
    bool isDesktop() const { return is(1); }
    bool keepAbove() const { return is(2); }
    bool isFullScreen() const { return is(3); }
    bool isPopupWindow() const { return is(4); }
    bool isInputMethod() const { return is(5); }
    bool isX11Client() const { return is(6); }
    bool isManaged() const { return is(7); }
    bool isNormalWindow() const { return is(8); }
    bool isDialog() const { return is(9); }
    bool isUtility() const { return is(10); }
    bool isMinimized() const { return is(11); }
    bool isOnCurrentDesktop() const { return is(12); }
    bool isVisible() const { return is(13); }
    bool isDeleted() const { return is(14); }
    qreal width() const { return extent.width(); }
    qreal height() const { return extent.height(); }
    QSizeF size() const { return extent; }
    LogicalOutput *screen() const { return where; }
    QUuid internalId() const { return id; }
    void addRepaintFull() { told("repaint", number); }
    void windowKeepAboveChanged(EffectWindow *w) { tell(&EffectWindow::windowKeepAboveChanged, w); }
    void windowFullScreenChanged(EffectWindow *w) { tell(&EffectWindow::windowFullScreenChanged, w); }
    void windowFrameGeometryChanged(EffectWindow *w, const RectF &old) { tell(&EffectWindow::windowFrameGeometryChanged, w, old); }
    void windowDamaged(EffectWindow *w) { tell(&EffectWindow::windowDamaged, w); }
};

struct RenderView { };
struct RenderTarget { };
struct RenderViewport
{
    double scale() const { return 1.5; }
    int projectionMatrix() const { return 0; }
    Rect mapToDeviceCoordinatesAligned(const Rect &rect) const { return rect; }
};
struct WindowPaintData
{
    qreal alpha = 0.75, light = 0.5, color = 0.875;
    QRectF place;
    qreal opacity() const { return alpha; }
    void setOpacity(qreal opacity) { alpha = opacity; }
    void multiplyOpacity(qreal factor) { alpha *= factor; }
    void multiplyBrightness(qreal factor) { light *= factor; }
    void multiplySaturation(qreal factor) { color *= factor; }
};
struct WindowPrePaintData
{
    bool shines = false;
    void setTranslucent() { shines = true; }
};
struct ScreenPrePaintData
{
    LogicalOutput *screen;
    const RenderView *view = nullptr;
};
enum { PAINT_WINDOW_OPAQUE = 1, PAINT_WINDOW_TRANSLUCENT = 2, PAINT_WINDOW_TRANSFORMED = 4, MaximizeArea = 1 };
enum ElectricBorder { ElectricTop, ElectricTopRight, ElectricRight, ElectricBottomRight, ElectricBottom, ElectricBottomLeft, ElectricLeft, ElectricTopLeft };

// The real one has a comparison of its own.
struct TimeLine
{
    enum Direction { Forward, Backward };
    int now = 0, all = 1000;
    Direction direction = Forward;
    QEasingCurve curve;
    void setDuration(std::chrono::milliseconds time) { all = time.count(), now = std::min(now, all); }
    void setDirection(Direction to)
    {
        if (std::exchange(direction, to) != to) {
            now = all - now;
        }
    }
    void setEasingCurve(QEasingCurve::Type type) { curve = type; }
    void advance(const RenderView *);
    bool done() const { return now >= all; }
    void reset() { now = 0; }
    qreal value() const { return curve.valueForProgress(all ? direction == Forward ? double(now) / all : 1 - double(now) / all : 1); }
};

struct AnimationClock
{
    std::chrono::milliseconds tick(const RenderView *);
    void reset() { told("clock"); }
};

struct Workspace : Thing
{
    enum class DpmsState { On, AboutToTurnOff, TurningOff, Off };
    DpmsState state = DpmsState::On;
    DpmsState dpmsState() const { return state; }
    void dpmsStateChanged(std::chrono::milliseconds time) { tell(&Workspace::dpmsStateChanged, time); }
};

struct Effect : Thing
{
    enum ReconfigureFlags { ReconfigureAll };
    enum Feature { Nothing, HighlightWindows };
    static std::chrono::milliseconds animationTime(std::chrono::milliseconds time);
    static void setPositionTransformations(WindowPaintData &data, Rect &region, EffectWindow *window, const Rect &rect, Qt::AspectRatioMode mode)
    {
        told("place", window->number, rect, mode);
        region = rect;
    }
};
struct FPx2
{
    float a, b;
    FPx2(float a, float b) : a(a), b(b) { }
};
struct AnimationEffect : Effect
{
    enum Attribute { Opacity };
    quint64 last = 0;
    quint64 begin(const char *what, EffectWindow *w, std::chrono::milliseconds time, const FPx2 &to, const QEasingCurve &curve, const FPx2 &from)
    {
        told(what, w->number, time.count(), to.a, to.b, curve.type(), from.a, from.b);
        return ++last;
    }
    quint64 animate(EffectWindow *w, Attribute, uint, std::chrono::milliseconds time, const FPx2 &to, const QEasingCurve &curve, int, const FPx2 &from, bool, bool) { return begin("animate", w, time, to, curve, from); }
    quint64 set(EffectWindow *w, Attribute, uint, std::chrono::milliseconds time, const FPx2 &to, const QEasingCurve &curve, int, const FPx2 &from, bool, bool) { return begin("set", w, time, to, curve, from); }
    bool retarget(quint64 id, const FPx2 &to, std::chrono::milliseconds time) { return told("retarget", id, to.a, to.b, time.count()), true; }
    bool complete(quint64 id) { return told("complete", id), true; }
    bool cancel(quint64 id) { return told("cancel", id), true; }
};

struct Settings
{
    int strength = 25, maxWidth = 200, spacing = 10, opacity = 50;
    bool panels = false, desktop = false, above = false, group = true, fullScreen = true;
};
struct EffectsHandler : Thing
{
    Settings settings;
    Workspace workspace;
    int step = 0, speed = 1;
    const std::unique_ptr<EffectWindow[]> room = std::make_unique<EffectWindow[]>(80);
    int opened = 0;
    QList<EffectWindow *> windows;
    EffectWindowGroup groups[2];
    LogicalOutput outputs[2];
    EffectWindow *active = nullptr;
    Effect *whole = nullptr;
    RectF area;
    QAction *toggle = nullptr;

    void windowActivated(EffectWindow *w) { tell(&EffectsHandler::windowActivated, w); }
    void windowAdded(EffectWindow *w) { tell(&EffectsHandler::windowAdded, w); }
    void windowClosed(EffectWindow *w) { tell(&EffectsHandler::windowClosed, w); }
    void windowDeleted(EffectWindow *w) { tell(&EffectsHandler::windowDeleted, w); }
    void activeFullScreenEffectChanged() { tell(&EffectsHandler::activeFullScreenEffectChanged); }
    void screenLockingChanged() { tell(&EffectsHandler::screenLockingChanged); }
    void screenRemoved(LogicalOutput *output) { tell(&EffectsHandler::screenRemoved, output); }

    int config() const { return 0; }
    bool isScreenLocked() const { return false; }
    Effect *activeFullScreenEffect() const { return whole; }
    EffectWindow *activeWindow() const { return active; }
    QList<LogicalOutput *> screens() { return {&outputs[0], &outputs[1]}; }
    LogicalOutput *findScreen(int number) { return number >= 0 && number < 2 ? &outputs[number] : nullptr; }
    LogicalOutput *activeScreen() { return &outputs[0]; }
    RectF clientArea(int, LogicalOutput *) const { return area; }
    QList<EffectWindow *> stackingOrder() const { return windows; }
    EffectWindow *findWindow(const QUuid &id) const
    {
        const auto found = std::ranges::find(windows, id, &EffectWindow::id);
        return found == windows.end() ? nullptr : *found;
    }
    EffectWindow *findWindow(long id) const { return id > 0 && id <= windows.size() ? windows[id - 1] : nullptr; }
    bool isOpenGLCompositing() const { return true; }
    void addRepaintFull() { told("repaint all"); }
    void addRepaint(const Rect &rect) { told("repaint", rect); }
    void prePaintScreen(ScreenPrePaintData &) { }
    void postPaintScreen() { }
    void prePaintWindow(RenderView *, EffectWindow *, WindowPrePaintData &data) { told("shines", data.shines); }
    std::function<void()> paintWindows; // which the effects after this one do
    bool paintScreen(const RenderTarget &, const RenderViewport &, int, const Region &, LogicalOutput *) { return paintWindows ? (paintWindows(), true) : true; }
    bool paintWindow(const RenderTarget &, const RenderViewport &, EffectWindow *w, int, const Region &, WindowPaintData &data)
    {
        told("paint", w->number, contents(&data.alpha, 24));
        return true;
    }
    bool drawWindow(const RenderTarget &, const RenderViewport &, EffectWindow *w, int mask, const Region &, WindowPaintData &data)
    {
        told("draw", w->number, mask, contents(&data.alpha, 24));
        return true;
    }
};
static EffectsHandler *effects = nullptr;
static Workspace *workspace() { return &effects->workspace; }
void TimeLine::advance(const RenderView *) { now = std::min(all, now + effects->step); }
std::chrono::milliseconds AnimationClock::tick(const RenderView *) { return std::chrono::milliseconds(effects->step); }
std::chrono::milliseconds Effect::animationTime(std::chrono::milliseconds time) { return time * effects->speed; }

struct QAction : Thing
{
    using Thing::Thing;
    void setText(const QString &) { }
    void triggered() { tell(&QAction::triggered); }
};
struct KGlobalAccel
{
    static KGlobalAccel *self() { return nullptr; }
    void setGlobalShortcut(QAction *action, const QKeySequence &) { effects->toggle = action; }
};
struct QDBusConnection
{
    enum { ExportScriptableContents };
    static QDBusConnection sessionBus() { return {}; }
    void registerObject(const QString &, const QString &, Effect *, int) { }
    void registerService(const QString &) { }
    void unregisterService(const QString &) { }
};
static QString i18n(const char *) { return {}; }

struct Config
{
    static void instance(int) { }
    void read() { }
    static int strength() { return effects->settings.strength; }
    static bool dimPanels() { return effects->settings.panels; }
    static bool dimDesktop() { return effects->settings.desktop; }
    static bool dimKeepAbove() { return effects->settings.above; }
    static bool dimByGroup() { return effects->settings.group; }
    static bool dimFullScreen() { return effects->settings.fullScreen; }
    static int maxWidth() { return effects->settings.maxWidth; }
    static int spacing() { return effects->settings.spacing; }
    static int opacity() { return effects->settings.opacity; }
    static int screen() { return -1; }
};
struct DimInactiveConfig : Config
{
    static DimInactiveConfig *self()
    {
        static DimInactiveConfig config;
        return &config;
    }
};
struct ThumbnailAsideConfig : Config
{
    static ThumbnailAsideConfig *self()
    {
        static ThumbnailAsideConfig config;
        return &config;
    }
};
struct KscreenConfig : Config
{
    static KscreenConfig *self()
    {
        static KscreenConfig config;
        return &config;
    }
};

// Pictures and a painter that only know sizes, for the glow
struct Glow
{
    std::map<QString, QSize> sizes;
    bool stretches = false;
    bool hasElement(const QString &) const { return stretches; }
    struct Picture
    {
        QString name;
        QSize extent;
        QSize size() const { return extent; }
        int width() const { return extent.width(); }
        int height() const { return extent.height(); }
    };
    Picture pixmap(const QString &name) const { return {name, sizes.at(name)}; }
};
static Glow glowNow;
struct Painter
{
    void drawPixmap(const QPoint &to, const Glow::Picture &what) { told("picture", what.name.toStdString(), to.x(), to.y()); }
    void drawPixmap(const Rect &to, const Glow::Picture &what) { told("stretched", what.name.toStdString(), to); }
    void drawTiledPixmap(const Rect &to, const Glow::Picture &what) { told("tiles", what.name.toStdString(), to); }
};
// What the graphics card gets, for the rings
struct GLShader
{
    enum class ColorUniform { Color };
    GLShader *getBoundShader() { return this; }
    void setUniform(ColorUniform, const QColor &color) { told("color", color.rgba(), color.alphaF()); }
};
struct ShaderManager
{
    static GLShader *instance()
    {
        static GLShader shader;
        return &shader;
    }
};
struct GLVertexBuffer
{
    static GLVertexBuffer *streamingBuffer()
    {
        static GLVertexBuffer all;
        return &all;
    }
    void reset() { }
    void setVertices(const auto &all) { told("ring", std::size(all), contents(std::data(all), std::size(all) * sizeof(QVector2D))); }
    void render(int mode) { told("draw ring", mode); }
};

namespace Original
{
#include "aside-old.inc"
}
namespace Ours
{
#include "aside-new.inc"
}

template<typename Dim, typename Highlight, typename Aside, typename Screens, typename Rings>
struct Side
{
    Card log;
    EffectsHandler world;
    std::unique_ptr<Dim> dim;
    std::unique_ptr<Highlight> highlight;
    std::unique_ptr<Aside> aside;
    std::unique_ptr<Screens> dark;
    std::unique_ptr<Rings> rings;

    void use() { card = &log, effects = &world; }
    Side(const Settings &settings, const RectF &area)
    {
        use();
        world.settings = settings, world.area = area;
        dim = std::make_unique<Dim>(), highlight = std::make_unique<Highlight>(), aside = std::make_unique<Aside>(), dark = std::make_unique<Screens>(), rings = std::make_unique<Rings>();
    }
    ~Side() { use(), dim.reset(), highlight.reset(), aside.reset(), dark.reset(), rings.reset(); }
    void open(unsigned kind, int group, const QSizeF &size, int screen)
    {
        EffectWindow *const window = &world.room[world.opened++];
        window->number = world.opened, window->kind = kind, window->extent = size, window->id = QUuid(world.opened, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
        window->where = screen < 2 ? &world.outputs[screen] : nullptr;
        if (group < 2) {
            window->together = &world.groups[group];
            window->together->all << window;
        }
        world.windows << window;
        world.windowAdded(window);
    }
    void close(size_t which)
    {
        EffectWindow *const window = world.windows[which];
        if (window->together) {
            window->together->all.removeOne(window);
            window->together = nullptr;
        }
        window->kind |= 1 << 14;
        world.windowClosed(window);
        if (world.active == window) {
            world.active = nullptr;
        }
    }
    void forget(size_t which)
    {
        world.windowDeleted(world.windows[which]);
        world.windows.removeAt(which);
    }
    void frame()
    {
        RenderView view;
        for (LogicalOutput &output : world.outputs) {
            ScreenPrePaintData screen{&output, &view};
            dim->prePaintScreen(screen), dark->prePaintScreen(screen), rings->prePaintScreen(screen);
            world.paintWindows = [this] {
                for (EffectWindow *const window : std::as_const(world.windows)) {
                    WindowPaintData data;
                    aside->paintWindow({}, {}, window, 0, Rect(0, 0, 4000, window->number * 300), data);
                }
            };
            aside->paintScreen({}, {}, 0, {}, &output);
            world.paintWindows = nullptr;
            rings->paintScreen({}, {}, 0, {}, &output);
            for (EffectWindow *const window : std::as_const(world.windows)) {
                WindowPrePaintData before;
                dark->prePaintWindow(&view, window, before);
                WindowPaintData ofDim, ofDark;
                dim->paintWindow({}, {}, window, 0, {}, ofDim);
                dark->paintWindow({}, {}, window, 0, {}, ofDark);
            }
            dim->postPaintScreen(), dark->postPaintScreen(), rings->postPaintScreen();
        }
        told("active", dim->isActive(), aside->isActive(), dark->isActive(), rings->isActive(), dim->dimStrength(), dim->dimPanels(), dim->dimDesktop(), dim->dimKeepAbove(), dim->dimByGroup(), dim->dimFullScreen());
    }
};

}

using namespace KWin;
using Before = Side<Original::DimInactiveEffect, Original::HighlightWindowEffect, Original::ThumbnailAsideEffect, Original::KscreenEffect, Original::TouchPointsEffect>;
using After = Side<Ours::DimInactiveEffect, Ours::HighlightWindowEffect, Ours::ThumbnailAsideEffect, Ours::KscreenEffect, Ours::TouchPointsEffect>;

static Settings randomSettings()
{
    return {roll(120) - 5, roll(10) ? 50 + roll(400) : roll(3), roll(40) - 5, roll(101), bool(roll(2)), bool(roll(2)), bool(roll(2)), bool(roll(3)), bool(roll(2))};
}
static double size() { return roll(20) == 0 ? 0 : roll(2) ? roll(2000) : roll(0.0, 3000.0); }

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 5000;
    listen();
    long events = 0, lines = 0, faint = 0, small = 0, rings = 0;
    for (int round = 0; round < rounds; ++round) {
        const Settings settings = randomSettings();
        const RectF area(roll(100), roll(100), 500 + roll(3000), 300 + roll(2000));
        Before before(settings, area);
        After after(settings, area);
        const auto both = [&](auto &&work) { before.use(), work(before), after.use(), work(after); };
        for (int step = 10 + roll(50); step > 0; --step, ++events) {
            const unsigned which = dice(), kind = roll(3) ? 0x3100 | 1 << roll(14) : dice() & 0x3fff;
            const QSizeF extent(std::max(size(), 0.5), size());
            const size_t count = before.world.windows.size();
            switch (count < 2 ? 0 : roll(13)) {
            case 0:
                if (count < 12) {
                    both([&](auto &side) { side.open(kind, which % 3, extent, (which >> 8) % 3); });
                }
                break;
            case 1:
                both([&](auto &side) {
                    if (!side.world.windows[which % count]->isDeleted()) {
                        side.close(which % count);
                    } else {
                        side.forget(which % count);
                    }
                });
                break;
            case 2:
            case 3:
                both([&](auto &side) {
                    EffectWindow *const window = side.world.windows[which % count];
                    side.world.active = which & 0x700 && !window->isDeleted() ? window : nullptr;
                    side.world.windowActivated(side.world.active);
                });
                break;
            case 4:
                both([&](auto &side) {
                    side.world.whole = which & 1 ? side.dim.get() : nullptr;
                    side.world.activeFullScreenEffectChanged();
                });
                break;
            case 5:
                both([&](auto &side) {
                    EffectWindow *const window = side.world.windows[which % count];
                    window->kind = kind | (window->kind & 1 << 14);
                    if (which & 0x100) {
                        window->windowKeepAboveChanged(window);
                    }
                    if (which & 0x200) {
                        window->windowFullScreenChanged(window);
                    }
                });
                break;
            case 6:
                both([&, next = randomSettings()](auto &side) {
                    side.world.settings = next, side.world.speed = which % 3;
                    side.dim->reconfigure(Effect::ReconfigureAll), side.highlight->reconfigure(Effect::ReconfigureAll), side.aside->reconfigure(Effect::ReconfigureAll);
                });
                break;
            case 7:
            case 8:
                both([&](auto &side) {
                    if (which % 5 == 0) {
                        side.highlight->highlightWindows({QString::number(which >> 8 & 7), side.world.windows[(which >> 11) % count]->id.toString(), QStringLiteral("?")});
                        return;
                    }
                    QList<EffectWindow *> all;
                    for (size_t i = 0; i < count; ++i) {
                        if (which >> i & 0x10) {
                            all << side.world.windows[i];
                        }
                    }
                    told("did", side.highlight->perform(which & 0x2000000 ? Effect::HighlightWindows : Effect::Nothing, {QVariant::fromValue(all)}));
                });
                break;
            case 9:
                both([&](auto &side) { side.world.toggle->triggered(); });
                break;
            case 10:
                both([&](auto &side) {
                    EffectWindow *const window = side.world.windows[which % count];
                    const RectF old(QPointF(), window->extent);
                    window->extent = which & 0x100 ? extent : window->extent;
                    window->windowFrameGeometryChanged(window, old), window->windowDamaged(window);
                });
                break;
            case 11:
                both([&](auto &side) {
                    side.world.workspace.state = Workspace::DpmsState(which & 3);
                    side.world.workspace.dpmsStateChanged(std::chrono::milliseconds(which >> 8 & 0xff));
                    if (which % 11 == 0) {
                        side.world.screenRemoved(&side.world.outputs[which >> 4 & 1]);
                    }
                });
                break;
            case 12:
                both([&, at = QPointF(roll(-10.0, 3000.0), roll(-10.0, 3000.0))](auto &side) {
                    const int finger = which % 3;
                    side.rings->touchDown(finger, at, 0us), side.rings->touchMotion(finger, at * 0.5, 0us);
                    if (which & 0x100) {
                        side.rings->touchUp(finger, 0us);
                    }
                });
            }
            const int time = roll(150);
            both([&](auto &side) { side.world.step = time, side.frame(); });
        }
        static const char *const names[] = {"bottomleft", "bottomright", "bottom", "topleft", "topright", "top", "right", "left"};
        for (const char *name : names) {
            glowNow.sizes[QString::fromLatin1(name)] = QSize(roll(100), roll(100));
        }
        glowNow.stretches = roll(2);
        const QSize glow(roll(3000), roll(3000));
        for (int border = 0; border < 8; ++border) {
            before.use(), Original::edgeGlow(ElectricBorder(border), glow), after.use(), Ours::edgeGlow(ElectricBorder(border), glow);
        }
        compareLogs("aside", before.log, after.log);
        lines += before.log.log.size();
        for (const std::string &line : before.log.log) {
            faint += line.starts_with("set") || line.starts_with("retarget"), small += line.starts_with("place"), rings += line.starts_with("ring");
        }
    }
    printf("%d rounds, %ld events, %ld lines about them, %ld windows shown or made faint, %ld small pictures, %ld rings\n%d differ\n", rounds, events, lines, faint, small, rings, differences);

    printTimesHeader();
    Before before(Settings(), RectF(0, 0, 1920, 1080));
    After after(Settings(), RectF(0, 0, 1920, 1080));
    const auto fill = [](auto &side) {
        side.use();
        for (int i = 0; i < 10; ++i) {
            side.open(0x3100, i % 3, QSizeF(800, 600), 0);
        }
        side.log.writes = false;
        side.world.active = side.world.windows[0];
        side.world.windowActivated(side.world.active);
        side.world.toggle->triggered();
    };
    fill(before), fill(after);
    const auto draw = [](auto &side) { side.use(), side.world.step = 1, side.frame(); };
    printTimes("a frame with 10 windows", nanoseconds([&] { draw(before); }), nanoseconds([&] { draw(after); }));
    return differences != 0;
}
