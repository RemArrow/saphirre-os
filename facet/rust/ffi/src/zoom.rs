// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_effects::zoom::{Change, Place, Settings, Wish, Zoom};
use facet_geometry::Rect;

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_new() -> Zoom { Zoom::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_configure(zoom: &mut Zoom, settings: &Settings, follows: bool) { zoom.configure(*settings, follows); }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_duration(zoom: &Zoom) -> i32 { zoom.duration() }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_pushes(zoom: &Zoom) -> bool { zoom.pushes() }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_active(zoom: &Zoom) -> bool { zoom.active() }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_wish(zoom: &mut Zoom, wish: Wish, number: f64, pointer: &Place) -> Change { zoom.wish(wish, number, *pointer) }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_pointer(zoom: &mut Zoom, to: &Place, now: i32) -> bool { zoom.pointer(*to, now) }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_focus(zoom: &mut Zoom, to: &Place, now: i32) -> bool { zoom.focus(*to, now) }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_shove(zoom: &mut Zoom, x: i32, y: i32, size: &Place) { zoom.shove(x, y, *size); }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_glide(zoom: &mut Zoom, size: &Place) { zoom.glide(*size); }

/// # Safety
/// As [`slice`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_zoom_frame(zoom: &mut Zoom, time: i32, total: i64, size: &Place, screens: *const Rect<i32>, count: usize) {
    zoom.frame(time, total, *size, unsafe { slice(screens, count) });
}
