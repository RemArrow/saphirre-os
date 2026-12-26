/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What stays inside which area, as rust/ffi/src/area.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"

namespace KWin::Facet
{

// Holds the pointer at the edge of a screen. Only Rust looks inside.
struct Barrier
{
    double pushedX = 0;
    double pushedY = 0;
    int kind = 0;
};

extern "C" {
RectF facet_area_keep_inside(const RectF &window, const RectF &area);
// The area that a window of this size may use if it is enough to see 100 pixels of it.
RectF facet_area_partly_visible(const RectF &area, double width, double height);
RectF facet_area_keep_reachable(const RectF &window, const RectF &screen);
RectF facet_area_carry_over(const RectF &window, const RectF &oldArea, const RectF &newArea);
RectF facet_area_above_keyboard(const RectF &window, const RectF &keyboard, const RectF &area);
void facet_pointer_confine(double &x, double &y, const RectF &screen);
bool facet_pointer_near_corner(double x, double y, const RectF &screen, double distance);
void facet_barrier_release(Barrier &barrier);
// The pointer is held at x and y on its way to the target, and both become where it ends up.
void facet_barrier_push(Barrier &barrier, double targetX, double targetY, double &x, double &y, int kind, double strength, double seconds);
}

}
