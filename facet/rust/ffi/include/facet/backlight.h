/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Which backlight belongs to which display, as rust/ffi/src/backlight.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>

namespace KWin::Facet
{

// A display or a backlight.
struct Lit
{
    bool internal;
    bool cable; // of a display: may be set by DDC/CI, of a backlight: works by DDC/CI
    const char *edid; // of a display: empty if it is not valid, of a backlight: the beginning of its display's
    size_t len;
};

extern "C" {
// Writes the number of its display for each backlight to found, or -1.
void facet_backlight_assign(const Lit *displays, size_t count, const Lit *backlights, ptrdiff_t *found, size_t len);
}

}
