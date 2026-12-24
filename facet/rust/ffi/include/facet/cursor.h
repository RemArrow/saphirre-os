/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Cursor files, as rust/ffi/src/cursor.rs offers them. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

struct CursorImage
{
    uint32_t nominalSize;
    uint32_t width;
    uint32_t height;
    uint32_t hotspotX;
    uint32_t hotspotY;
    uint32_t delay;
    // Premultiplied ARGB, inside of the file that was passed in.
    const uint8_t *pixels;
    size_t bytes;
};

extern "C" void facet_cursor_load(const uint8_t *file, size_t len, uint32_t size, void *context, void (*add)(void *context, const CursorImage &image));

}
