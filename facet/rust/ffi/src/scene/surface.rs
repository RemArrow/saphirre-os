// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_geometry::quads::Quad;
use facet_geometry::{Point, Rect};
use facet_scene::Size;
use facet_scene::surface::{self, Surface, Window};

#[unsafe(no_mangle)]
extern "C" fn facet_surface_damage(surface: &Surface, r: &Rect<i32>) -> Rect<i32> { surface.damage(*r) }

#[unsafe(no_mangle)]
extern "C" fn facet_surface_padding(surface: &Surface, scale: f64, out: &mut [i32; 2]) { *out = surface.padding(scale); }

#[unsafe(no_mangle)]
extern "C" fn facet_surface_quad(surface: &Surface, r: &Rect<f64>, out: &mut Quad) { *out = surface.quad(*r); }

#[unsafe(no_mangle)]
extern "C" fn facet_window_visible(window: &Window) -> bool { window.visible() }

#[unsafe(no_mangle)]
extern "C" fn facet_window_suspend(visible: bool, asleep: bool, offscreen: bool) -> bool { surface::suspend(visible, asleep, offscreen) }

#[unsafe(no_mangle)]
extern "C" fn facet_window_force(counts: &mut [i32; 4], reasons: i32, change: i32) { surface::force(counts, reasons, change); }

#[unsafe(no_mangle)]
extern "C" fn facet_cursor_size(size: &Size, ratio: f64) -> Size { surface::cursor(*size, ratio) }

#[unsafe(no_mangle)]
extern "C" fn facet_surface_position(buffer: &Point, frame: &Point) -> Point { surface::position(*buffer, *frame) }

#[unsafe(no_mangle)]
extern "C" fn facet_surface_sample(total: &mut i64, elapsed: i64, oldest: i64, count: usize) -> bool {
    let (sum, full) = surface::sample(*total, elapsed, oldest, count);
    *total = sum;
    full
}

#[unsafe(no_mangle)]
extern "C" fn facet_surface_estimate(total: i64, count: usize, idle: i64) -> i64 { surface::estimate(total, count, idle).unwrap_or(-1) }
