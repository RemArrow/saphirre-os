// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice_mut;
use facet_effects::fold::{self, Edge, Glide, Popup};
use facet_geometry::{Point, Rect, quads::Quad};

/// # Safety
/// As [`slice_mut`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_glide(quads: *mut Quad, len: usize, rect: &Rect<f64>, size: &Point, glide: &Glide, t: f64) -> f64 { fold::glide(unsafe { slice_mut(quads, len) }, rect, *size, glide, t) }

/// # Safety
/// As [`slice_mut`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_sheet(quads: *mut Quad, len: usize, rect: &Rect<f64>, window: &Rect<f64>, parent: i32, t: f64) { fold::sheet(unsafe { slice_mut(quads, len) }, rect, window, parent, t); }

/// # Safety
/// As [`slice_mut`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_fall(quads: *mut Quad, len: usize, size: &Point, progress: f64) -> f64 { fold::fall(unsafe { slice_mut(quads, len) }, *size, progress) }

#[unsafe(no_mangle)]
extern "C" fn facet_popup_offset(edge: Edge, screen: &Rect<f64>, window: &Rect<f64>, offset: i32) -> i32 { edge.offset(screen, window, offset) }

#[unsafe(no_mangle)]
extern "C" fn facet_popup_area(edge: Edge, screen: &Rect<f64>, window: &Rect<f64>, offset: i32) -> Rect<f64> { edge.area(screen, *window, offset) }

#[unsafe(no_mangle)]
extern "C" fn facet_popup_slide(edge: Edge, window: &Rect<f64>, length: i32, default_length: i32, t: f64) -> Popup { edge.slide(window, length, default_length, t) }
