/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Where vertices go in a buffer, as rust/ffi/src/vertices.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{
struct VertexRoom;
struct VertexCard
{
    void *context;
    size_t (*fence)();
    bool (*hasPassed)(size_t fence);
    bool (*wait)(size_t fence);
    void (*deleteFence)(size_t fence);
    void (*renew)(void *context, size_t size);
};
struct VertexPlace
{
    ptrdiff_t offset;
    size_t size;
    ptrdiff_t renew;
    bool startsOver;
};

extern "C" {
VertexRoom *facet_vertices_new();
void facet_vertices_free(VertexRoom *room);
// For buffers that stay mapped
ptrdiff_t facet_vertices_lasting(VertexRoom &room, size_t size, const VertexCard &card);
void facet_vertices_begin_frame(VertexRoom &room, const VertexCard &card);
bool facet_vertices_end_frame(VertexRoom &room, const VertexCard &card);
void facet_vertices_drop_fences(VertexRoom &room, const VertexCard &card);
// For those that get mapped
VertexPlace facet_vertices_mapped(VertexRoom &room, size_t size, bool isStatic);
void facet_vertices_unmapped(VertexRoom &room);
// For those that are written with a command
void facet_vertices_postponed(VertexRoom &room, size_t size);
VertexPlace facet_vertices_copied(VertexRoom &room, bool isStatic);
size_t facet_vertices_replaced(VertexRoom &room);

ptrdiff_t facet_vertices_written(const VertexRoom &room);

size_t facet_squares(size_t now, size_t wanted);
void facet_squares_corners(uint16_t *corners, size_t len);
}
}
