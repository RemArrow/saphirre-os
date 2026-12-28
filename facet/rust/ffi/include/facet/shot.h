/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Single pictures for other programs, as rust/ffi/src/shot.rs offers them. Both files must say the same. The wishes are those of
    ScreenShotFlag.
*/
#pragma once

#include "core/rect.h"

#include <QSize>

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{
// Which part of the desktop is in the picture, and how large the picture is.
struct Shot
{
    RectF area;
    double scale;
    QSize size;
};

// The edges of a window: with its shadow, with its decoration, and only what the program draws itself.
struct ShotEdges
{
    RectF all;
    RectF frame;
    RectF inside;
};

extern "C" {
Shot facet_shot_screen(const RectF &area, double scale, uint32_t wishes);
// A part of the desktop, with the scales of all screens.
Shot facet_shot_part(const Rect &area, const double *scales, size_t count, uint32_t wishes);
Shot facet_shot_window(const ShotEdges &edges, bool decorated, double scale, uint32_t wishes);
// Whether there can be such a picture. Has to be asked before anything is allocated for it.
bool facet_shot_fits(const Shot &shot);
// The part of the desktop that another program asks for, with any numbers. Without one, area stays as it was.
bool facet_shot_asked(int32_t x, int32_t y, int32_t width, int32_t height, Rect &area);
bool facet_shot_has_shadow(uint32_t wishes);
}
}
