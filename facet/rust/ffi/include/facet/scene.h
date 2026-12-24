/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What is on the screen, as parts for the graphics card, as rust/ffi/src/scene.rs offers it. Both files must say the same.
*/
#pragma once

#include "scene/atlas.h"
#include "scene/itemgeometry.h"

#include <cstddef>
#include <cstdint>
#include <type_traits>

namespace KWin::Facet
{

static_assert(sizeof(GLVertex2D) == 4 * sizeof(float) && sizeof(WindowQuad) == 16 * sizeof(double));
static_assert(sizeof(Atlas::Sprite) == 5 * sizeof(int) && offsetof(Atlas::Sprite, rotated) == 4 * sizeof(int));

// The vertices are only there until this thread's next call.
struct RawMesh
{
    const GLVertex2D *vertices;
    size_t len;
};

struct AtlasUpload
{
    // In the picture. Reaches one pixel over its edges where the part touches them.
    Rect source;
    // In the atlas.
    Rect target;
    bool rotated;
};

extern "C" {
void facet_scene_quad(const RectF &place, const Rect &picture, bool rotated, WindowQuad &out);
// These two write up to eight quads and return how many. The sizes are in the order of Shadow::ShadowElements, the radii go
// clockwise from the top left.
size_t facet_scene_shadow(const RectF &outer, const QSizeF *sizes, WindowQuad *out);
size_t facet_scene_outline(const QSizeF &size, double thickness, const double *radii, WindowQuad *out);

// Two triangles are six vertices.
void facet_mesh_vertex(const WindowVertex &corner, double scale, bool snap, GLVertex2D &out);
void facet_mesh_whole(const WindowQuad &quad, double scale, bool snap, GLVertex2D *out);
void facet_mesh_part(const WindowQuad &quad, const RectF &part, double scale, GLVertex2D *out);
RawMesh facet_mesh_clipped(const WindowQuad *quads, size_t quadsLen, const Rect *clips, size_t clipsLen, const QPointF &shift, double scale);

QSize facet_atlas_layout(const QSize *pictures, size_t len, Atlas::Sprite *sprites);
AtlasUpload facet_atlas_upload(const Atlas::Sprite &sprite, const QSize &picture, const Rect &part);
// Writes the pixels of the target. The stride is in pixels.
void facet_atlas_copy(const AtlasUpload &upload, const QSize &picture, const uint32_t *pixels, size_t stride, uint32_t *out);
}

}
