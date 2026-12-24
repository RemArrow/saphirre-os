/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Turned displays, as rust/ffi/src/transform.rs offers them. Both files must say the same.
*/
#pragma once

#include "core/output.h"
#include "facet/region.h"

namespace KWin::Facet
{

extern "C" {
OutputTransform::Kind facet_transform_inverted(OutputTransform::Kind transform);
OutputTransform::Kind facet_transform_then(OutputTransform::Kind first, OutputTransform::Kind second);

// These change x and y. The width and height are those of the display before it is turned.
void facet_transform_size(OutputTransform::Kind transform, int &x, int &y);
void facet_transform_sizef(OutputTransform::Kind transform, double &x, double &y);
void facet_transform_point(OutputTransform::Kind transform, int &x, int &y, int width, int height);
void facet_transform_pointf(OutputTransform::Kind transform, double &x, double &y, double width, double height);

Rect facet_transform_rect(OutputTransform::Kind transform, const Rect &rect, int width, int height);
RectF facet_transform_rectf(OutputTransform::Kind transform, const RectF &rect, double width, double height);
RawAnswer<Rect> facet_transform_region(OutputTransform::Kind transform, const RawRegion<Rect> &region, int width, int height);

// The images of the x and the y axis, two numbers each.
void facet_transform_axes(OutputTransform::Kind transform, float *axes);
}

}
