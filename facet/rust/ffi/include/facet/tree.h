/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Borrowed item trees, as rust/ffi/src/scene/tree.rs sees them. Both files must say the same.
*/
#pragma once
#include "facet/view.h"

namespace KWin
{
class Item;

namespace Facet
{
struct Step
{
    Item *parent;
    QPointF position;
    bool transformed;
};
struct Node
{
    RectF bounds;
    QSizeF size;
    double opacity;
    bool visible, explicitVisible, effects;
};
struct Matrix
{
    double data[9];
};
struct Children
{
    Item *const *data;
    size_t count;
};
enum class Space { Parent, Local, Pixels, Scene, FromScene };

// The pointers and lists are borrowed until the call returns. No signals during a walk.
struct Links
{
    Step (*step)(const Item *);
    Node (*node)(const Item *);
    Children (*children)(const Item *, bool sorted);
    int (*z)(const Item *);
    Matrix (*matrix)(const Item *, bool scene);
    void (*cache)(Item *, const Matrix &);
    RectF (*map)(const Item *, Space, const RectF &, double scale);
};
extern const Links tree;

enum class Change { Position, Size, Transform, Opacity, Order, Visibility, Border };
enum class Damage { None, Move, Rect, Bounds, Scene, Frame };
enum class Destination { Skip, Schedule, Item, Scene };
struct Update
{
    Damage before, after;
    bool transform, parentBounds, bounds;
};

extern "C" {
RectF facet_item_bounds(const Links &, const Item *);
RectF facet_item_parent_bounds(const Links &, const Item *);
void facet_item_transforms(const Links &, Item *);
RectF facet_item_scene(const Links &, const Item *, const RectF &, bool inverse);
RectF facet_item_view(const Links &, const Item *, const RectF &, double scale);
Rect facet_item_painted(const Links &, const Item *, const RectF &, const View &);
bool facet_item_visible(const Links &, const Item *);
bool facet_item_contents(const Links &, const Item *);
bool facet_item_ancestor(const Links &, const Item *, const Item *other);
bool facet_item_scanout(const Links &, const Item *);
void facet_item_sort(const Links &, Item **items, size_t count);
bool facet_item_stack(Item **items, size_t count, Item *item, Item *sibling, bool after);
Update facet_item_update(Change change, bool visible);
Destination facet_item_destination(Damage damage, bool draws, bool hole, bool moves);
size_t facet_item_primary(const Links &, const Item *, const RectF &, const Display *, size_t count);
}
}
}
