/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Visibility and scanout, as rust/ffi/src/scene/paint.rs sees them. Both files must say the same.
*/
#pragma once
#include "facet/region.h"
#include "facet/tree.h"

namespace KWin
{
class Region;
namespace Facet
{
struct Corner
{
    Item *owner;
    RectF bounds;
};
struct Buffer
{
    bool dma;
    uint32_t bits;
    int64_t interval;
};
template<typename R>
struct Parts
{
    const R *data;
    size_t count;
};
struct Source
{
    void *context;
    bool (*draws)(void *, Item *, bool holes);
    bool (*rounded)(Item *);
    bool (*clips)(Item *, const Corner &);
    Parts<RectF> (*opaque)(void *, Item *, const Corner &);
    Buffer (*surface)(Item *);
    bool (*black)(Item *);
    Parts<Rect> (*take)(void *, Item *);
    int64_t (*background)(Item *);
};
struct Request
{
    Item *root, *overlay, *cursor;
    ptrdiff_t limit;
    bool softwareCursor, blocked;
};
struct Phase
{
    Item *item;
    RawRegion<Rect> dirty, opaque;
    Rect bounds;
    bool transformed, translucent, draws;
    Region *dirtyOut, *opaqueOut;
};
struct Pass
{
    const Phase *windows;
    size_t count;
    void (*write)(Region *, const Rect *, size_t);
};

extern "C" {
RawAnswer<Rect> facet_opaque(const Links &, Source &, const View &, Item *, double opacity, bool translucent);
void facet_layers(const Links &, Source &, const View &, const Request &, void *list, void (*write)(void *, Item *const *, size_t));
RawAnswer<Rect> facet_damage(const Links &, Source &, const View &, const Pass &, Item *overlay, const RawRegion<Rect> &layer, const RawRegion<Rect> &damage);
RawAnswer<Rect> facet_cull(const Pass &, const RawRegion<Rect> &visible, const Rect &screen);
}
}
}
