/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Coordinates, as rust/ffi/src/scene/view.rs offers them. Both files must say the same.
*/
#pragma once
#include "core/rect.h"

namespace KWin::Facet
{
struct View
{
    RectF rect;
    double scale;
    QPoint offset;
};
struct Display
{
    View view;
    uint32_t refresh;
};
enum class Mapping { ToDevice, FromDevice, ToTexture, ToTarget };

extern "C" {
Rect facet_device_rect(const View &view);
Rect facet_scaled_rect(const View &view);
RectF facet_view_map(const View &view, const RectF &rect, Mapping how, bool whole = false, int turn = 0, const QSize &bounds = {});
Rect facet_view_aligned(const View &view, const RectF &rect, Mapping how, bool inside = false, bool shiftLast = false);
QPointF facet_target_point(const View &view, const QPointF &point, bool whole, int turn = 0, const QSize &bounds = {});
QPointF facet_projection_scale(const QSize &size, const QPoint &offset);
RectF facet_viewport(const RectF &rect, double scale, const QSize *sizes, size_t count);
}
}
