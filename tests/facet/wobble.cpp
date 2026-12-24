// Moves and resizes wobbly windows with KWin's original code and with ours, and compares all points after each step.
// The original is cut out of plugins/wobblywindows. See tests/facet/compare.sh.
//
// Ours adds things up in another order, so the last digits may differ. The pointer always holds a point of the window
// that is next to it, while the original picks one in the next row if the pointer is far to the right of the window.
#define QT_NO_DEBUG
#include <QtCore>

#include "compare.h"
#include "facet/wobble.h"

using KWin::RectF;
using KWin::WindowQuadList;
using KWin::WindowVertex;

struct EffectWindow
{
    RectF frame;
    bool resizing;
    RectF frameGeometry() const { return frame; }
    bool isUserResize() const { return resizing; }
};
struct Effects
{
    void addRepaintFull() { }
};
static Effects theEffects, *effects = &theEffects;
struct RenderGeometry
{
    enum class VertexSnappingMode {
        None,
        Round,
    };
};
struct Clock
{
};
using AnimationClock = Clock;
Q_LOGGING_CATEGORY(KWIN_WOBBLYWINDOWS, "wobbly", QtWarningMsg)

namespace Original
{
class WobblyWindowsEffect
{
public:
    QPointF pointer;
    QPointF cursorPos() const { return pointer; }
    void redirect(EffectWindow *) { }
    void unredirect(EffectWindow *) { }
    void setVertexSnappingMode(RenderGeometry::VertexSnappingMode) { }
#include "wobble-types.inc"
};
#include "wobble-old.inc"

// The part of apply() that bends the window.
static void bend(const WobblyWindowsEffect &effect, const WobblyWindowsEffect::WindowWobblyInfos &wwi, const RectF &frame, WindowQuadList &quads)
{
    for (auto &quad : quads) {
        for (int j = 0; j < 4; ++j) {
            WindowVertex &v = quad[j];
            const auto place = effect.computeBezierPoint(wwi, {v.x() / frame.width(), v.y() / frame.height()});
            v.move(place.x - frame.x(), place.y - frame.y());
        }
    }
}
}

int main()
{
    long steps = 0, points = 0, stops = 0;
    double largest = 0;
    const auto check = [&](double before, double after) {
        ++points;
        const double off = std::abs(before - after);
        largest = std::max(largest, off);
        if (!(off < 1e-6) && ++differences < 10) {
            printf("differ: %f and %f in step %ld\n", before, after, steps);
        }
    };
    // As in the settings, from little to a lot.
    const std::array<std::array<double, 3>, 5> levels{{{0.15, 0.80, 0.10}, {0.10, 0.85, 0.10}, {0.06, 0.90, 0.10}, {0.03, 0.92, 0.20}, {0.01, 0.97, 0.25}}};
    for (int round = 0; round < 4000; ++round) {
        Original::WobblyWindowsEffect before;
        const auto &level = levels[roll(5)];
        const KWin::Facet::SheetSettings settings{level[0], level[1], level[2], roll(4) ? 0 : 0.5, roll(4) ? 1000. : 30., 0.5, roll(4) ? 0 : 0.5, roll(4) ? 1000. : 30., 0.5};
        before.m_stiffness = settings.stiffness, before.m_drag = settings.drag, before.m_move_factor = settings.moveFactor;
        before.m_xTessellation = before.m_yTessellation = 20;
        before.m_minVelocity = settings.minVelocity, before.m_maxVelocity = settings.maxVelocity, before.m_stopVelocity = settings.stopVelocity;
        before.m_minAcceleration = settings.minAcceleration, before.m_maxAcceleration = settings.maxAcceleration, before.m_stopAcceleration = settings.stopAcceleration;

        EffectWindow window{RectF(roll(0., 1000.), roll(0., 700.), roll(100., 1500.), roll(60., 1000.)), false};
        KWin::Facet::Sheet after = KWin::Facet::facet_sheet_new(window.frame);
        bool there = true;
        for (int drag = 1 + roll(3); drag > 0 && there; --drag) {
            window.resizing = roll(2);
            before.pointer = QPointF(window.frame.x() + roll(-0.1, 1.1) * window.frame.width(), window.frame.y() + roll(-0.1, 1.1) * window.frame.height());
            before.startMovedResized(&window);
            KWin::Facet::facet_sheet_grab(after, before.pointer.x(), before.pointer.y(), window.frame, window.resizing);
            const int sides = roll(16), moves = 5 + roll(30);
            for (int i = 0; there && i < 400; ++i) {
                if (i < moves) {
                    const double x = roll(-40., 40.), y = roll(-40., 40.);
                    if (window.resizing) {
                        window.frame.adjust(sides & 1 ? x : 0, sides & 2 ? y : 0, sides & 4 ? x : 0, sides & 8 ? y : 0);
                        window.frame.setWidth(std::max(window.frame.width(), 50.));
                        window.frame.setHeight(std::max(window.frame.height(), 50.));
                    } else {
                        window.frame.translate(x, y);
                    }
                    before.step(&window);
                    KWin::Facet::facet_sheet_follow(after, window.frame);
                } else if (i == moves && drag == 1) {
                    before.windows[&window].status = Original::WobblyWindowsEffect::Free;
                }
                ++steps;
                there = before.updateWindowWobblyDatas(&window, 10);
                const bool wobbling = KWin::Facet::facet_sheet_step(after, window.frame, 10, settings);
                if (!there) {
                    ++stops;
                    differences += wobbling;
                    break;
                }
                const auto &wwi = before.windows[&window];
                if (wobbling != wwi.wobblying && ++differences < 10) {
                    printf("differ: only one has come to rest in step %ld\n", steps);
                }
                for (int point = 0; point < 16; ++point) {
                    check(wwi.position[point].x, after.position[point].x);
                    check(wwi.position[point].y, after.position[point].y);
                }
                if (i % 16 == 0) {
                    WindowQuadList quads;
                    quads.append(KWin::WindowQuad::fromRect(RectF(QPointF(0, 0), window.frame.size())));
                    quads = quads.makeRegularGrid(1 + roll(20), 1 + roll(20));
                    WindowQuadList bent = quads;
                    Original::bend(before, wwi, window.frame, quads);
                    KWin::Facet::facet_sheet_bend(after, window.frame, bent.data(), bent.size());
                    for (int quad = 0; quad < quads.size(); ++quad) {
                        for (int corner = 0; corner < 4; ++corner) {
                            check(quads[quad][corner].x(), bent[quad][corner].x());
                            check(quads[quad][corner].y(), bent[quad][corner].y());
                        }
                    }
                }
            }
        }
    }
    printf("%ld steps, %ld numbers, %ld came to rest, largest difference %.1e, %d differ\n", steps, points, stops, largest, differences);

    printTimesHeader();
    Original::WobblyWindowsEffect before;
    const KWin::Facet::SheetSettings settings{0.01, 0.97, 0.25, 0, 1000, 0.5, 0, 1000, 0.5};
    before.m_stiffness = 0.01, before.m_drag = 0.97, before.m_move_factor = 0.25, before.m_xTessellation = before.m_yTessellation = 20;
    before.m_minVelocity = before.m_minAcceleration = 0, before.m_maxVelocity = before.m_maxAcceleration = 1000, before.m_stopVelocity = before.m_stopAcceleration = 0.5;
    EffectWindow window{RectF(100, 100, 1280, 800), false};
    before.pointer = QPointF(300, 105);
    before.startMovedResized(&window);
    KWin::Facet::Sheet after = KWin::Facet::facet_sheet_new(window.frame);
    KWin::Facet::facet_sheet_grab(after, 300, 105, window.frame, false);
    double x = 0;
    const auto shake = [&] {
        x = x > 300 ? 0 : x + 7;
        window.frame.moveLeft(100 + x);
    };
    printTimes("a step", nanoseconds([&] {
        shake();
        keep(before.updateWindowWobblyDatas(&window, 10));
    }), nanoseconds([&] {
        shake();
        keep(KWin::Facet::facet_sheet_step(after, window.frame, 10, settings));
    }));
    WindowQuadList quads;
    quads.append(KWin::WindowQuad::fromRect(RectF(0, 0, 1280, 800)));
    quads = quads.makeRegularGrid(20, 20);
    printTimes("bending 20 x 20 parts", nanoseconds([&] {
        WindowQuadList bent = quads;
        Original::bend(before, before.windows[&window], window.frame, bent);
        keep(bent);
    }), nanoseconds([&] {
        WindowQuadList bent = quads;
        KWin::Facet::facet_sheet_bend(after, window.frame, bent.data(), bent.size());
        keep(bent);
    }));
    return differences != 0;
}
