/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Colors for people who see some of them less, as rust/ffi/src/sight.rs offers them. Both files must say the same.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{
struct ColorSight
{
    uint32_t kind;
    float strength;
};

extern "C" {
// From the settings: 0 is red, 1 green, 2 blue and 3 no colors at all.
ColorSight facet_sight(uint32_t kind, float strength);
bool facet_sight_same(ColorSight a, ColorSight b);
// What somebody sees of each color, in rows. Returns false if there are none to mix.
bool facet_sight_matrix(ColorSight sight, float (&matrix)[9]);
double facet_sight_saturation(ColorSight sight, double saturation);
}
}
