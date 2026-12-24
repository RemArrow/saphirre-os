// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice_mut;
use facet_effects::lamp::{self, Goal, Surroundings};
use facet_geometry::Rect;
use facet_geometry::quads::Quad;

#[unsafe(no_mangle)]
extern "C" fn facet_lamp_aim(window: &Rect<i32>, icon: &Rect<i32>, around: &Surroundings) -> Goal { lamp::aim(window, icon, around) }

/// # Safety
/// As [`slice_mut`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_lamp_bend(quads: *mut Quad, len: usize, window: &Rect<i32>, goal: &Goal, progress: f64) {
    lamp::bend(unsafe { slice_mut(quads, len) }, window, goal, progress);
}
