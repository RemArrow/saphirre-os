/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What goes on which layer of a display, as rust/ffi/src/planes.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/output.h"
#include "core/outputlayer.h"
#include "facet/view.h"

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

struct Slot
{
    uint32_t index;
    OutputLayerType kind;
    int lowest;
    int highest;
    int place;
    // Which of the sizes work on it. None means all.
    uint32_t firstSize;
    uint32_t sizes;
};
enum class Role {
    Scene,
    Cursor,
    Surface,
};
struct Part
{
    Role role;
    // Only matters if a layer has sizes
    RectF rect;
};
struct Use
{
    uint32_t slot;
    uint32_t part;
    Role role;
    bool under;
    uint32_t alphaBits;
};
enum class Attempt {
    Everything,
    SceneAndCursor,
    SceneOnly,
    Nothing,
};
struct Raster
{
    QPointF corner;
    double scale;
    QPoint offset;
    OutputTransform::Kind turn;
    QSize size;
};
struct Drawing
{
    Rect rect;
    QPointF hotspot;
    bool visible;
};
struct Format
{
    uint32_t index;
    uint32_t colorBits;
    uint32_t alphaBits;
    uint32_t pixelBits;
    bool floating;
};

extern "C" {
// Sorts the layers from top to bottom and returns how many may be used. They come first.
size_t facet_slots_sort(Slot *list, size_t count, bool overlays, bool cursor);
// Moves the layers and writes from bottom to top what goes on which. The parts are sorted from top to bottom, and the last
// one is the scene, also if it is there already. Returns 0 if nothing works.
size_t facet_slots_assign(Attempt attempt, const Part *parts, size_t partCount, Slot *list, size_t slotCount, const QSize *sizes, size_t sizeCount, const View &view, Use *out);
Attempt facet_slots_retry(const Use *uses, size_t count, bool again);

Rect facet_raster_place(const Raster &raster, const RectF &rect);
Drawing facet_raster_drawing(const Raster &raster, const RectF &rect, const QSize &border, const QPointF &hotspot, const QSize &mode);

// Sorts the formats that are good enough to the front, the best one first, and returns how many there are.
size_t facet_formats(Format *formats, size_t count, uint32_t alphaBits, bool accurate);
}

}
