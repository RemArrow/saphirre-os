// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::gpu::Text;
use crate::slice;
use facet_effects::animate::{self, Attribute, Change, Extent, Meta, Motion, Pair, Running, Turn};
use facet_geometry::Rect;

#[unsafe(no_mangle)]
extern "C" fn facet_animation_complete(attribute: Attribute, meta: &mut Meta, from: Option<&mut Pair>, to: Option<&mut Pair>, screen: &Rect<f64>, window: &Rect<f64>) {
    attribute.complete(meta, [from, to], screen, window);
}

#[unsafe(no_mangle)]
extern "C" fn facet_animation_name(attribute: u32) -> Text { animate::name(attribute).into() }

#[unsafe(no_mangle)]
extern "C" fn facet_animation_meta(meta: Meta, kind: u32) -> u32 { meta.get(kind) }

#[unsafe(no_mangle)]
extern "C" fn facet_animation_set_meta(meta: &mut Meta, kind: u32, value: u32) { meta.set(kind, value); }

#[unsafe(no_mangle)]
extern "C" fn facet_animation_motion(change: &Change, value: f64, progress: f32, window: &Rect<f64>) -> Motion { change.motion(value, progress, window) }

#[unsafe(no_mangle)]
extern "C" fn facet_animation_turn(change: &Change, progress: f32, window: &Rect<f64>) -> Turn { change.turn(progress, window) }

#[unsafe(no_mangle)]
extern "C" fn facet_animation_clip(change: &Change, window: &Rect<i32>, progress: f32) -> Rect<i32> { change.clip(window, progress) }

/// # Safety
/// As [`slice`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_animation_extent(running: *const Running, count: usize, frame: &Rect<f64>, expanded: &Rect<f64>, area: &mut Rect<f64>) -> Extent {
    let extent;
    (extent, *area) = animate::extent(unsafe { slice(running, count) }, frame, expanded);
    extent
}
