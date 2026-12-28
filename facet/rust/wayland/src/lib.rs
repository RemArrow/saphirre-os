// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the requests of Wayland programs come to: surfaces and what they show, windows and popups, and who gets input.
#![forbid(unsafe_code)]
use facet_geometry::Rect;

pub mod clipboard;
pub mod commit;
pub mod constraint;
pub mod dmabuf;
pub mod drag;
pub mod field;
pub mod layer;
pub mod outputs;
pub mod picture;
pub mod seat;
pub mod shm;
pub mod xdg;

/// A rectangle from a program. Right and bottom wrap around, as they always did here.
fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect<i32> { Rect::new(x, y, x.wrapping_add(width), y.wrapping_add(height)) }
