// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{slice, slice_mut};
use facet_geometry::{Point, Rect};
use facet_scene::atlas::Pixels;
use facet_scene::planes::{self, Attempt, Format, Raster, Part, Drawing, Slot, Use};
use facet_scene::view::View;

/// # Safety
/// `slots` must point to `count` layers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_slots_sort(slots: *mut Slot, count: usize, overlays: bool, cursor: bool) -> usize {
    planes::sort(unsafe { slice_mut(slots, count) }, overlays, cursor)
}

/// # Safety
/// Each pointer must point to as many values as the number after it says, and `out` to as many as there are parts.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_slots_assign(
    attempt: Attempt, parts: *const Part, parts_len: usize, slots: *mut Slot, slots_len: usize, sizes: *const Pixels, sizes_len: usize, view: &View, out: *mut Use,
) -> usize {
    let (parts, slots) = unsafe { (slice(parts, parts_len), slice_mut(slots, slots_len)) };
    let (sizes, out) = unsafe { (slice(sizes, sizes_len), slice_mut(out, parts_len)) };
    planes::assign(attempt, parts, slots, sizes, view, out)
}

/// # Safety
/// `uses` must point to `count` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_slots_retry(uses: *const Use, count: usize, again: bool) -> Attempt { planes::retry(unsafe { slice(uses, count) }, again) }

#[unsafe(no_mangle)]
extern "C" fn facet_raster_place(raster: &Raster, rect: &Rect<f64>) -> Rect<i32> { raster.place(rect) }

#[unsafe(no_mangle)]
extern "C" fn facet_raster_drawing(raster: &Raster, rect: &Rect<f64>, border: &[i32; 2], hotspot: &Point, mode: &Pixels) -> Drawing {
    raster.drawing(rect, *border, *hotspot, *mode)
}

/// # Safety
/// `list` must point to `count` formats.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_formats(list: *mut Format, count: usize, alpha_bits: u32, accurate: bool) -> usize {
    planes::formats(unsafe { slice_mut(list, count) }, alpha_bits, accurate)
}
