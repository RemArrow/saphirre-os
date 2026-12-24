// Shadows, borders, decorations and what is drawn of them, with KWin's original code and with ours. Both are cut out of
// scene/*.cpp and get the same windows. The texture is a picture here. See tests/facet/compare.sh.
//
// On purpose, ours differs in one case. High pictures, such as a decoration's left and right parts, lie on their side in
// the atlas. When something changes there, KWin only gets it right if the change has the picture's whole width and starts
// at its top. Otherwise it lands one pixel off, or pixels that nobody has written are sent. Ours has to be what KWin draws
// when everything is sent again.
#include <QtGui>
#include <cstring>

#include "compare.h"
#include "core/region.h"
#include "facet/scene.h"

using namespace KWin;
Atlas::Atlas() = default;
Atlas::~Atlas() = default;

#ifndef GL_RGBA8
#define GL_RGBA8 0
#endif
enum class OutputTransform { FlipY };
struct EglContext
{
    bool makeCurrent() { return true; }
};
struct GLTexture
{
    QImage picture;
    int sent = 0;
    static std::unique_ptr<GLTexture> allocate(int, const QSize &size)
    {
        auto texture = std::make_unique<GLTexture>(QImage(size, QImage::Format_ARGB32_Premultiplied));
        texture->picture.fill(Qt::transparent);
        return texture;
    }
    QSize size() const { return picture.size(); }
    void setContentTransform(OutputTransform) { }
    void setFilter(int) { }
    void setWrapMode(int) { }
    void update(const QImage &image, const Region &region, const QPoint &offset)
    {
        for (const Rect &rect : region.rects()) {
            sent += rect.width() * rect.height();
            for (int y = rect.top(); y < rect.bottom(); ++y) {
                const auto from = reinterpret_cast<const uint32_t *>(image.constScanLine(y)) + rect.left();
                std::copy_n(from, rect.width(), reinterpret_cast<uint32_t *>(picture.scanLine(offset.y() + y)) + offset.x() + rect.left());
            }
        }
    }
};

struct ItemRenderer
{
    int renderDevice() const { return 0; }
};
struct Shadow
{
    enum ShadowElements { ShadowElementTop, ShadowElementTopRight, ShadowElementRight, ShadowElementBottomRight, ShadowElementBottom, ShadowElementBottomLeft, ShadowElementLeft, ShadowElementTopLeft, ShadowElementsCount };
    QSizeF sizes[ShadowElementsCount];
    QSizeF elementSize(ShadowElements element) const { return sizes[element]; }
};
struct Window
{
    QSizeF size;
    RectF parts[4];
    double width() const { return size.width(); }
    double height() const { return size.height(); }
    QMarginsF frameMargins() const { return QMarginsF(1, 1, 1, 1); }
    void layoutDecorationRects(RectF &left, RectF &top, RectF &right, RectF &bottom) const { left = parts[0], top = parts[1], right = parts[2], bottom = parts[3]; }
};
struct BorderRadius
{
    double at[4];
    double topLeft() const { return at[0]; }
    double topRight() const { return at[1]; }
    double bottomRight() const { return at[2]; }
    double bottomLeft() const { return at[3]; }
};
struct BorderOutline
{
    double thick;
    BorderRadius round;
    double thickness() const { return thick; }
    BorderRadius radius() const { return round; }
};
struct DecorationRenderer
{
    enum class DecorationPart { Left, Top, Right, Bottom };
    const Atlas *pictures;
    const Atlas *atlas(int) const { return pictures; }
};
struct ItemRendererOpenGL
{
    struct RenderContext
    {
        QStack<QMatrix4x4> transformStack;
        QPointF viewportOrigin, renderOffset;
        Region deviceClip;
        double renderTargetScale;
        bool hardwareClipping;
    };
};
#define CLASSES                                                                 \
    struct ShadowItem                                                           \
    {                                                                           \
        const Shadow *m_shadow;                                                 \
        const Window *m_window;                                                 \
        RectF area;                                                             \
        RectF rect() const { return area; }                                     \
        WindowQuadList buildQuads(ItemRenderer *) const;                        \
    };                                                                          \
    struct OutlinedBorderItem                                                   \
    {                                                                           \
        RectF m_innerRect;                                                      \
        BorderOutline m_outline;                                                \
        QSizeF size_;                                                           \
        QSizeF size() const { return size_; }                                   \
        WindowQuadList buildQuads(ItemRenderer *) const;                        \
    };                                                                          \
    struct DecorationItem                                                       \
    {                                                                           \
        const Window *m_window;                                                 \
        const DecorationRenderer *m_renderer;                                   \
        WindowQuadList buildQuads(ItemRenderer *) const;                        \
    };                                                                          \
    struct Item                                                                 \
    {                                                                           \
        WindowQuadList list;                                                    \
        const WindowQuadList &quads(ItemRenderer *) const { return list; }      \
    };

namespace Original
{
#include "quads-types.inc"
CLASSES
#include "atlas-class.inc"
#include "scene-old.inc"
}
namespace KWin
{
CLASSES
#include "atlas-class.inc"
#include "scene-new.inc"
}

template<typename Number, typename A, typename B>
static void check(const char *what, const A &a, const B &b)
{
    const auto numbers = [](const auto &list) {
        return std::span(reinterpret_cast<const Number *>(list.data()), list.size() * sizeof(*list.data()) / sizeof(Number));
    };
    if (!std::ranges::equal(numbers(a), numbers(b)) && ++differences < 20) {
        printf("%s differs: %d and %d parts\n", what, int(a.size()), int(b.size()));
    }
}

static double length(double most) { return roll(3) ? roll(int(most) + 1) : roll(0.0, most); }
static QMatrix4x4 moved(double x, double y)
{
    QMatrix4x4 matrix;
    matrix.translate(x, y);
    return matrix;
}

// Draws them on a screen of which some parts have changed.
static void draw(const Original::WindowQuadList &quads, int &cut)
{
    ItemRendererOpenGL::RenderContext context{
        .transformStack = {},
        .viewportOrigin = QPointF(roll(3) - 1, roll(3) - 1) * (roll(2) ? 1920 : 0.5),
        .renderOffset = QPointF(roll(2) ? 0 : roll(50), roll(2) ? 0 : roll(50)),
        .deviceClip = Region::infinite(),
        .renderTargetScale = roll(2) ? 1 : 1 + roll(12) / 8.0,
        .hardwareClipping = roll(20) == 0,
    };
    const double x = roll(2) ? roll(500) : roll(0.0, 500.0), y = roll(2) ? roll(500) : roll(0.0, 500.0);
    context.transformStack.push(moved(x, y));
    if (roll(8)) {
        context.deviceClip = Region();
        for (int i = roll(5); i > 0; --i) {
            const int left = roll(1200) - 100, top = roll(1000) - 100;
            context.deviceClip += Rect(left, top, 1 + roll(roll(2) ? 60 : 1500), 1 + roll(roll(2) ? 60 : 1500));
        }
    }
    ItemRenderer renderer;
    Original::Item before{quads};
    KWin::Item after{{}};
    after.list.resize(quads.size());
    std::memcpy(static_cast<void *>(after.list.data()), quads.data(), quads.size() * sizeof(quads[0]));
    const auto a = Original::clipQuads(&renderer, &before, &context);
    const auto b = KWin::clipQuads(&renderer, &after, &context);
    check<float>("what is drawn", a, b);
    cut += a.size() != quads.size() * 6;
}

static void windows()
{
    int cut = 0, small = 0;
    ItemRenderer renderer;
    for (int round = 0; round < 300000; ++round) {
        Window window{QSizeF(length(roll(3) ? 900 : 60), length(roll(3) ? 700 : 60)), {}};
        Shadow shadow;
        const bool even = roll(2);
        const double side = length(80);
        for (QSizeF &size : shadow.sizes) {
            size = roll(8) ? even ? QSizeF(side, side) : QSizeF(length(80), length(80)) : QSizeF(0, 0);
        }
        const RectF around(-length(60), -length(60), window.width() + length(120), window.height() + length(120));
        const auto a = Original::ShadowItem{&shadow, &window, around}.buildQuads(&renderer);
        const auto b = KWin::ShadowItem{&shadow, &window, around}.buildQuads(&renderer);
        check<double>("a shadow", a, b);
        small += a.size() < 8;
        draw(a, cut);

        const BorderOutline outline{length(5), {{length(20) * roll(2), length(20) * roll(2), length(20) * roll(2), length(20) * roll(2)}}};
        const RectF inner(0, 0, window.width(), window.height());
        const auto c = Original::OutlinedBorderItem{inner, outline, window.size}.buildQuads(&renderer);
        const auto d = KWin::OutlinedBorderItem{inner, outline, window.size}.buildQuads(&renderer);
        check<double>("a border", c, d);
        draw(c, cut);

        // Effects that bend windows want to have it without snapping.
        if (!c.isEmpty()) {
            Original::RenderGeometry e;
            KWin::RenderGeometry f;
            e.setVertexSnappingMode(Original::RenderGeometry::VertexSnappingMode::None);
            f.setVertexSnappingMode(KWin::RenderGeometry::VertexSnappingMode::None);
            const double scale = roll(1.0, 3.0);
            e.appendWindowQuad(c[0], scale);
            f.appendWindowQuad(d[0], scale);
            check<float>("a bent window", e, f);
        }
    }
    printf("%d shadows without all of their parts, %d times only some was drawn\n", small, cut);
}

static QImage somePicture(const QSize &size)
{
    if (size.isEmpty()) {
        return QImage();
    }
    QImage image(size, QImage::Format_ARGB32_Premultiplied);
    for (int y = 0; y < size.height(); ++y) {
        for (int x = 0; x < size.width(); ++x) {
            // Colors can't be larger than alpha in this format.
            image.setPixel(x, y, 0xff000000 | dice());
        }
    }
    image.setDevicePixelRatio(1 + roll(5) / 4.0);
    return image;
}

static void decorations()
{
    const auto context = std::make_shared<EglContext>();
    ItemRenderer renderer;
    int turned = 0, off = 0;
    for (int round = 0; round < 15000; ++round) {
        Original::AtlasOpenGL before(context);
        KWin::AtlasOpenGL after(context);
        for (int resize = 0; resize < 2; ++resize) {
            Window window{QSizeF(1 + roll(150), 1 + roll(150)), {}};
            const int left = roll(12), top = roll(30), right = roll(12), bottom = roll(12);
            window.parts[0] = RectF(0, top, left, window.height());
            window.parts[1] = RectF(0, 0, left + window.width() + right, top);
            window.parts[2] = RectF(left + window.width(), top, right, window.height());
            window.parts[3] = RectF(0, top + window.height(), left + window.width() + right, bottom);
            QList<QImage> images;
            for (const RectF &part : window.parts) {
                images << somePicture(part.size().toSize());
            }
            const auto same = [&](const char *what) {
                if (!before.texture() || !after.texture()) {
                    return bool(before.texture()) == bool(after.texture());
                }
                const bool same = before.texture()->picture == after.texture()->picture;
                if (!same && ++differences < 20) {
                    printf("%s differs\n", what);
                }
                return same;
            };
            if (before.reset(images) != after.reset(images)) {
                ++differences;
            }
            same("a new atlas");
            const DecorationRenderer first{&before}, second{&after};
            check<double>("a decoration", Original::DecorationItem{&window, &first}.buildQuads(&renderer), KWin::DecorationItem{&window, &second}.buildQuads(&renderer));

            for (int step = 0; step < 6; ++step) {
                const int which = roll(4);
                QImage &image = images[which];
                if (image.isNull()) {
                    continue;
                }
                const int x = roll(3) ? roll(image.width()) : 0, y = roll(3) ? roll(image.height()) : 0;
                const Rect part(QPoint(x, y), QPoint(roll(3) ? x + 1 + roll(image.width() - x) : image.width(), roll(3) ? y + 1 + roll(image.height() - y) : image.height()));
                for (int i = part.top(); i < part.bottom(); ++i) {
                    for (int j = part.left(); j < part.right(); ++j) {
                        image.setPixel(j, i, 0xff000000 | dice());
                    }
                }
                after.update(which, image, part);
                const bool isTurned = before.sprite(which).rotated;
                turned += isTurned;
                if (isTurned && !(part.left() == 0 && part.right() == image.width() && part.top() == 0)) {
                    ++off;
                    before.reset(images);
                } else {
                    before.update(which, image, part);
                    if (before.texture()->sent != after.texture()->sent && ++differences < 20) {
                        printf("how much is sent differs\n");
                    }
                }
                same(isTurned ? "a turned part" : "a changed part");
                before.texture()->sent = after.texture()->sent = 0;
            }
        }
    }
    printf("%d changes of turned parts, %d of which KWin draws in the wrong place\n", turned, off);
}

template<typename Quads, typename Item, typename Draw>
static double timeClip(Draw draw)
{
    ItemRenderer renderer;
    ItemRendererOpenGL::RenderContext context{{}, {}, {}, Region(), 1.25, false};
    context.transformStack.push(moved(100, 100));
    for (int i = 0; i < 6; ++i) {
        context.deviceClip += Rect(i * 150, i * 90, 120, 200);
    }
    Quads quads;
    for (int i = 0; i < 9; ++i) {
        quads << Quads::value_type::fromRect(RectF(i % 3 * 200, i / 3 * 200, 200, 200));
    }
    const Item item{quads};
    return nanoseconds([&] { keep(draw(&renderer, &item, &context).size()); });
}
template<typename ShadowItem>
static double timeShadow()
{
    ItemRenderer renderer;
    Window window{QSizeF(900, 600), {}};
    Shadow shadow;
    std::ranges::fill(shadow.sizes, QSizeF(48, 48));
    const ShadowItem item{&shadow, &window, RectF(-40, -40, 980, 680)};
    return nanoseconds([&] { keep(item.buildQuads(&renderer).size()); });
}
template<typename AtlasOpenGL>
static double timeAtlas(bool all)
{
    const QList<QImage> images{somePicture(QSize(4, 1000)), somePicture(QSize(1600, 30)), somePicture(QSize(4, 1000)), somePicture(QSize(1600, 4))};
    AtlasOpenGL atlas(std::make_shared<EglContext>());
    atlas.reset(images);
    return nanoseconds([&] {
        if (all) {
            atlas.reset(images);
        } else {
            atlas.update(1, images[1], Rect(1500, 0, 100, 30));
        }
    });
}

int main()
{
    windows();
    decorations();
    printf("scene: %d differences\n", differences);
    printTimesHeader();
    printTimes("nine quads, six changed areas", timeClip<Original::WindowQuadList, Original::Item>(Original::clipQuads), timeClip<KWin::WindowQuadList, KWin::Item>(KWin::clipQuads));
    printTimes("a shadow", timeShadow<Original::ShadowItem>(), timeShadow<KWin::ShadowItem>());
    printTimes("a decoration's pictures", timeAtlas<Original::AtlasOpenGL>(true), timeAtlas<KWin::AtlasOpenGL>(true));
    printTimes("a button lights up", timeAtlas<Original::AtlasOpenGL>(false), timeAtlas<KWin::AtlasOpenGL>(false));
    return differences != 0;
}
