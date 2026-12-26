/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Moving and resizing windows with the pointer, as rust/ffi/src/drag.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include "utils/gravity.h"

#include <QSizeF>
#include <cstddef>

namespace KWin::Facet
{

struct DragField
{
    RectF area; // around all screens
    const RectF *screens;
    size_t screenCount;
    const RectF *struts;
    size_t strutCount;
    QSizeF visible; // how much of a title bar has to stay visible
};

struct DropTarget
{
    uint8_t tile; // as QuickTileMode
    bool maximize;
    bool passing; // another screen is right behind this edge
};

struct DropEdges
{
    bool tile;
    bool maximize;
    double corner;
};

// What happens to a window that someone pulls while something else holds it in place.
enum class Hold : uint8_t {
    Free, // nothing does
    Tile, // it leaves its tile
    Maximized, // it is maximized in fewer directions
};

struct ResizeStep
{
    Hold hold;
    uint8_t maximized; // as MaximizeMode
    RectF free; // its size when it isn't maximized
};

extern "C" {
RectF facet_drag_pull(const RectF &window, const QPointF &offset, const QPointF &pointer, Gravity::Kind gravity);
// Moves a window so that the pointer is at this place in it, from 0 to 1.
RectF facet_drag_hang(const RectF &window, const QPointF &offset, const QPointF &pointer);
RectF facet_drag_set_size(const RectF &window, const QSizeF &size, Gravity::Kind gravity);
RectF facet_drag_move_corner(const RectF &window, const QPointF &to, Gravity::Kind gravity);
// Both say whether there is a place, and write it.
bool facet_drag_moved(const DragField &field, const RectF &window, QPointF &place);
bool facet_drag_resized(const DragField &field, const RectF &window, Gravity::Kind gravity, const QSizeF &least, const QSizeF &most, QPointF &place);
DropTarget facet_drag_target(int x, int y, const RectF &area, const Rect *others, size_t len, const DropEdges &edges);
Gravity::Kind facet_drag_grip(const QPointF &at, const QSizeF &window);
ResizeStep facet_drag_resize_step(const RectF &to, const RectF &free, bool tiled, uint8_t maximized, Gravity::Kind gravity);
Hold facet_drag_move_step(const RectF &from, const RectF &to, bool tiled, uint8_t maximized);
}

}
