/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Round corners, as rust/ffi/src/scene/paint.rs offers them. Both files must say the same.
*/
#pragma once
#include "facet/region.h"

namespace KWin::Facet
{
struct Round
{
    double topLeft, topRight, bottomRight, bottomLeft;
};

extern "C" {
bool facet_round_clips(const Round &, const RectF &rect, const RectF &bounds);
RawAnswer<RectF> facet_round_clip(const Round &, const RawRegion<RectF> &region, const RectF &bounds);
}
}
