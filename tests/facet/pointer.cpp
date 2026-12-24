// Pointer effects from git against the Rust border. Mouse Mark passed the bottom right as
// a size. Use two points for the reference on integer strokes. Fractional strokes are rounded
// out in Rust. Skip the tablet loop (its step can be zero) and check the step directly.
// Track Mouse now also tolerates missing images.
#include <QtGui>
#include "compare.h"
#include "facet/pointer.h"

using namespace KWin;
using namespace std::chrono_literals;
struct MouseClickMouseEvent { int m_time; bool m_press; QPoint m_pos; };
struct MouseClickEffect
{
    float m_ringLife, m_ringMaxSize, m_lineWidth;
    int m_ringCount;
    float computeRadius(const MouseClickMouseEvent *, int);
    float computeAlpha(const MouseClickMouseEvent *, int);
    bool isPressed(Qt::MouseButtons, Qt::MouseButtons, Qt::MouseButtons);
    bool isReleased(Qt::MouseButtons, Qt::MouseButtons, Qt::MouseButtons);
};
#include "click.inc"
struct MouseMarkEffect
{
    using Mark = QList<QPointF>;
    static Mark createArrow(QPointF, QPointF);
};
#include "arrow.inc"
struct MagnifierEffect
{
    QSize m_magnifierSize;
    Rect magnifierArea(QPointF) const;
    Rect visibleArea(QPointF) const;
};
#include "lens.inc"
struct StartupFeedbackEffect
{
    int m_cursorSize, m_progress;
    enum { BouncingFeedback, BlinkingFeedback } m_type;
    QPointF cursor;
    QSize icon;
    QPointF cursorPos() const { return cursor; }
    QSize feedbackIconSize() const { return icon; }
    auto workspace() const { return this; }
    auto outputAt(QPointF) const { return this; }
    RectF geometryF() const { return RectF(-1240, 30, 1240, 850); }
    QPointF feedbackOffset() const;
};
#include "offset.inc"
static void check(bool same, const char *what)
{
    if (!same && ++differences <= 8) printf("differs: %s\n", what);
}
static auto circle(float cx, float cy, float r, double factor)
{
    struct { double value; double scale() const { return value; } } viewport{factor};
#include "circle.inc"
    return verts;
}

int main()
{
    for (int i = 0; i < 100000; ++i) {
        const QPointF pos(roll(3000) - 1500, roll(1600) - 800), pos2 = roll(25) ? QPointF(roll(3000) - 1500, roll(1600) - 800) : pos;
        const int width = 1 + roll(15);
#include "mark.inc"
        check(repaint == Facet::facet_mark_area(pos, pos2, width), "stroke");
        auto arrow = MouseMarkEffect::createArrow(pos, pos2);
        Facet::Arrow other;
        Facet::facet_arrow(pos, pos2, other);
        check(std::equal(other.begin(), other.end(), arrow.begin(), arrow.end()), "arrow");

        const float m_ringLife = 1 + roll(1000), m_ringMaxSize = 1 + roll(80), m_lineWidth = roll(0.0, 10.0);
        MouseClickEffect mouse{m_ringLife, m_ringMaxSize, m_lineWidth, 1 + roll(6)};
        MouseClickMouseEvent event{roll(1100), bool(roll(2)), pos.toPoint()}, *click = &event;
        int index = roll(mouse.m_ringCount);
        const auto ring = Facet::facet_ring(m_ringLife, mouse.m_ringCount, m_ringMaxSize, event.m_time, event.m_press, index);
        check(ring.alpha == mouse.computeAlpha(click, index) && ring.radius == mouse.computeRadius(click, index), "ring");
        const bool down = roll(2), before = roll(2), held = roll(2);
        const auto button = Qt::LeftButton, now = down ? button : Qt::NoButton, old = before ? button : Qt::NoButton;
        using Change = Facet::ButtonChange;
        const auto expected = mouse.isPressed(button, now, old) ? Change::Press : mouse.isReleased(button, now, old) && (!held || event.m_time > m_ringLife) ? Change::Release : Change::Update;
        check(expected == Facet::facet_button(down, before, held, event.m_time, m_ringLife), "button");
        struct { double m_pressure; } tool{roll(3) ? roll(0.0, 1.0) : 1.0};
        Rect dirtyRegion;
#include "rings.inc"
        check(frameAlpha == Facet::facet_ring_fade(event.m_time, m_ringLife) && std::max(1, step) == Facet::facet_ring_spacing(m_ringMaxSize, tool.m_pressure), "fade or spacing");
        check(dirtyRegion == Facet::facet_click_area(pos, m_ringMaxSize, m_lineWidth), "click area");
        const double scale = roll(0.5, 3.0);
        auto points = circle(pos.x(), pos.y(), ring.radius, scale);
        Facet::Circle vertices;
        Facet::facet_circle(pos.x(), pos.y(), ring.radius, scale, vertices);
        check(std::equal(vertices.begin(), vertices.end(), points.begin(), points.end()), "circle");

        const QPointF cursor = pos + QPointF(roll(-1.0, 1.0), roll(-1.0, 1.0));
        const QSize size(roll(900), roll(900));
        MagnifierEffect lens{size};
        const Rect area = lens.magnifierArea(cursor);
        check(area == Facet::facet_lens(cursor, size, false) && lens.visibleArea(cursor) == Facet::facet_lens(cursor, size, true), "areas");
        const double zoom = roll(1.0, 100.0), m_targetZoom = roll(1.0, 100.0);
        double m_zoom = zoom;
        int time = roll(600);
        auto animationTime = [](auto t) { return t; };
#include "frame.inc"
        Facet::LensFrame framePoints;
        Facet::facet_lens_frame(cursor, size, scale, framePoints);
        check(std::equal(framePoints.begin(), framePoints.end(), verts.begin(), verts.end()), "frame");
        check(m_zoom == Facet::facet_magnify(zoom, m_targetZoom, time, 500) && srcArea.toRect() == Facet::facet_lens_source(cursor, size, m_zoom), "source or zoom");

        int m_progress = roll(500), m_frame;
        const auto feedback = Facet::facet_feedback(m_progress, time);
#include "bounce.inc"
        check(m_progress == feedback.progress && FRAME_TO_BLINKING_COLOR[m_frame] == feedback.color, "blink");
        check(transform == QTransform().scale(feedback.scale.x(), feedback.scale.y()).translate(feedback.by.x(), feedback.by.y()), "squeeze");
        StartupFeedbackEffect startup{roll(80), m_progress, roll(2) ? StartupFeedbackEffect::BouncingFeedback : StartupFeedbackEffect::BlinkingFeedback, cursor, size};
        check(startup.feedbackOffset() == Facet::facet_feedback_offset(cursor, startup.m_cursorSize, size, startup.geometryF(), m_progress, !startup.m_type), "bounce");

        enum class State { ActivatedByModifiers, ActivatedByShortcut, Inactive };
        const int initial = roll(3), modifiers = roll(4), m_modifiers = roll(4);
        State m_state = State(initial);
        QTime t(0, 0, roll(60), roll(1000));
        float m_angle;
#include "toggle.inc"
        check(m_angle == float(Facet::facet_arc_angle(t.second(), t.msec())) && int(m_state) == Facet::facet_track(initial, true, false), "toggle");
        m_state = State(initial);
#include "track.inc"
        check(int(m_state) == Facet::facet_track(initial, false, modifiers == m_modifiers), "track");
    }
    printf("100000 clicks, marks, lenses, bounces and rotating arcs: %d differ\n", differences);
    printTimesHeader();
    Facet::Circle vertices;
    printTimes("click circle", nanoseconds([] { keep(circle(15, 27, 30, 1.25)); }), nanoseconds([&] { Facet::facet_circle(15, 27, 30, 1.25, vertices); keep(vertices); }));
    return differences != 0;
}
