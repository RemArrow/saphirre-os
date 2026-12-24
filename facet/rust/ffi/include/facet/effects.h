/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Window layouts and movements. Keep in step with rust/ffi/src/effects.rs.
*/
#pragma once

#include "core/rect.h"

#include <cstddef>

namespace KWin::Facet
{

struct Border
{
    double left, top, right, bottom;
};

struct Layout
{
    double width, height;
    Border margin;
    double minLength, maxGap, maxScale, ideal, tolerance;
    bool columns;
};

struct Cell
{
    RectF frame;
    Border border;
};

extern "C" {
void facet_expo(const Layout &layout, Cell *cells, size_t len);
RectF facet_expo_move(const RectF &rect, const RectF &natural, double x, double y, double t);
}

}
