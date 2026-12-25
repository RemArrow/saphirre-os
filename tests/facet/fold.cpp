// Folds and breaks windows, and slides popups, with the methods cut out by compare.sh.
// Empty projections are left alone instead of dividing by zero. Fall Apart no longer
// reseeds the process-wide random generator, but must still give the same pieces.
#include <QtCore>
#include <QtGui>
#include "compare.h"
#include "facet/fold.h"
using namespace KWin;
using Region = RectF;
enum { FullScreenArea, WindowClosedGrabRole };
struct EffectWindow
{
    RectF frame;
    bool closed;
    double width() const { return frame.width(); }
    double height() const { return frame.height(); }
    double y() const { return frame.top(); }
    QPointF pos() const { return frame.topLeft(); }
    RectF frameGeometry() const { return frame; }
    RectF expandedGeometry() const { return frame.adjusted(-10, -20, 10, 20); }
    bool isDeleted() const { return closed; }
    int screen() const { return 0; }
    void setData(int, QVariant) {}
};
struct RenderTarget {};
struct RenderViewport
{
    RectF mapToDeviceCoordinatesAligned(RectF r) const { return r; }
};
struct WindowPaintData
{
    double opacity = 1;
    QPointF offset;
    void multiplyOpacity(double f) { opacity *= f; }
    void translate(double x, double y = 0) { offset += QPointF(x, y); }
};
struct Effects
{
    RectF area;
    RectF clientArea(int, int) const { return RectF(-500, 0, 1920, 1080); }
    bool paintWindow(RenderTarget, RenderViewport, EffectWindow *, int, Region r, WindowPaintData &) { area = r; return true; }
};
static Effects state, *effects = &state;
struct Animation
{
    struct { double t; double value() const { return t; } } timeLine;
    int parentY;
    double progress;
};
enum RotationEdge { Top, Right, Bottom, Left };
enum class Location { Left, Top, Right, Bottom };
struct GlideParams
{
    RotationEdge edge;
    struct { double from, to; } angle, distance, opacity;
};
struct AnimationData
{
    int offset;
    Location location;
    std::chrono::milliseconds slideInDuration{}, slideOutDuration{};
    int slideLength;
};
struct Inputs
{
    std::unordered_map<EffectWindow *, Animation> m_animations;
    GlideParams m_inParams, m_outParams;
    QHash<EffectWindow *, AnimationData> m_animationsData;
    int m_slideLength = 100;
    std::chrono::milliseconds m_slideInDuration{}, m_slideOutDuration{};
};
#define APPLY void apply(EffectWindow *, int, WindowPaintData &, WindowQuadList &);
#define METHODS \
    struct GlideEffect : Inputs { APPLY }; \
    struct SheetEffect { QHash<EffectWindow *, Animation> m_animations; APPLY }; \
    struct FallApartEffect { QHash<EffectWindow *, Animation> windows; int blockSize = 100; bool isRealWindow(EffectWindow *) { return true; } APPLY }; \
    struct SlidingPopupsEffect : Inputs { \
        void setupAnimData(EffectWindow *); \
        RectF damagedLogicalArea(EffectWindow *, AnimationData); \
        bool paintWindow(const RenderTarget &, const RenderViewport &, EffectWindow *, int, const Region &, WindowPaintData &); \
    };
#include "interpolate.inc"
namespace Before {
METHODS
#include "fold-old.inc"
}
namespace After {
METHODS
#include "fold-new.inc"
}

int main()
{
    EffectWindow w;
    Inputs inputs;
    Before::GlideEffect glide;
    After::GlideEffect ours;
    WindowQuadList parts;
    auto draw = [&](auto &effect) {
        auto list = parts;
        WindowPaintData data;
        effect.apply(&w, 0, data, list);
        return std::pair(list, data.opacity);
    };
    auto check = [&](bool ok, const char *name) {
        if (!ok && ++differences < 10) printf("differs: %s\n", name);
    };
    auto compare = [&](auto &a, auto &b, const char *name) {
        auto [first, opacity] = draw(a);
        auto [second, other] = draw(b);
        check(first.size() == second.size() && opacity == other, name);
        if (first.size() != second.size()) return;
        for (int i = 0; i < first.size(); ++i) {
            for (int j = 0; j < 4; ++j) {
                auto &v = first[i][j], &u = second[i][j];
                if (v.x() != u.x() || v.y() != u.y()) {
                    if (++differences < 10) printf("%s: %.13g %.13g vs %.13g %.13g\n", name, v.x(), v.y(), u.x(), u.y());
                    return;
                }
            }
        }
    };
    Before::FallApartEffect fall;
    After::FallApartEffect broken;
    for (int i = 0; i < 15000; ++i) {
        w = {RectF(roll(-600.0, 1000.0), roll(-300.0, 800.0), roll(1.0, 1300.0), roll(1.0, 900.0)), bool(roll(2))};
        WindowQuad quad;
        const auto r = w.expandedGeometry().translated(-w.pos());
        quad[0] = WindowVertex(r.left(), r.top(), 0, 0);
        quad[1] = WindowVertex(r.right(), r.top(), 1, 0);
        quad[2] = WindowVertex(r.right(), r.bottom(), 1, 1);
        quad[3] = WindowVertex(r.left(), r.bottom(), 0, 1);
        parts.clear();
        parts.append(quad);
        const double t = roll(5) ? roll(0.0, 1.0) : roll(2);
        Animation animation{{t}, roll(600) - 100, roll(3) ? t : 1.05};
        inputs.m_animations[&w] = animation;
        double angle = roll(3) ? roll(-90.0, 90.0) : 90;
        inputs.m_inParams = {RotationEdge(roll(4)), {angle, 0}, {roll(0.0, 400.0), 0}, {0.3, 1}};
        inputs.m_outParams = {RotationEdge(roll(4)), {0, angle}, {0, 100}, {1, 0}};
        glide = {inputs};
        ours = {inputs};
        compare(glide, ours, "glide");
        Before::SheetEffect sheet{{{&w, animation}}};
        After::SheetEffect dialog{{{&w, animation}}};
        compare(sheet, dialog, "sheet");
        fall.windows[&w] = broken.windows[&w] = animation;
        compare(fall, broken, "fall");

        inputs.m_animationsData[&w] = {roll(2) ? -1 : roll(300) - 50, Location(roll(4)), {}, {}, roll(2) ? 0 : roll(1600)};
        if (roll(4) == 0) { // exactly as long as the window
            w.frame = RectF(roll(900), roll(600), 1 + roll(900), 1 + roll(600));
            const RectF whole = w.expandedGeometry();
            inputs.m_animationsData[&w].slideLength = roll(2) ? whole.width() : whole.height();
        }
        auto pop = [&](auto effect) {
            effect.setupAnimData(&w);
            WindowPaintData data;
            effect.paintWindow({}, {}, &w, 0, RectF(-900, -900, 3000, 3000), data);
            auto params = effect.m_animationsData[&w];
            return std::tuple(params.offset, data.offset.x(), data.offset.y(), data.opacity, state.area, effect.damagedLogicalArea(&w, params));
        };
        check(pop(Before::SlidingPopupsEffect{inputs}) == pop(After::SlidingPopupsEffect{inputs}), "popup");
    }
    printf("15000 glides, sheets, broken windows and popups: %d differ\n", differences);
    printTimesHeader();
    auto time = [&](auto &effect) { return nanoseconds([&] { keep(draw(effect)); }); };
    printTimes("glide", time(glide), time(ours));
    printTimes("fall apart", time(fall), time(broken));
    return differences != 0;
}
