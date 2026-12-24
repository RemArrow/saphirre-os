// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::slice_mut;
use facet_effects::expo::{self, Cell, Layout};
use facet_geometry::{Point, Rect};

/// # Safety
/// The caller lends us exclusive access to len cells in persistent key order.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_expo(layout: &Layout, cells: *mut Cell, len: usize) {
    layout.arrange(unsafe { slice_mut(cells, len) });
}

#[unsafe(no_mangle)]
extern "C" fn facet_expo_move(r: &Rect<f64>, natural: &Rect<f64>, x: f64, y: f64, t: f64) -> Rect<f64> {
    expo::interpolate(*r, *natural, Point { x, y }, t)
}
