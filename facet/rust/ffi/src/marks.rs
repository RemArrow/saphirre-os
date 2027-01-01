// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_effects::marks::{self, Drawn, Marks, Pen};
use facet_effects::pointer::Vertex;
use facet_geometry::Point;
use std::ffi::c_void;

#[unsafe(no_mangle)]
extern "C" fn facet_marks_new() -> Box<Marks> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_free(_marks: Option<Box<Marks>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_marks_pen(held: u32, free: u32, arrow: u32) -> Pen { marks::pen(held, free, arrow) }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_mouse(marks: &mut Marks, pen: Pen, at: &Point, width: i32) -> Drawn { marks.mouse(pen, *at, width) }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_down(marks: &mut Marks, finger: i32, at: &Point, width: i32) -> Drawn { marks.down(finger, *at, width) }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_motion(marks: &mut Marks, finger: i32, at: &Point, width: i32) -> Drawn { marks.motion(finger, *at, width) }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_up(marks: &mut Marks, finger: i32) -> Drawn { marks.up(finger) }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_cancel(marks: &mut Marks) -> Drawn { marks.cancel() }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_clear(marks: &mut Marks) { marks.clear() }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_clear_last(marks: &mut Marks) -> bool { marks.clear_last() }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_empty(marks: &Marks) -> bool { marks.is_empty() }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_visible(marks: &Marks) -> bool { marks.is_visible() }

#[unsafe(no_mangle)]
extern "C" fn facet_marks_lines(marks: &Marks, scale: f64, context: *mut c_void, take: extern "C" fn(*mut c_void, *const Vertex, usize)) {
    marks.lines(scale, |line| take(context, line.as_ptr(), line.len()));
}
