// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::tree::Links;
use crate::region::{RawAnswer, RawRegion, answer};
use facet_geometry::Transform;
use facet_scene::areas::mapped;
use facet_scene::atlas::Pixels;
use facet_scene::tree::{Id, Tree};
use facet_scene::view::{Mapping, View};

/// # Safety (for all of them)
/// `region.rects` must point to `region.len` rectangles.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_region_aligned(view: &View, region: &RawRegion<i32>, how: Mapping, inside: bool, shift_last: bool) -> RawAnswer<i32> {
    let region = unsafe { region.view() };
    answer(|out| mapped(&region, out, |rect| view.aligned(rect.into(), how, inside, shift_last)))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn facet_region_target(view: &View, region: &RawRegion<i32>, how: Mapping, turn: Transform, bounds: &Pixels) -> RawAnswer<i32> {
    let region = unsafe { region.view() };
    answer(|out| mapped(&region, out, |rect| view.map(rect.into(), how, true, turn, *bounds).rounded()))
}

// Asks the item where it is, which mustn't need another region meanwhile.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_item_painted_region(tree: &Links, item: Id, region: &RawRegion<f64>, view: &View) -> RawAnswer<i32> {
    let region = unsafe { region.view() };
    answer(|out| mapped(&region, out, |rect| tree.painted(item, rect, *view)))
}
