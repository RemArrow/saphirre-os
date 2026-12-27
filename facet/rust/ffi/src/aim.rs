// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::region::RawRegion;
use crate::slice;
use facet_geometry::{Point, Rect};
use facet_input::aim::{self, Motion};
use facet_placement::area::Barrier;

#[repr(C)]
pub struct Cage {
    region: RawRegion<f64>,
    origin: Point,
}

/// Writes the pointer's new place to `end`, and returns whether there is one.
///
/// # Safety
/// `screens` must point to `len` rectangles, and the cage's region must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_aim(motion: &Motion, barrier: &mut Barrier, screens: *const Rect<f64>, len: usize, cage: Option<&Cage>,
                               hidden: extern "C" fn(&Point) -> bool, end: &mut Point) -> bool {
    let cage = cage.map(|cage| aim::Cage { region: unsafe { cage.region.view() }, origin: cage.origin });
    let place = motion.end(unsafe { slice(screens, len) }, barrier, cage, |at| hidden(&at));
    *end = place.unwrap_or(*end);
    place.is_some()
}
