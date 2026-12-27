/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What panels leave free for windows, as rust/ffi/src/room.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"

#include <cstddef>

namespace KWin::Facet
{

struct Screen
{
    Rect pixels;
    RectF exact; // the same without rounding
};

// The strips that a panel needs along the edges of its screen, or empty ones.
struct Panel
{
    RectF left;
    RectF top;
    RectF right;
    RectF bottom;
    Screen screen;
};

// The edge is one of StrutArea.
struct Strip
{
    RectF place;
    int edge;
};

extern "C" {
RectF facet_room_beside(const Panel &panel, const RectF &area);
// Returns what is free of all screens together. There has to be room for all screens in free, and for four strips of each panel.
RectF facet_room(const RectF &desk, const Screen *screens, RectF *free, size_t len, const Panel *panels, size_t count, Strip *strips, size_t &used);
}

}
