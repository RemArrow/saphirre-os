// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_effects::screen::{self, Background, Rotation, Counter, Blur, Vertex};
use facet_effects::zoom::Place;
use facet_geometry::{Point, Rect, Transform};

#[unsafe(no_mangle)]
extern "C" fn facet_screen_angle(current: Transform, old: Transform) -> f64 { screen::angle(current, old) }

#[unsafe(no_mangle)]
extern "C" fn facet_screen_rotate(old: &Rect<f64>, new_area: &Rect<f64>, angle: f64, t: f64) -> Rotation { screen::rotate(old, new_area, angle, t) }

#[unsafe(no_mangle)]
extern "C" fn facet_blur(strength: i32) -> Blur { screen::blur(strength) }

#[unsafe(no_mangle)]
extern "C" fn facet_blur_texture(size: &Place, level: u32) -> Place { screen::texture(*size, level) }

#[unsafe(no_mangle)]
extern "C" fn facet_half_pixel(size: &Place) -> Point { screen::half_pixel(*size) }

#[unsafe(no_mangle)]
extern "C" fn facet_should_blur(desktop: bool, fullscreen: bool, forced: bool, transformed: bool, scale: &Point, by: &Point) -> bool { screen::should_blur(desktop, fullscreen, forced, transformed, *scale, *by) }

#[unsafe(no_mangle)]
extern "C" fn facet_blur_box(frame: &Rect<f64>, scale: &Point, by: &Point, device: f64, background: &Rect<i32>) -> Rect<i32> { screen::native_box(frame, *scale, *by, device, background) }

#[unsafe(no_mangle)]
extern "C" fn facet_frame_counter(view: &Rect<f64>, refresh: u32, frames: i32, elapsed: i64) -> Counter { screen::counter(view, refresh, frames, elapsed) }

#[unsafe(no_mangle)]
extern "C" fn facet_view_progress(border: i32, delta: &Point) -> f64 { screen::progress(border, *delta) }
