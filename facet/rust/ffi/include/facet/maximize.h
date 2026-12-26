/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Where maximized windows go, as rust/ffi/src/maximize.rs offers it. Both files must say the same.
    Directions are a MaximizeMode, where the bits that mean nothing don't matter.
*/
#pragma once

#include "core/rect.h"

#include <QSizeF>
#include <cstdint>

namespace KWin::Facet
{

struct MaximizeStep
{
    RectF to;
    bool search; // it needs a free place, and only the size of "to" counts
};

struct Oversize
{
    uint8_t maximized;
    bool fit; // it wants to be too large, so it is made to fit
};

extern "C" {
// The edges of "held" in these directions, and those of "free" in the others.
RectF facet_maximize_mix(const RectF &free, const RectF &held, uint8_t directions);
// "saved" is where the window was before, or empty. A size of 0 in the result is up to the program.
RectF facet_maximize_wayland(const RectF &window, const RectF &area, const RectF &saved, const QSizeF &least, uint8_t before, uint8_t now);
MaximizeStep facet_maximize_x11(const RectF &window, const RectF &wanted, const RectF &area, const RectF &saved, uint8_t before, uint8_t now);
// For a new window that is larger than the area. "inside" is without its frame, "asked" what the program wants anyway.
Oversize facet_maximize_oversize(const QSizeF &window, const QSizeF &inside, const QSizeF &area, const QSizeF &screen, const QSizeF &all, uint8_t asked);
}

}
