// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::region::{RawAnswer, RawRegion, answer};
use crate::{Out, slice};
use facet_wayland::commit::{self, Colors, Look, Place, Shape, Size};

#[unsafe(no_mangle)]
extern "C" fn facet_commit_shape(look: &Look) -> Shape { look.shape() }

/// # Safety
/// The regions must be valid.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_commit_damage(look: &Look, shape: &Shape, pixels: &RawRegion<i32>, surface: &RawRegion<f64>) -> RawAnswer<i32> {
    let (pixels, surface) = unsafe { (pixels.view(), surface.view()) };
    answer(|out| look.damage(shape, &pixels, &surface, out))
}

/// # Safety
/// The region must be valid.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_commit_clip(area: &RawRegion<f64>, program_scale: f64, size: &Size) -> RawAnswer<f64> {
    let area = unsafe { area.view() };
    answer(|out| commit::clip(&area, program_scale, *size, out))
}

#[unsafe(no_mangle)]
extern "C" fn facet_commit_colors(format: u32) -> Colors { commit::colors(format) }

/// # Safety
/// `below` and `above` must point to as many numbers as their lengths say.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_commit_place(
    below: *const usize, below_len: usize, above: *const usize, above_len: usize, anchor: usize, middle: bool, in_front: bool, place: &mut Out<Place>,
) -> bool {
    let (below, above) = unsafe { (slice(below, below_len), slice(above, above_len)) };
    let found = commit::place(below, above, (!middle).then_some(anchor), in_front);
    if let Some(found) = found {
        place.write(found);
    }
    found.is_some()
}
