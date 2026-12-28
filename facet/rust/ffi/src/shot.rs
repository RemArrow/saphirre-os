// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, slice};
use facet_cast::shot::{self, Edges, Shot};
use facet_geometry::Rect;

#[unsafe(no_mangle)]
extern "C" fn facet_shot_screen(area: &Rect<f64>, scale: f64, wishes: u32) -> Shot { shot::screen(*area, scale, wishes) }

/// # Safety
/// `scales` must point to `count` numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_shot_part(area: &Rect<i32>, scales: *const f64, count: usize, wishes: u32) -> Shot {
    shot::part(*area, unsafe { slice(scales, count) }.iter().copied(), wishes)
}

#[unsafe(no_mangle)]
extern "C" fn facet_shot_window(edges: &Edges, decorated: bool, scale: f64, wishes: u32) -> Shot { shot::window(edges, decorated, scale, wishes) }

#[unsafe(no_mangle)]
extern "C" fn facet_shot_fits(shot: &Shot) -> bool { shot.fits() }

#[unsafe(no_mangle)]
extern "C" fn facet_shot_asked(x: i32, y: i32, width: i32, height: i32, area: &mut Out<Rect<i32>>) -> bool {
    shot::asked(x, y, width, height).map(|asked| area.write(asked)).is_some()
}

#[unsafe(no_mangle)]
extern "C" fn facet_shot_has_shadow(wishes: u32) -> bool { shot::has_shadow(wishes) }
