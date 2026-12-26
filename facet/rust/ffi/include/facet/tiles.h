/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Tiles and their neighbours, as rust/ffi/src/tiles.rs offers it. Both files must say the same.
    Directions have the values of Tile::LayoutDirection, -1 for no parent. Edges have those of Qt::Edge.
*/
#pragma once

#include "core/rect.h"
#include "utils/gravity.h"

#include <QSizeF>

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

struct TileLayout
{
    RectF rect;
    int direction = -1;
    int count = 0;
};
struct TileCandidate
{
    RectF absolute;
    bool layout;
};
// What becomes of a tile while its neighbours answer one after the other.
struct TileResize
{
    RectF rect;
    bool allowed;
    bool neighbours;
};
struct TileSplit
{
    RectF first;
    RectF second;
    bool sibling;
    bool pair;
};
struct QuickSplits
{
    double x;
    double y;
    bool horizontal;
    bool vertical;
};

extern "C" {
RectF facet_tile_constrain(const RectF &rect, const QSizeF &minimum);
RectF facet_tile_relative(const RectF &rect, const RectF &output, double padding);
RectF facet_tile_absolute(const RectF &rect, const RectF &area, bool inScreen);
RectF facet_tile_window(const RectF &rect, const RectF &area, const RectF &output, double padding);
int facet_tile_anchors(const RectF &rect, double padding);
bool facet_tile_supports(const RectF &rect, Gravity::Kind gravity, bool root, int direction);
RectF facet_tile_drag(const RectF &rect, const RectF &output, double padding, Gravity::Kind gravity, double x, double y);
RectF facet_tile_resize(const RectF &rect, const RectF &output, double delta, int edge);
ptrdiff_t facet_tile_pick(const TileCandidate *tiles, size_t len, double x, double y, double outputWidth);

int facet_tile_neighbour(int index, int count, int direction, int edge);
TileResize facet_tile_begin(const RectF &current, const RectF &target, const QSizeF &minimum, const TileLayout &parent, bool locked);
int facet_tile_next(const TileResize &resize, const RectF &current, int after);
bool facet_tile_offer(const TileResize &resize, int edge, RectF &other, const QSizeF &minimum);
void facet_tile_accept(TileResize &resize, int edge, const RectF *other);
RectF facet_tile_fit(const RectF &child, const RectF &parent, int direction);
bool facet_tile_stretch(RectF &child, const RectF &parent, int direction, bool first, bool locked);
bool facet_tile_move(RectF &rect, int direction, const QSizeF &output, double dx, double dy);
TileSplit facet_tile_split(const RectF &rect, const TileLayout &parent, const RectF &last, int direction);
bool facet_tile_fill(const RectF &gap, int direction, bool before, bool both, RectF &neighbour);

// The eight quick tiles by number, in the order they are made. The mode is a QuickTileMode.
int facet_quick_for_mode(int mode);
// Without sides that contradict each other, and what a shortcut makes of the mode before.
int facet_quick_sane(int mode);
int facet_quick_combined(int pressed, int old);
// On the next screen in one direction or in both.
int facet_quick_mirrored(int mode, bool sideways, bool vertical);
// The edge at the side of a mode, or 0.
int facet_quick_edge(int mode);
int facet_quick_for_border(int border);
int facet_quick_initial(int index, RectF &rect);
double facet_quick_limit(double split, const QSizeF &minimum, bool horizontal);
bool facet_quick_adjust(int index, RectF &rect, bool horizontal, double split);
QuickSplits facet_quick_relayout(int index, const RectF &rect);
QuickSplits facet_quick_reset(uint32_t occupied);
}

}
