// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is on the screen, as parts for the graphics card. Everything here works without one.
#![forbid(unsafe_code)]
pub mod areas;
pub mod atlas;
pub mod border;
pub mod mesh;
pub mod paint;
pub mod planes;
pub mod round;
pub mod shadow;
pub mod surface;
#[cfg(test)]
mod tests;
pub mod tree;
pub mod view;

use facet_geometry::Rect;
use facet_geometry::quads::{Quad, Vertex};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// Clockwise from the top left.
fn corners(r: Rect<f64>) -> [(f64, f64); 4] { [(r.left, r.top), (r.right, r.top), (r.right, r.bottom), (r.left, r.bottom)] }

/// Shows a part of a picture there. `turned` pictures lie on their right side.
pub fn quad(place: Rect<f64>, picture: Rect<f64>, turned: bool) -> Quad {
    let mut from = corners(picture);
    if turned {
        from.rotate_right(1);
    }
    let to = corners(place);
    Quad(std::array::from_fn(|i| Vertex { x: to[i].0, y: to[i].1, u: from[i].0, v: from[i].1 }))
}

fn sized(left: f64, top: f64, width: f64, height: f64) -> Rect<f64> { Rect::new(left, top, left + width, top + height) }
