/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What mouse pointers are called, as rust/ffi/src/cursornames.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// Not terminated, and always there.
struct CursorName
{
    const char *data;
    size_t size;
};

extern "C" {
// Empty for a shape without a name.
CursorName facet_cursor_name(int shape);
// The same for a shape as programs number them.
CursorName facet_cursor_shape(uint32_t number);
// Returns how many names there are now at out. No pointer has more than 32.
size_t facet_cursor_alternatives(const char *name, size_t len, CursorName *out, size_t most);
}

}
