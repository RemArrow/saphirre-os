// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::tree::Links;
use crate::region::{Buffered, RawAnswer, RawRegion, answer};
use crate::slice;
use facet_geometry::{Answer, Rect, View as Region};
use facet_scene::paint::{self, Area, Paint, Request, Scene, Surface, Window};
use facet_scene::round::Round;
use facet_scene::tree::Id;
use facet_scene::view::View;
use std::ffi::c_void;

type Context = *mut c_void;
type Write = extern "C" fn(Context, *const Rect<i32>, usize);

#[repr(C)]
struct Parts {
    data: *const Rect<i32>,
    len: usize,
}

/// A callback's result lives in the caller's scratch region until the next mutable call.
#[repr(C)]
struct Source {
    context: Context,
    draws: extern "C" fn(Context, Id, bool) -> bool,
    round: extern "C" fn(Id) -> Round,
    opaque: extern "C" fn(Context, Id) -> RawRegion<f64>,
    surface: extern "C" fn(Id) -> Surface,
    black: extern "C" fn(Id) -> bool,
    take: extern "C" fn(Context, Id) -> Parts,
    background: extern "C" fn(Id) -> i64,
}

impl Paint for Source {
    fn draws(&self, item: Id, holes: bool) -> bool { (self.draws)(self.context, item, holes) }
    fn round(&self, item: Id) -> Round { (self.round)(item) }
    fn opaque(&mut self, item: Id) -> Region<'_, f64> {
        let region = (self.opaque)(self.context, item);
        unsafe { region.into_view() }
    }
    fn surface(&self, item: Id) -> Surface { (self.surface)(item) }
    fn black(&self, item: Id) -> bool { (self.black)(item) }
    fn take(&mut self, item: Id) -> Region<'_, i32> {
        let p = (self.take)(self.context, item);
        let rects = unsafe { slice(p.data, p.len) };
        Region { bounds: facet_geometry::bounds_of(rects), rects: if rects.len() > 1 { rects } else { &[] } }
    }
    fn background(&self, item: Id) -> Option<u32> { (self.background)(item).try_into().ok() }
}

fn result<T: Buffered>(area: Area<T>) -> RawAnswer<T> {
    let r = area.region();
    answer(|parts| {
        if r.is_empty() {
            Answer::Empty
        } else if r.rects.is_empty() {
            Answer::One(r.bounds)
        } else {
            parts.clear();
            parts.extend_from_slice(r.rects);
            Answer::Many(r.bounds)
        }
    })
}

#[unsafe(no_mangle)]
extern "C" fn facet_opaque(tree: &Links, paint: &mut Source, view: &View, item: Id, opacity: f64, translucent: bool) -> RawAnswer<i32> {
    result(Scene { tree, paint, view: *view }.opaque(item, opacity, translucent))
}

#[unsafe(no_mangle)]
extern "C" fn facet_layers(
    tree: &Links, paint: &mut Source, view: &View, request: &Request, list: Context, write: extern "C" fn(Context, *const Id, usize),
) {
    let ids = Scene { tree, paint, view: *view }.layers(*request);
    write(list, ids.as_ptr(), ids.len());
}

#[unsafe(no_mangle)]
extern "C" fn facet_round_clips(round: &Round, rect: &Rect<f64>, bounds: &Rect<f64>) -> bool { round.clips(rect, bounds) }

/// # Safety
/// The region must be valid.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_round_clip(round: &Round, region: &RawRegion<f64>, bounds: &Rect<f64>) -> RawAnswer<f64> {
    result(round.clip(&unsafe { region.view() }, bounds))
}

#[repr(C)]
struct Phase {
    item: Id,
    dirty: RawRegion<i32>,
    opaque: RawRegion<i32>,
    bounds: Rect<i32>,
    transformed: bool,
    translucent: bool,
    draws: bool,
    dirty_out: Context,
    opaque_out: Context,
}

#[repr(C)]
struct Pass {
    windows: *const Phase,
    count: usize,
    write: Write,
}

/// # Safety
/// The pass borrows the window array and the regions it refers to. Copy all inputs before replacing any outputs.
unsafe fn run(pass: &Pass, update_opaque: bool, work: impl FnOnce(&mut [Window]) -> Area) -> RawAnswer<i32> {
    let phases = unsafe { slice(pass.windows, pass.count) };
    let mut windows: Vec<_> = phases.iter().map(|p| Window {
        item: p.item,
        dirty: Area::new(unsafe { p.dirty.view() }),
        opaque: Area::new(unsafe { p.opaque.view() }),
        bounds: p.bounds,
        transformed: p.transformed,
        translucent: p.translucent,
        draws: p.draws,
    }).collect();
    let area = work(&mut windows);
    let write = |out, a: &Area| {
        let r = a.region();
        (pass.write)(out, r.rects().as_ptr(), r.rects().len());
    };
    for (p, w) in phases.iter().zip(windows) {
        write(p.dirty_out, &w.dirty);
        if update_opaque {
            write(p.opaque_out, &w.opaque);
        }
    }
    result(area)
}

/// # Safety
/// As for `run`, and both damage regions must be valid.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_damage(
    tree: &Links, paint: &mut Source, view: &View, pass: &Pass, overlay: Id, layer: &RawRegion<i32>, damage: &RawRegion<i32>,
) -> RawAnswer<i32> {
    let (layer, damage) = unsafe { (Area::new(layer.view()), Area::new(damage.view())) };
    unsafe { run(pass, true, |windows| Scene { tree, paint, view: *view }.damage(overlay, windows, layer, damage)) }
}

/// # Safety
/// As for `run`, and `visible` must be valid.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_cull(pass: &Pass, visible: &RawRegion<i32>, screen: &Rect<i32>) -> RawAnswer<i32> {
    let visible = Area::new(unsafe { visible.view() });
    unsafe { run(pass, false, |windows| paint::cull(windows, visible, *screen)) }
}
