/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    As rust/ffi/src/screen.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include <cstddef>
#include <cstdint>

namespace KWin {
struct GLVertex2D;
}

namespace KWin::Facet
{
struct Rotation
{
    RectF area;
    double angle;
    QPointF center;
};
struct Blur
{
    int iterations, offset, expand;
};
struct Background
{
    Rect area, scaled, device;
    double scale;
};
// Only there until the same thread's next call.
struct Vertices
{
    const GLVertex2D *data;
    size_t len;
};
struct Counter
{
    Rect area;
    uint32_t maximum;
    int frames;
    bool update;
};

extern "C" {
double facet_screen_angle(int current, int old);
Rotation facet_screen_rotate(const RectF &old, const RectF &newArea, double angle, double t);
void facet_screen_vertices(const RectF &area, double scale, GLVertex2D *vertices); // six
Blur facet_blur(int strength);
QSize facet_blur_texture(const QSize &size, uint32_t level);
QPointF facet_half_pixel(const QSize &size);
bool facet_should_blur(bool desktop, bool fullscreen, bool forced, bool transformed, const QPointF &scale, const QPointF &by);
Rect facet_blur_box(const RectF &frame, const QPointF &scale, const QPointF &by, double device, const Rect &background);
void facet_saturation(int value, float (&matrix)[16]);
Vertices facet_blur_vertices(const Background &background, const RectF *shape, size_t shapeLen, const Rect *clips, size_t clipsLen, bool everywhere);
Counter facet_frame_counter(const RectF &view, uint32_t refresh, int frames, int64_t elapsed);
double facet_view_progress(int border, const QPointF &delta);
// The closest view on one side of another one, or -1. The side is that of Qt::Edge.
ptrdiff_t facet_view_next(const Rect *views, size_t count, const Rect &from, uint32_t side);
}
}
