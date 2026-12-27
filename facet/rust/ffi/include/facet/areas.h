/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Regions at another place, as rust/ffi/src/scene/areas.rs offers them. Both files must say the same.
*/
#pragma once

#include "facet/region.h"
#include "facet/view.h"

namespace KWin
{
class Item;
}

namespace KWin::Facet
{
struct Links;
extern "C" {
RawAnswer<Rect> facet_region_aligned(const View &view, const RawRegion<Rect> &region, Mapping how, bool inside = false, bool shiftLast = false);
RawAnswer<Rect> facet_region_target(const View &view, const RawRegion<Rect> &region, Mapping how, int turn = 0, const QSize &bounds = {});
RawAnswer<Rect> facet_item_painted_region(const Links &, const Item *, const RawRegion<RectF> &region, const View &view);
}
}
