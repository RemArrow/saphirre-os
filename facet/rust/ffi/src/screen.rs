// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, slice};
use facet_effects::screen::{self, Background, Blur, Counter, Rotation, Vertex};
use facet_effects::zoom::Place;
use facet_geometry::{Point, Rect, Transform};
use std::cell::RefCell;
use std::mem::ManuallyDrop;

#[unsafe(no_mangle)]
extern "C" fn facet_screen_angle(current: Transform, old: Transform) -> f64 { screen::angle(current, old) }

#[unsafe(no_mangle)]
extern "C" fn facet_screen_rotate(old: &Rect<f64>, new_area: &Rect<f64>, angle: f64, t: f64) -> Rotation { screen::rotate(old, new_area, angle, t) }

#[unsafe(no_mangle)]
extern "C" fn facet_screen_vertices(area: &Rect<f64>, scale: f64, vertices: &mut Out<[Vertex; 6]>) { vertices.write(screen::screen(area, scale)); }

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
extern "C" fn facet_saturation(value: i32, matrix: &mut Out<[f32; 16]>) { matrix.write(screen::saturation(value)); }

/// `data` stays valid until this thread's next call.
#[repr(C)]
pub struct Vertices {
    data: *const Vertex,
    len: usize,
}

/// # Safety
/// As [`slice`], for the shape as well as the clips.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_blur_vertices(background: &Background, shape: *const Rect<f64>, shape_len: usize, clips: *const Rect<i32>, clips_len: usize, everywhere: bool) -> Vertices {
    // Kept for the same reason as the buffers of the regions.
    thread_local!(static BUFFER: RefCell<ManuallyDrop<Vec<Vertex>>> = const { RefCell::new(ManuallyDrop::new(Vec::new())) });
    let (shape, clips) = unsafe { (slice(shape, shape_len), slice(clips, clips_len)) };
    BUFFER.with(|buffer| {
        let mut out = buffer.borrow_mut();
        out.clear();
        screen::vertices(background, shape, (!everywhere).then_some(clips), &mut out);
        Vertices { data: out.as_ptr(), len: out.len() }
    })
}

#[unsafe(no_mangle)]
extern "C" fn facet_frame_counter(view: &Rect<f64>, refresh: u32, frames: i32, elapsed: i64) -> Counter { screen::counter(view, refresh, frames, elapsed) }

#[unsafe(no_mangle)]
extern "C" fn facet_view_progress(border: i32, delta: &Point) -> f64 { screen::progress(border, *delta) }

/// Returns -1 if there is none.
///
/// # Safety
/// `views` must point to `count` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_view_next(views: *const Rect<i32>, count: usize, from: &Rect<i32>, side: u32) -> isize {
    screen::next_view(unsafe { slice(views, count) }, from, side).map_or(-1, |i| i as isize)
}
