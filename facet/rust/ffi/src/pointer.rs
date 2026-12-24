// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_effects::pointer::{self, Ring, Button, Feedback, Tracking, Vertex};
use facet_effects::zoom::Place;
use facet_geometry::{Point, Rect};

type Circle = [Vertex; 80];
type LensFrame = [Vertex; 24];
type Arrow = [Point; 6];

#[unsafe(no_mangle)]
extern "C" fn facet_ring(life: f32, count: i32, max: f32, time: i32, press: bool, index: i32) -> Ring { pointer::ring(life, count, max, time, press, index) }

#[unsafe(no_mangle)]
extern "C" fn facet_ring_fade(time: i32, life: f32) -> f32 { pointer::fade(time, life) }

#[unsafe(no_mangle)]
extern "C" fn facet_ring_spacing(size: f32, pressure: f64) -> i32 { pointer::spacing(size, pressure) }

#[unsafe(no_mangle)]
extern "C" fn facet_click_area(pos: &Point, size: f32, line: f32) -> Rect<i32> { pointer::click_area(*pos, size, line) }

#[unsafe(no_mangle)]
extern "C" fn facet_circle(cx: f32, cy: f32, radius: f32, scale: f32, vertices: &mut Circle) { pointer::circle(cx, cy, radius, scale, vertices); }

#[unsafe(no_mangle)]
extern "C" fn facet_button(down: bool, before: bool, held: bool, time: i32, life: f32) -> Button { pointer::button(down, before, held, time, life) }

#[unsafe(no_mangle)]
extern "C" fn facet_mark_area(a: &Point, b: &Point, width: i32) -> Rect<i32> { pointer::mark_area(*a, *b, width) }

#[unsafe(no_mangle)]
extern "C" fn facet_arrow(head: &Point, tail: &Point, out: &mut Arrow) { *out = pointer::arrow(*head, *tail); }

#[unsafe(no_mangle)]
extern "C" fn facet_track(state: Tracking, toggle: bool, matches: bool) -> Tracking { state.next(toggle, matches) }

#[unsafe(no_mangle)]
extern "C" fn facet_arc_angle(second: i32, millis: i32) -> f64 { pointer::angle(second, millis) }

#[unsafe(no_mangle)]
extern "C" fn facet_feedback(progress: i32, elapsed: i32) -> Feedback { pointer::feedback(progress, elapsed) }

#[unsafe(no_mangle)]
extern "C" fn facet_feedback_offset(cursor: &Point, cursor_size: i32, icon: &Place, screen: &Rect<f64>, progress: i32, bouncing: bool) -> Point { pointer::offset(*cursor, cursor_size, *icon, screen, progress, bouncing) }

#[unsafe(no_mangle)]
extern "C" fn facet_magnify(zoom: f64, target: f64, elapsed: i32, duration: i64) -> f64 { pointer::magnify(zoom, target, elapsed, duration) }

#[unsafe(no_mangle)]
extern "C" fn facet_lens_target(zoom: f64, delta: f64) -> f64 { pointer::target(zoom, delta) }

#[unsafe(no_mangle)]
extern "C" fn facet_lens(pos: &Point, size: &Place, frame: bool) -> Rect<i32> { pointer::lens(*pos, *size, frame) }

#[unsafe(no_mangle)]
extern "C" fn facet_lens_source(pos: &Point, size: &Place, zoom: f64) -> Rect<i32> { pointer::source(*pos, *size, zoom) }

#[unsafe(no_mangle)]
extern "C" fn facet_lens_frame(pos: &Point, size: &Place, scale: f64, vertices: &mut LensFrame) { pointer::frame(*pos, *size, scale, vertices); }
