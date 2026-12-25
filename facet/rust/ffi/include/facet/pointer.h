/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    As rust/ffi/src/pointer.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include <QVector2D>
#include <array>
#include <cstdint>

namespace KWin::Facet
{
struct Ring
{
    float radius, alpha;
};
enum class ButtonChange { Update, Press, Release };
struct Feedback
{
    int progress, color;
    QPointF scale, by;
};
using Circle = std::array<QVector2D, 80>;
using LensFrame = std::array<QVector2D, 24>;
using Arrow = std::array<QPointF, 6>;

extern "C" {
Ring facet_ring(float life, int count, float max, int time, bool press, int index);
float facet_ring_fade(int time, float life);
int facet_ring_spacing(float size, double pressure);
Rect facet_click_area(const QPointF &pos, float size, float line);
void facet_circle(float cx, float cy, float radius, float scale, Circle &vertices);
ButtonChange facet_button(bool down, bool before, bool held, int time, float life);
Rect facet_mark_area(const QPointF &a, const QPointF &b, int width);
void facet_arrow(const QPointF &head, const QPointF &tail, Arrow &out);
int facet_track(int state, bool toggle, bool matches);
double facet_arc_angle(int second, int millis);
Feedback facet_feedback(int progress, int elapsed);
QPointF facet_feedback_offset(const QPointF &cursor, int cursorSize, const QSize &icon, const RectF &screen, int progress, bool bouncing);
double facet_magnify(double zoom, double target, int elapsed, int64_t duration);
double facet_lens_target(double zoom, double delta);
Rect facet_lens(const QPointF &pos, const QSize &size, bool frame);
Rect facet_lens_source(const QPointF &pos, const QSize &size, double zoom);
void facet_lens_frame(const QPointF &pos, const QSize &size, double scale, LensFrame &vertices);
}
}
