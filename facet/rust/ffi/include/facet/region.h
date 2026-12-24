/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Regions, as rust/ffi/src/region.rs offers them. Both files must say the same.
*/
#pragma once

#include "core/rect.h"

#include <cstddef>
#include <type_traits>

namespace KWin::Facet
{

template<typename R>
struct RawRegion
{
    R bounds;
    const R *rects;
    size_t len;
};

enum class Kind {
    Empty,
    Left,
    Right,
    One,
    Many,
};

// The rectangles are only there until the same thread's next call.
template<typename R>
struct RawAnswer
{
    R bounds;
    const R *rects;
    size_t len;
    Kind kind;
};

template<typename T>
struct Margins
{
    T left;
    T top;
    T right;
    T bottom;
};

enum class Rounding {
    Nearest,
    In,
    Out,
};

static_assert(sizeof(Rect) == 4 * sizeof(int) && std::is_trivially_copyable_v<Rect> && std::is_standard_layout_v<Rect>);
static_assert(sizeof(RectF) == 4 * sizeof(double) && std::is_trivially_copyable_v<RectF> && std::is_standard_layout_v<RectF>);

#define FACET_REGION_FUNCTIONS(prefix, R, T) \
    RawAnswer<R> prefix##_united(const RawRegion<R> &left, const RawRegion<R> &right); \
    RawAnswer<R> prefix##_subtracted(const RawRegion<R> &left, const RawRegion<R> &right); \
    RawAnswer<R> prefix##_xored(const RawRegion<R> &left, const RawRegion<R> &right); \
    RawAnswer<R> prefix##_intersected(const RawRegion<R> &left, const RawRegion<R> &right); \
    bool prefix##_contains(const RawRegion<R> &region, const R &rect); \
    bool prefix##_contains_point(const RawRegion<R> &region, T x, T y); \
    bool prefix##_intersects_rect(const RawRegion<R> &region, const R &rect); \
    bool prefix##_intersects(const RawRegion<R> &left, const RawRegion<R> &right); \
    RawAnswer<R> prefix##_grown(const RawRegion<R> &region, const Margins<T> &by); \
    void prefix##_translate(R &bounds, R *rects, size_t len, T x, T y); \
    R prefix##_bounds_of(const R *rects, size_t len); \
    RawAnswer<R> prefix##_from_rects_sorted_by_y(const R *rects, size_t len); \
    RawAnswer<R> prefix##_from_unsorted_rects(const R *rects, size_t len);

extern "C" {
FACET_REGION_FUNCTIONS(facet_region, Rect, int)
FACET_REGION_FUNCTIONS(facet_regionf, RectF, double)

RawAnswer<RectF> facet_region_scaled(const RawRegion<Rect> &region, double x, double y);
RawAnswer<Rect> facet_region_scaled_and_rounded_out(const RawRegion<Rect> &region, double x, double y);
void facet_regionf_scale(RectF &bounds, RectF *rects, size_t len, double x, double y);
RawAnswer<Rect> facet_regionf_rounded(const RawRegion<RectF> &region, Rounding rounding);
}

#undef FACET_REGION_FUNCTIONS

}
