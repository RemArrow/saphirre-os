// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_geometry::{Point, Rect, Transform};
use facet_scene::atlas::Pixels;
use facet_scene::view::{self, Mapping, View};

#[unsafe(no_mangle)]
extern "C" fn facet_device_rect(view: &View) -> Rect<i32> { view.device_rect() }

#[unsafe(no_mangle)]
extern "C" fn facet_scaled_rect(view: &View) -> Rect<i32> { view.scaled() }

#[unsafe(no_mangle)]
extern "C" fn facet_view_map(view: &View, r: &Rect<f64>, how: Mapping, whole: bool, turn: Transform, bounds: &Pixels) -> Rect<f64> {
    view.map(*r, how, whole, turn, *bounds)
}

#[unsafe(no_mangle)]
extern "C" fn facet_view_aligned(view: &View, r: &Rect<f64>, how: Mapping, inside: bool, shift_last: bool) -> Rect<i32> {
    view.aligned(*r, how, inside, shift_last)
}

#[unsafe(no_mangle)]
extern "C" fn facet_target_point(view: &View, p: &Point, whole: bool, turn: Transform, bounds: &Pixels) -> Point {
    view.target_point(*p, whole, turn, *bounds)
}

#[unsafe(no_mangle)]
extern "C" fn facet_projection_scale(size: &Pixels, offset: &[i32; 2]) -> Point { view::projection_scale(*size, *offset) }

/// # Safety
/// The layer offers `len` buffer sizes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_viewport(r: &Rect<f64>, scale: f64, sizes: *const Pixels, len: usize) -> Rect<f64> {
    view::viewport(*r, scale, unsafe { slice(sizes, len) })
}
