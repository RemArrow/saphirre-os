// Animates windows with KWin's original code and with ours. Both are cut out of animationeffect.cpp and get simple
// stand-ins for the rest. See tests/facet/compare.sh.
//
// How a window is painted has to be the same. The area that is drawn again only has to hold everything that is painted: the
// original leaves something out when a window grows evenly in both directions, turns while something else happens to it, has
// a shadow and grows, or follows a curve that goes far beyond its target.
#include <QtCore>
#include <QtGui>
#include <cmath>
#include <vector>

#include "compare.h"
#include "core/rect.h"
#include "core/region.h"
#include "facet/animate.h"

using namespace KWin;

struct RenderTarget
{
};
struct RenderViewport
{
    Region mapToDeviceCoordinatesAligned(const Rect &rect) const { return rect; }
};
struct GLShader
{
    void setUniform(const char *, float) { }
    void setUniform(int, float) { }
};
struct ShaderBinder
{
    ShaderBinder(GLShader *) { }
};
struct TimeLine
{
    double at; // on the curve
    QEasingCurve curve;
    double value() const { return at; }
    QEasingCurve easingCurve() const { return curve; }
};
struct AniData
{
    Types::Attribute attribute;
    FPx2 from, to;
    TimeLine timeLine;
    uint meta;
    qint64 startTime;
    bool waitAtSource;
    GLShader *shader = nullptr;
    bool isOneDimensional() const { return from[0] == from[1] && to[0] == to[1]; }
};
struct EffectWindow
{
    RectF frame, expanded;
    RectF frameGeometry() const { return frame; }
    RectF expandedGeometry() const { return expanded; }
    RectF rect() const { return RectF(0, 0, frame.width(), frame.height()); }
    qreal width() const { return frame.width(); }
    qreal height() const { return frame.height(); }
};
// Counts in floats, as the real one.
struct WindowPaintData
{
    QVector3D translation, origin;
    QVector2D scale{1, 1};
    double angle = 0, opacity = 1, brightness = 1, saturation = 1, fade = 0;
    Qt::Axis axis = Qt::ZAxis;
    bool operator==(const WindowPaintData &other) const = default;

    qreal xScale() const { return scale.x(); }
    qreal yScale() const { return scale.y(); }
    void setXScale(qreal value) { scale.setX(value); }
    void setYScale(qreal value) { scale.setY(value); }
    void translate(qreal x, qreal y = 0) { translation += QVector3D(x, y, 0); }
    WindowPaintData &operator+=(const QPointF &by)
    {
        translation += QVector3D(by);
        return *this;
    }
    void multiplyOpacity(qreal by) { opacity *= by; }
    void multiplyBrightness(qreal by) { brightness *= by; }
    void multiplySaturation(qreal by) { saturation *= by; }
    void setCrossFadeProgress(qreal value) { fade = value; }
    void setRotationAxis(Qt::Axis value) { axis = value; }
    void setRotationAngle(qreal value) { angle = value; }
    void setRotationOrigin(const QVector3D &value) { origin = value; }
};
enum clientAreaOption {
    ScreenArea,
};
struct Effects
{
    RectF screen;
    Region seen;
    RectF clientArea(clientAreaOption, const EffectWindow *) const { return screen; }
    QSize virtualScreenSize() const { return QSize(4480, 1440); }
    bool paintWindow(const RenderTarget &, const RenderViewport &, EffectWindow *, int, const Region &region, WindowPaintData &)
    {
        seen = region;
        return true;
    }
};
static Effects theEffects, *effects = &theEffects;

struct Known
{
    std::map<EffectWindow *, std::pair<std::vector<AniData>, RectF>> m_animations;
    bool m_needSceneRepaint = false;
};
#define ANIMATIONEFFECT                                                                                                              \
    struct AnimationEffect : Types                                                                                                   \
    {                                                                                                                                \
        Known state, *d = &state;                                                                                                     \
        static qint64 clock() { return 1000; }                                                                                       \
        void genericAnimation(EffectWindow *, WindowPaintData &, float, uint) { }                                                    \
        void setShader(EffectWindow *, GLShader *) { }                                                                               \
        static int metaData(MetaType type, uint meta);                                                                               \
        static void setMetaData(MetaType type, uint value, uint &meta);                                                              \
        void validate(Attribute a, uint &meta, FPx2 *from, FPx2 *to, const EffectWindow *w) const;                                    \
        Rect clipRect(const Rect &geo, const AniData &anim) const;                                                                   \
        float interpolated(const AniData &a, int i = 0) const;                                                                       \
        float progress(const AniData &a) const;                                                                                      \
        bool paintWindow(const RenderTarget &, const RenderViewport &, EffectWindow *, int, const Region &, WindowPaintData &);      \
        void updateLayerRepaints();                                                                                                  \
    };
namespace Before
{
ANIMATIONEFFECT
#include "animate-old.inc"
}
namespace After
{
ANIMATIONEFFECT
#include "animate-new.inc"
}

static bool same(const FPx2 &a, const FPx2 &b) { return a == b && a.isValid() == b.isValid(); }
static double number(double from, double to) { return roll(2) ? std::round(roll(from, to)) : roll(3) ? std::round(roll(from, to) * 1.25) / 1.25 : roll(from, to); }

// Values as scripts give them: factors, places, parts of the screen, or nothing.
static FPx2 value(Types::Attribute attribute)
{
    const auto one = [&]() -> float {
        switch (attribute) {
        case Types::Position:
        case Types::Size:
            return roll(12) ? number(0, 2500) : -1;
        case Types::Translation:
            return number(-900, 900);
        case Types::Rotation:
            return number(-360, 360);
        case Types::Scale:
            return roll(12) ? roll(0.0, 1.6) : roll(2) ? 1 : -1;
        default:
            return roll(3) ? roll(0.0, 1.3) : roll(2);
        }
    };
    const float x = one();
    return roll(6) == 0 ? FPx2() : roll(2) ? FPx2(x) : FPx2(x, one());
}

int main()
{
    int redrawn = 0, screens = 0, scenes = 0, moved = 0, clipped = 0, completed = 0, missed = 0;
    double sizeBefore = 0, sizeAfter = 0;
    const auto count = [](bool same, const char *what) {
        if (!same && ++differences <= 10) {
            printf("differs: %s\n", what);
        }
    };
    for (int round = 0; round < 1000000; ++round) {
        const auto type = Types::MetaType(roll(8));
        uint meta = dice(), other = meta;
        const uint value = roll(3) ? roll(40) : dice();
        count(Before::AnimationEffect::metaData(type, meta) == After::AnimationEffect::metaData(type, meta), "a number in meta");
        Before::AnimationEffect::setMetaData(type, value, meta);
        After::AnimationEffect::setMetaData(type, value, other);
        count(meta == other, "a new number in meta");
    }
    static const QEasingCurve::Type curves[]{QEasingCurve::Linear, QEasingCurve::OutCubic, QEasingCurve::InOutElastic, QEasingCurve::InOutBack, QEasingCurve::InElastic, QEasingCurve::OutInElastic, QEasingCurve::OutBack, QEasingCurve::OutElastic, QEasingCurve::InBack};
    for (int round = 0; round < 1000000; ++round) {
        theEffects.screen = roll(2) ? RectF(0, 0, 2560, 1440) : RectF(2560, 200, 1536, 864);
        EffectWindow window;
        window.frame = RectF(number(-300, 2500), number(-100, 1400), number(1, 1800), number(1, 1100));
        window.expanded = roll(3) ? window.frame.adjusted(-number(0, 60), -number(0, 60), number(0, 60), number(0, 60)) : window.frame;
        Before::AnimationEffect before;
        After::AnimationEffect after;
        std::vector<AniData> animations;
        for (int i = roll(3) ? 1 : 1 + roll(4); i > 0; --i) {
            AniData anim;
            // At times one that doesn't exist, which a script can ask for.
            anim.attribute = Types::Attribute(roll(200) ? roll(13) : 20);
            if (anim.attribute == Types::Generic && roll(4)) {
                continue;
            }
            anim.meta = roll(4) ? uint(dice()) & 0x3fff : 0;
            anim.from = value(anim.attribute);
            anim.to = value(anim.attribute);
            anim.startTime = roll(6) ? 999 : roll(2) ? 1000 : 1200;
            anim.waitAtSource = roll(2);
            const QEasingCurve curve(curves[roll(9)]);
            // Nothing has happened yet before the start.
            anim.timeLine = {anim.startTime >= 1000 ? 0 : curve.valueForProgress(roll(5) ? roll(0.0, 1.0) : roll(2)), curve};

            AniData other = anim;
            const bool target = roll(8) == 0; // as when an animation gets a new target
            before.validate(anim.attribute, anim.meta, target ? nullptr : &anim.from, &anim.to, &window);
            after.validate(other.attribute, other.meta, target ? nullptr : &other.from, &other.to, &window);
            completed += !same(anim.from, FPx2()) || !same(anim.to, FPx2());
            count(anim.meta == other.meta && same(anim.from, other.from) && same(anim.to, other.to), "completed");
            animations.push_back(anim);
        }

        const Region all = Rect(-500, -500, 6000, 3000);
        WindowPaintData one, two;
        before.d->m_animations[&window] = after.d->m_animations[&window] = {animations, RectF()};
        before.paintWindow({}, {}, &window, 0, all, one);
        const Region seen = theEffects.seen;
        after.paintWindow({}, {}, &window, 0, all, two);
        moved += one != WindowPaintData();
        clipped += seen != all;
        count(one == two, "painted");
        count(seen == theEffects.seen, "clipped");

        before.updateLayerRepaints();
        after.updateLayerRepaints();
        const RectF area = before.d->m_animations[&window].second, ours = after.d->m_animations[&window].second;
        const bool scene = before.d->m_needSceneRepaint;
        count(scene == after.d->m_needSceneRepaint, "everything redrawn");
        redrawn += !ours.isNull();
        scenes += scene;
        // Turned windows are somewhere on the screens.
        const bool turned = two.angle != 0;
        screens += turned && !scene;
        if (scene) {
            continue;
        }
        if (turned) {
            count(ours == RectF(QPointF(), theEffects.virtualScreenSize()), "turned");
        } else if (two != WindowPaintData()) {
            // Scaled around the corner of its frame
            const auto place = [&](double edge, double corner, double by, double scale) { return corner + by + (edge - corner) * scale; };
            const double x[]{place(window.expanded.left(), window.frame.left(), two.translation.x(), two.xScale()), place(window.expanded.right(), window.frame.left(), two.translation.x(), two.xScale())};
            const double y[]{place(window.expanded.top(), window.frame.top(), two.translation.y(), two.yScale()), place(window.expanded.bottom(), window.frame.top(), two.translation.y(), two.yScale())};
            const auto holds = [&](const RectF &area) {
                // The highest point of a curve is only known this well, which shows if a window flies a million pixels.
                const double dx = 0.01 + 3e-4 * area.width(), dy = 0.01 + 3e-4 * area.height();
                return area.left() < std::ranges::min(x) + dx && area.right() > std::ranges::max(x) - dx && area.top() < std::ranges::min(y) + dy && area.bottom() > std::ranges::max(y) - dy;
            };
            const RectF everywhere(QPointF(), theEffects.virtualScreenSize());
            count(holds(ours) || ours == everywhere, "redrawn");
            if (area == everywhere || ours == everywhere) {
                continue;
            } else if (holds(area)) {
                const RectF one = area.intersected(everywhere), two = ours.intersected(everywhere);
                sizeBefore += one.width() * one.height();
                sizeAfter += two.width() * two.height();
            } else {
                missed++;
            }
        }
    }
    printf("The area to redraw holds everything, and is %.1f %% as large on the screens as KWin's where that does, too. KWin's leaves something out %d times.\n", 100 * sizeAfter / sizeBefore, missed);
    printf("1000000 windows: %d values completed, %d changed, %d clipped, %d redrawn, %d of them everywhere, %d with all others: %d differ\n\n", completed, moved, clipped, redrawn, screens, scenes, differences);

    printTimesHeader();
    EffectWindow window{RectF(300, 300, 900, 700), RectF(260, 260, 980, 780)};
    AniData grows{Types::Scale, FPx2(0.8), FPx2(1.0), {0.4, QEasingCurve(QEasingCurve::OutCubic)}, 0, 999, false}, moves{Types::Position, FPx2(300, 300), FPx2(600, 500), {0.4, QEasingCurve(QEasingCurve::OutCubic)}, 0x63, 999, false};
    Before::AnimationEffect before;
    After::AnimationEffect after;
    before.d->m_animations[&window] = after.d->m_animations[&window] = {{grows, moves}, RectF()};
    const Region all = Rect(0, 0, 2560, 1440);
    const auto painted = [&](auto &effect) {
        WindowPaintData data;
        effect.paintWindow({}, {}, &window, 0, all, data);
        keep(data);
    };
    const auto spread = [&](auto &effect) {
        effect.d->m_animations.begin()->second.second = RectF();
        effect.updateLayerRepaints();
    };
    printTimes("window painted", nanoseconds([&] { painted(before); }), nanoseconds([&] { painted(after); }));
    printTimes("area to redraw", nanoseconds([&] { spread(before); }), nanoseconds([&] { spread(after); }));
    return differences != 0;
}
