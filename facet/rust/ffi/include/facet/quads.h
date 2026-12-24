/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Parts of windows for effects, as rust/ffi/src/quads.rs offers them. Both files must say the same.
*/
#pragma once

#include "scene/itemgeometry.h"

#include <cstddef>
#include <type_traits>

namespace KWin::Facet
{

static_assert(sizeof(WindowQuad) == 16 * sizeof(double) && std::is_trivially_copyable_v<WindowQuad>);

// The quads are only there until this thread's next call.
struct RawQuads
{
    const WindowQuad *quads;
    size_t len;
};

extern "C" {
void facet_quad_part(const WindowQuad &quad, double left, double top, double right, double bottom, WindowQuad &out);
RawQuads facet_quads_grid(const WindowQuad *quads, size_t len, double width, double height);
RawQuads facet_quads_regular_grid(const WindowQuad *quads, size_t len, int columns, int rows);
RawQuads facet_quads_split(const WindowQuad *quads, size_t len, double at, bool vertical);
}

}
