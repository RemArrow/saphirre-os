/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Where windows go, as rust/ffi/src/placement.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include "utils/gravity.h"

#include <cstddef>

namespace KWin::Facet
{

// Another window, and how bad it is to cover it.
struct Other
{
    RectF frame;
    int weight;
};

struct Stagger
{
    int x = 24;
    int y = 48;
};

enum class Side {
    Left,
    Right,
    Up,
    Down,
};

// How close things have to be to pull a window towards them.
struct Zones
{
    double border;
    double window;
    double center;
    bool onlyBeyond;
};

extern "C" {
void facet_place_smart(double width, double height, const RectF &area, const Other *others, size_t len, int &x, int &y);
// The other windows start with the one at the bottom. x and y are how far to move at a time.
RectF facet_place_cascade(const RectF &window, const RectF &area, double x, double y, const Other *others, size_t len);
void facet_place_staggered(Stagger &stagger, double width, double height, const Rect &area, int &x, int &y);
// The second area is on the screen behind the edge that the window goes to.
double facet_place_pack(const RectF &window, const RectF &area, const RectF &beyond, const Other *others, size_t len, Side side, double from, bool before);
void facet_snap_position(const RectF &window, const RectF &area, const RectF *others, size_t len, const Zones &zones, double adjust, bool maximizedX, bool maximizedY, bool unrestricted, double &x, double &y);
RectF facet_snap_size(const RectF &window, const RectF &area, const RectF *others, size_t len, const Zones &zones, Gravity::Kind gravity);
}

}
