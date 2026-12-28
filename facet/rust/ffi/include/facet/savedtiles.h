/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Layouts of tiles in the settings, as rust/ffi/src/savedtiles.rs offers them. Both files must say the same.
*/
#pragma once

#include "core/rect.h"

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// Those inside of a tile come right after it, so that a list is a whole tree. The first one is the whole screen.
struct SavedTile
{
    double x; // each of them not a number if the settings don't say it
    double y;
    double width;
    double height;
    int direction; // as in Tile::LayoutDirection, -1 if it is no layout
    uint32_t inside; // how many of the next ones are inside, also those that are inside of others there
};

extern "C" {
// Hands over all tiles in the text at once, none if there is no layout. If the text is broken or empty, it says no and
// hands over what everybody starts with.
bool facet_saved_read(const char *text, size_t len, void *context, void (*take)(void *context, const SavedTile *list, size_t len));
void facet_saved_write(const SavedTile *list, size_t len, void *context, void (*take)(void *context, const char *text, size_t len));
// Where a tile goes in a layout, if there is a place, and what it leaves for the next ones once it's there.
bool facet_saved_place(const SavedTile &tile, int direction, const RectF &free, RectF &place);
RectF facet_saved_left_over(const RectF &free, int direction, const RectF &tile);
// How the last tile of a layout that isn't free gets what is left.
RectF facet_saved_last(const RectF &tile, int direction, const RectF &layout);
}

}
