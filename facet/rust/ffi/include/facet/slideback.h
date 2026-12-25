/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    As rust/ffi/src/slideback.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include <cstddef>

namespace KWin {
template<typename T> class Motion;
}

namespace KWin::Facet
{
enum class SlideAction { Leave, Raise, Slide, Lower };
struct SlideWindow
{
    RectF frame;
    Rect at;
    bool eligible, dock, above;
    SlideAction action = SlideAction::Leave;
    bool extra = false;
};
struct SlideGeometry
{
    QPointF pos, size;
};

extern "C" {
void facet_slide_motion(Motion<QPointF> &motion, const QPointF &pos, double factor, bool scale);
void facet_slide_advance(Motion<QPointF> &motion, int time);
void facet_slide_scalar(Motion<double> &motion, int time);
bool facet_slide_step(Motion<QPointF> &motion, int time, bool scale, bool animate);
bool facet_slide_move(Motion<QPointF> &pos, Motion<QPointF> &scale, const QPointF &target, const QPointF &size);
SlideGeometry facet_slide_geometry(const RectF &frame, const QPointF &pos, const QPointF &scale);
QPointF facet_slide_scale(const RectF &frame, const QPointF &size);
Rect facet_slide_destination(const Rect &under, const Rect &over);
bool facet_slide_usable(bool normal, bool dialog, bool above, bool deleted, bool minimized);
void facet_slide_cover(const Rect &group, const RectF &active, SlideWindow *windows, size_t count, size_t first, bool returning);
}
}
