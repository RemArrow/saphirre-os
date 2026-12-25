// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice_mut;
use facet_effects::slideback::{self, Geometry, Motion, Window};
use facet_geometry::{Point, Rect};

#[unsafe(no_mangle)]
extern "C" fn facet_slide_motion(motion: &mut Motion<Point>, pos: &Point, factor: f64, scale: bool) { *motion = Motion::new(*pos, factor, scale); }

#[unsafe(no_mangle)]
extern "C" fn facet_slide_advance(motion: &mut Motion<Point>, time: i32) { motion.advance(time); }

#[unsafe(no_mangle)]
extern "C" fn facet_slide_scalar(motion: &mut Motion<f64>, time: i32) { motion.advance(time); }

#[unsafe(no_mangle)]
extern "C" fn facet_slide_step(motion: &mut Motion<Point>, time: i32, scale: bool, animate: bool) -> bool { motion.step(time, scale, animate) }

#[unsafe(no_mangle)]
extern "C" fn facet_slide_move(pos: &mut Motion<Point>, scale: &mut Motion<Point>, target: &Point, size: &Point) -> bool { slideback::move_to(pos, scale, *target, *size) }

#[unsafe(no_mangle)]
extern "C" fn facet_slide_geometry(frame: &Rect<f64>, pos: &Point, scale: &Point) -> Geometry { slideback::geometry(frame, *pos, *scale) }

#[unsafe(no_mangle)]
extern "C" fn facet_slide_scale(frame: &Rect<f64>, size: &Point) -> Point { slideback::scale(frame, *size) }

#[unsafe(no_mangle)]
extern "C" fn facet_slide_destination(under: &Rect<i32>, over: &Rect<i32>) -> Rect<i32> { slideback::destination(under, over) }

#[unsafe(no_mangle)]
extern "C" fn facet_slide_usable(normal: bool, dialog: bool, above: bool, deleted: bool, minimized: bool) -> bool { slideback::usable(normal, dialog, above, deleted, minimized) }

/// # Safety
/// As [`slice_mut`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_slide_cover(group: &Rect<i32>, active: &Rect<f64>, windows: *mut Window, count: usize, first: usize, returning: bool) { slideback::cover(group, active, unsafe { slice_mut(windows, count) }, first, returning); }
