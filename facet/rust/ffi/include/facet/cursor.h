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

// Something in the folder of a theme
struct ThemeFile
{
    const char *name;
    size_t nameLen;
    // What a link points to, if that is in the same folder
    const char *target;
    size_t targetLen;
    bool isLink;
    bool hasTarget;
};

// A picture that metadata.json lists. See rust/cursor/src/theme.rs.
struct CursorDrawing
{
    const char16_t *file;
    size_t fileLen;
    double nominalSize;
    double hotspotX;
    double hotspotY;
    int32_t delay;
};

struct CursorDrawn
{
    double scale;
    int32_t width;
    int32_t height;
};

struct Theme;

extern "C" {
void facet_cursor_load(const uint8_t *file, size_t len, uint32_t size, void *context, void (*add)(void *context, const CursorImage &image));

Theme *facet_theme_new();
void facet_theme_free(Theme *theme);
// Calls add with the place in the list for everything that has a file of its own.
void facet_theme_add(Theme &theme, const ThemeFile *files, size_t len, void *context, void (*add)(void *context, size_t index));
// The number of the file for a name, counted in the order in which they were added, or -1.
ptrdiff_t facet_theme_find(const Theme &theme, const char *name, size_t len);
bool facet_theme_is_empty(const Theme &theme);
// Calls add for every picture until that returns false. Returns false then, or if the file is broken.
bool facet_theme_drawings(const char *file, size_t len, void *context, bool (*add)(void *context, const CursorDrawing &drawing));
// Returns false if the pictures of a cursor get too large. They all share used, which begins with 0.
bool facet_theme_drawn(int32_t width, int32_t height, double nominalSize, int32_t wantedSize, double ratio, uint64_t &used, CursorDrawn &drawn);
}

}
