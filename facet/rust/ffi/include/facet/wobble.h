/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Wobbly windows, as rust/ffi/src/wobble.rs and rust/effects/src/wobble.rs offer them. They must say the same.
*/
#pragma once

#include "core/rect.h"
#include "scene/itemgeometry.h"

#include <cstddef>

namespace KWin::Facet
{

struct SheetPoint
{
    double x;
    double y;
};

// Only Rust looks inside.
struct Sheet
{
    SheetPoint position[16];
    SheetPoint velocity[16];
    bool held[16];
    bool loose[4];
    RectF before;
};

struct SheetSettings
{
    double stiffness;
    double drag;
    double moveFactor;
    double minVelocity;
    double maxVelocity;
    double stopVelocity;
    double minAcceleration;
    double maxAcceleration;
    double stopAcceleration;
};

extern "C" {
Sheet facet_sheet_new(const RectF &window);
// The pointer takes hold of the window.
void facet_sheet_grab(Sheet &sheet, double x, double y, const RectF &window, bool resizing);
// The window has been moved or resized to there.
void facet_sheet_follow(Sheet &sheet, const RectF &window);
// Returns false once everything has come to rest.
bool facet_sheet_step(Sheet &sheet, const RectF &window, double milliseconds, const SheetSettings &settings);
// Coordinates start at the window's top left. Returns the area that the quads and the window cover.
RectF facet_sheet_bend(const Sheet &sheet, const RectF &window, WindowQuad *quads, size_t len);
}

}
