// Blurring what is behind a window, turning the screen, the frame counter and Window View's gesture: KWin's lines, with
// stand-ins for OpenGL and the windows, against what the effects do now. Also which view of a quick effect is next to another
// one. KWin crashes there if no view is active, and ours says that there is none.
#include <QtGui>
#include <deque>
#include <map>
#include <memory>
#include <optional>
#include "compare.h"
#include "core/region.h"
#include "facet/screen.h"

enum ElectricBorder { ElectricTop, ElectricTopRight, ElectricRight, ElectricBottomRight, ElectricBottom, ElectricBottomLeft, ElectricLeft, ElectricTopLeft };
static double activated;
static void partialActivate(double by) { activated = by; }

namespace KWin
{
struct GLVertex2D
{
    QVector2D position, texcoord;
    bool operator==(const GLVertex2D &) const = default;
};
struct GLVertexBuffer
{
    std::vector<GLVertex2D> vertices;
    static constexpr int GLVertex2DLayout[1] = {};
    static GLVertexBuffer *streamingBuffer()
    {
        static GLVertexBuffer buffer;
        return &buffer;
    }
    void reset() { vertices.clear(); }
    void setAttribLayout(auto &&...) { }
    template<typename T>
    std::optional<std::span<T>> map(size_t count)
    {
        vertices.resize(count);
        return vertices;
    }
    void unmap() { }
};
struct OutputTransform
{
    int m_kind;
    int kind() const { return m_kind; }
};
struct Viewport
{
    double m_scale;
    QPoint corner, offset;
    double scale() const { return m_scale; }
    RectF mapToDeviceCoordinates(const RectF &rect) const { return rect.translated(-corner).scaled(m_scale).translated(offset); }
};
enum { WindowForceBlurRole, PAINT_WINDOW_TRANSFORMED = 1 << 2 };
struct EffectWindow
{
    RectF frame;
    RegionF behind;
    bool desktop, forced;
    QPointF pos() const { return frame.topLeft(); }
    RectF frameGeometry() const { return frame; }
    double opacity() const { return 1; }
    bool isDesktop() const { return desktop; }
    QVariant data(int) const { return forced ? QVariant(true) : QVariant(); }
};
struct WindowPaintData
{
    QPointF scale, by;
    double xScale() const { return scale.x(); }
    double yScale() const { return scale.y(); }
    double xTranslation() const { return by.x(); }
    double yTranslation() const { return by.y(); }
    double opacity() const { return 1; }
};
static struct
{
    bool fullscreen;
    void *activeFullScreenEffect() const { return fullscreen ? (void *)this : nullptr; }
} everything, *effects = &everything;
struct BlurConfig
{
    static inline int strength, noise, color;
    static int blurStrength() { return strength; }
    static int noiseStrength() { return noise; }
    static int saturation() { return color; }
};

#define BLUR \
    struct BlurEffect \
    { \
        struct OffsetStruct { float minOffset, maxOffset; int expandSize; }; \
        struct BlurValuesStruct { int iteration; float offset; }; \
        QList<OffsetStruct> blurOffsets; \
        QList<BlurValuesStruct> blurStrengthValues; \
        size_t m_iterationCount; \
        int m_offset, m_expandSize, m_noiseStrength; \
        QMatrix4x4 m_colorMatrix; \
        RectF box; \
        void initBlurStrengthValues(); \
        void reconfigure(); \
        RegionF blurRegion(const EffectWindow *w) const { return w->behind; } \
        bool shouldBlur(const EffectWindow *, int, const WindowPaintData &) const; \
        void blur(const Viewport &, const EffectWindow *, const Region &, const WindowPaintData &); \
    };
struct QuickSceneView
{
    Rect place;
    Rect geometry() const { return place; }
};
struct QuickSceneEffect
{
    struct Private
    {
        std::map<int, std::unique_ptr<QuickSceneView>> views;
    };
    std::unique_ptr<Private> d = std::make_unique<Private>();
    QuickSceneView *active = nullptr;
    QuickSceneView *activeView() const { return active; }
};
#define VIEWS \
    struct QuickSceneEffect : KWin::QuickSceneEffect \
    { \
        KWin::QuickSceneView *getView(Qt::Edge edge); \
    };
namespace Old
{
VIEWS
#include "views-old.inc"
BLUR
#include "blur-old.inc"
#include "rotate-old.inc"
}
namespace New
{
VIEWS
#include "views-new.inc"
BLUR
#include "blur-new.inc"
#include "rotate-new.inc"
}
}

using namespace KWin;
static void check(bool same, const char *what)
{
    if (!same && ++differences <= 8) {
        printf("differs: %s\n", what);
    }
}
static double number(double from, double to) { return roll(2) ? roll(from, to) : std::round(roll(from, to)); }
static RectF rect(double size) { return RectF(number(-size, size), number(-size, size), number(0, size), number(0, size)); }

int main()
{
    Old::BlurEffect old;
    New::BlurEffect ours;
    for (int strength = 1; strength <= 15; ++strength) {
        for (int saturation = 0; saturation <= 300; ++saturation) {
            BlurConfig::strength = strength;
            BlurConfig::noise = strength / 2;
            BlurConfig::color = saturation;
            old = {};
            old.reconfigure();
            ours.reconfigure();
            check(old.m_iterationCount == ours.m_iterationCount && old.m_offset == ours.m_offset && old.m_expandSize == ours.m_expandSize && old.m_noiseStrength == ours.m_noiseStrength, "strength");
            check(old.m_colorMatrix == ours.m_colorMatrix, "saturation");
        }
    }
    long corners = 0, clipped = 0, blurred = 0, nothing = 0;
    constexpr int rounds = 300000;
    auto *buffer = GLVertexBuffer::streamingBuffer();
    for (int i = 0; i < rounds; ++i) {
        // ---- blur
        const double scales[] = {1, 1.25, 1.5, 2, roll(0.5, 3.0)};
        const Viewport viewport{scales[roll(5)], QPoint(roll(2000) - 1000, roll(1000) - 500), roll(3) ? QPoint() : QPoint(roll(40), roll(40))};
        EffectWindow window{rect(1500), {}, roll(9) == 0, roll(5) == 0};
        for (int parts = roll(5) + (roll(20) != 0); parts > 0; --parts) {
            window.behind += RectF(number(0, 800), number(0, 600), number(0, 500), number(0, 400));
        }
        WindowPaintData data{QPointF(1, 1), QPointF(0, 0)};
        if (roll(3) == 0) {
            data.scale = roll(4) ? QPointF(roll(0.1, 2.0), roll(0.1, 2.0)) : QPointF(1 + roll(-2e-12, 2e-12), roll(2) ? 1 : 1.5);
        }
        if (roll(3) == 0) {
            data.by = QPointF(roll(2) * number(-300, 300), roll(2) * number(-300, 300));
        }
        Region clip = Region::infinite();
        if (roll(4)) {
            clip = Region();
            for (int parts = roll(6); parts > 0; --parts) {
                clip += Rect(roll(5000) - 2500, roll(4000) - 2000, roll(3000), roll(2000));
            }
        }
        everything.fullscreen = roll(4) == 0;
        const int mask = roll(3) ? 0 : PAINT_WINDOW_TRANSFORMED | 1;
        const bool should = old.shouldBlur(&window, mask, data);
        blurred += should;
        check(should == ours.shouldBlur(&window, mask, data), "whether to blur");
        old.box = ours.box = RectF();
        buffer->reset();
        old.blur(viewport, &window, clip, data);
        const auto expected = buffer->vertices;
        buffer->reset();
        ours.blur(viewport, &window, clip, data);
        // Where less than half a pixel is to be blurred, KWin divides by 0, and fails to create a texture without a size.
        if (std::ranges::any_of(expected, [](const GLVertex2D &v) { return !std::isfinite(v.texcoord.x()) || !std::isfinite(v.texcoord.y()); })) {
            check(buffer->vertices.empty(), "corners of nothing");
            ++nothing;
        } else {
            check(expected == buffer->vertices, "corners");
            check(old.box == ours.box, "box");
        }
        corners += expected.size();
        clipped += expected.empty();

        const QSize size(1 + roll(5000), 1 + roll(4000));
        const int level = roll(5);
        check(size / (1 << level) == Facet::facet_blur_texture(size, level), "texture");
        const QVector2D halfpixel(0.5 / size.width(), 0.5 / size.height());
        check(halfpixel == QVector2D(Facet::facet_half_pixel(size)), "half a pixel");

        // ---- screen rotation
        const int now = roll(8), before = roll(8);
        const double t = roll(9) ? roll(0.0, 1.0) : roll(2);
        const double angle = Old::transformAngle({now}, {before});
        check(angle == Facet::facet_screen_angle(now, before), "angle");
        const Rect was(roll(4000) - 2000, roll(4000) - 2000, roll(4000), roll(4000)), geometry(roll(4000) - 2000, roll(4000) - 2000, roll(4000), roll(4000));
        const RectF screenRect = geometry;
        const auto turned = Facet::facet_screen_rotate(was, geometry, angle, t);
        check(Old::lerp(was, screenRect, t) == turned.area && angle * (1 - t) == turned.angle && screenRect.center() == turned.center, "turned area");
        Old::texturedRectVbo(turned.area, viewport.scale());
        const auto whole = buffer->vertices;
        New::texturedRectVbo(turned.area, viewport.scale());
        check(whole == buffer->vertices && whole.size() == 6, "corners of the screen");

        // ---- gestures and frames
        const auto border = ElectricBorder(roll(8));
        const QPointF delta(number(-900, 900), number(-900, 900));
        Old::gesture(border, delta);
        const double way = std::exchange(activated, -1);
        New::gesture(border, delta);
        check(way == activated, "gesture");
        const RectF view = rect(4000);
        const uint32_t rate = roll(9) ? roll(300000) : roll(1000);
        const auto counter = Facet::facet_frame_counter(view, rate, i, roll(2) ? 999999999 : 1000000000);
        check(QRect(view.x() + view.width() - 300, view.y(), 300, 150) == QRect(counter.area) && counter.frames == i + 1, "frame counter");
        check(std::max(1u, uint32_t(std::round(rate / 1000.0))) == counter.maximum, "refresh rate");
    }
    // ---- the next view
    long found = 0;
    for (int i = 0; i < rounds; ++i) {
        Old::QuickSceneEffect before;
        New::QuickSceneEffect after;
        for (int count = roll(6), one = 0; one < count; ++one) {
            const Rect place((roll(4) - 2) * 100, (roll(4) - 2) * 100, (1 + roll(3)) * 100, (1 + roll(3)) * 100);
            before.d->views[one] = std::make_unique<QuickSceneView>(place);
            after.d->views[one] = std::make_unique<QuickSceneView>(place);
        }
        const int active = roll(6);
        if (!before.d->views.contains(active)) {
            check(!after.getView(Qt::LeftEdge), "no view");
            continue;
        }
        before.active = before.d->views[active].get();
        after.active = after.d->views[active].get();
        for (const Qt::Edge edge : {Qt::TopEdge, Qt::LeftEdge, Qt::RightEdge, Qt::BottomEdge, Qt::Edge(0)}) {
            const auto which = [&](auto &effect) {
                const auto *view = effect.getView(edge);
                const auto it = std::ranges::find_if(effect.d->views, [view](const auto &one) { return one.second.get() == view; });
                return it == effect.d->views.end() ? -1 : it->first;
            };
            const int one = which(before);
            check(one == which(after), "next view");
            found += one >= 0;
        }
    }
    printf("%d windows: %ld to blur, %ld corners, %ld without any, %ld too small for KWin, %ld views next to others: %d differ\n", rounds, blurred, corners, clipped, nothing, found, differences);
    printTimesHeader();
    const EffectWindow window{RectF(100, 100, 900, 700), RegionF(RectF(0, 0, 900, 30)) + RegionF(RectF(0, 30, 200, 670)), false, false};
    const Region clip = Region(Rect(0, 0, 1200, 300)) + Region(Rect(100, 300, 300, 300));
    const WindowPaintData data{QPointF(1, 1), QPointF(0, 0)};
    printTimes("corners of a blurred window", nanoseconds([&] { old.blur({1.25}, &window, clip, data); keep(buffer); }), nanoseconds([&] { ours.blur({1.25}, &window, clip, data); keep(buffer); }));
    return differences != 0 || !blurred || !found;
}
