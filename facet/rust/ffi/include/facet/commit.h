/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What a surface is like after a commit, as rust/ffi/src/commit.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/output.h"
#include "facet/region.h"

#include <QSizeF>

namespace KWin::Facet
{

// What the program said about its buffer.
struct Look
{
    RectF source; // empty for all of it
    QSizeF destination; // negative if the program leaves that open
    QSize buffer;
    int scale;
    OutputTransform::Kind turn;
    double programScale;
};

struct Shape
{
    RectF source; // in the buffer
    QSizeF size;
};

struct Colors
{
    int matrix; // YUVMatrixCoefficients
    bool limited;
    bool bright; // in high dynamic range
};

// Where a surface goes among those that belong to the same one.
struct Place
{
    bool above;
    size_t index;
};

extern "C" {
Shape facet_commit_shape(const Look &look);
// Which pixels of the buffer are new. The program may name them in the buffer, on the surface, or both.
RawAnswer<Rect> facet_commit_damage(const Look &look, const Shape &shape, const RawRegion<Rect> &pixels, const RawRegion<RectF> &surface);
// Where a surface of this size takes input, or hides what is behind it. The answer's right side is the whole surface.
RawAnswer<RectF> facet_commit_clip(const RawRegion<RectF> &area, double programScale, const QSizeF &size);
// What the colors of a buffer mean if its program doesn't say.
Colors facet_commit_colors(uint32_t format);
// The lists are without the surface that moves. The anchor is the one next to its new place, or the one in the middle that
// they all belong to. False if the anchor is somewhere else.
bool facet_commit_place(const void *below, size_t belowCount, const void *above, size_t aboveCount, const void *anchor, bool middle, bool inFront, Place &place);
}

}
