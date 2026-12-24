// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_edges::{Attempt, Border, Contact, Parts, Patience, Pixel, Screen};
use facet_geometry::{Point, Rect};

/// # Safety
/// The list holds len outputs.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_edges_side(screen: &Screen, border: Border, outputs: *const Rect<i32>, len: usize) -> Parts {
    screen.side(border, unsafe { slice(outputs, len) })
}

#[unsafe(no_mangle)]
extern "C" fn facet_edge_strip(border: Border, area: &Rect<i32>, width: i32) -> Rect<i32> { border.approach(*area, width) }

#[unsafe(no_mangle)]
extern "C" fn facet_edge_panel(border: Border, screen: &Rect<i32>, frame: &Rect<f64>, out: &mut Rect<i32>) -> bool {
    border.panel(*screen, *frame).map(|edge| *out = edge).is_some()
}

#[unsafe(no_mangle)]
extern "C" fn facet_edge_progress(border: Border, area: &Rect<i32>, x: f64, y: f64, width: i32) -> i32 {
    border.progress(*area, Point { x, y }, width).unwrap_or(-1)
}

#[unsafe(no_mangle)]
extern "C" fn facet_edge_hit(border: Border, area: &Rect<i32>, pos: Pixel) -> bool { border.hit(*area, pos) }

#[unsafe(no_mangle)]
extern "C" fn facet_edge_push(border: Border, pos: Pixel, distance: Pixel) -> Pixel { border.push(pos, distance) }

#[unsafe(no_mangle)]
extern "C" fn facet_edge_warp(border: Border, pos: Pixel, size: Pixel, beside: bool, above: bool) -> Pixel { border.warp(pos, size, beside, above) }

#[unsafe(no_mangle)]
extern "C" fn facet_edge_check(
    attempt: &mut Attempt, border: Border, area: &Rect<i32>, pos: Pixel, now: i64, possible: bool, direct: bool, patience: Patience,
) -> Contact {
    attempt.check(pos, now, possible && border.hit(*area, pos), direct, patience)
}
