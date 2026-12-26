// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_placement::Gravity;
use facet_tiles::custom::{self, Layout, Resize, Split};
use facet_tiles::quick::{self, Splits};
use facet_tiles::{self as tiles, Candidate, Rect, Size};

#[unsafe(no_mangle)]
extern "C" fn facet_tile_constrain(rect: &Rect, minimum: &Size) -> Rect { tiles::constrain(*rect, *minimum) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_relative(rect: &Rect, output: &Rect, padding: f64) -> Rect { tiles::relative(*rect, *output, padding) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_absolute(rect: &Rect, area: &Rect, in_screen: bool) -> Rect { tiles::absolute(*rect, *area, in_screen) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_window(rect: &Rect, area: &Rect, output: &Rect, padding: f64) -> Rect { tiles::window(*rect, *area, *output, padding) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_anchors(rect: &Rect, padding: f64) -> i32 { tiles::anchors(*rect, padding) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_supports(rect: &Rect, gravity: Gravity, root: bool, direction: i32) -> bool { tiles::supports(*rect, gravity, root, direction) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_drag(rect: &Rect, output: &Rect, padding: f64, gravity: Gravity, x: f64, y: f64) -> Rect {
    tiles::drag(*rect, *output, padding, gravity, x, y)
}

#[unsafe(no_mangle)]
extern "C" fn facet_tile_resize(rect: &Rect, output: &Rect, delta: f64, edge: i32) -> Rect { tiles::resize(*rect, *output, delta, edge) }

/// # Safety
/// The list holds len tiles.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_tile_pick(list: *const Candidate, len: usize, x: f64, y: f64, output_width: f64) -> isize {
    tiles::pick(unsafe { slice(list, len) }, x, y, output_width).map_or(-1, |index| index as isize)
}

#[unsafe(no_mangle)]
extern "C" fn facet_tile_neighbour(index: i32, count: i32, direction: i32, edge: i32) -> i32 { custom::neighbour(index, count, direction, edge) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_begin(current: &Rect, target: &Rect, minimum: &Size, parent: &Layout, locked: bool) -> Resize {
    custom::begin(*current, *target, *minimum, *parent, locked)
}

#[unsafe(no_mangle)]
extern "C" fn facet_tile_next(resize: &Resize, current: &Rect, after: i32) -> i32 { resize.next(*current, after) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_offer(resize: &Resize, edge: i32, other: &mut Rect, minimum: &Size) -> bool { resize.offer(edge, other, *minimum) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_accept(resize: &mut Resize, edge: i32, other: Option<&Rect>) { resize.accept(edge, other.copied()); }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_fit(child: &Rect, parent: &Rect, direction: i32) -> Rect { custom::fit(*child, *parent, direction) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_stretch(child: &mut Rect, parent: &Rect, direction: i32, first: bool, locked: bool) -> bool {
    custom::stretch(child, *parent, direction, first, locked)
}

#[unsafe(no_mangle)]
extern "C" fn facet_tile_move(rect: &mut Rect, direction: i32, output: &Size, dx: f64, dy: f64) -> bool {
    custom::move_by(*rect, direction, *output, dx, dy).map(|moved| *rect = moved).is_some()
}

#[unsafe(no_mangle)]
extern "C" fn facet_tile_split(rect: &Rect, parent: &Layout, last: &Rect, direction: i32) -> Split { custom::split(*rect, *parent, *last, direction) }

#[unsafe(no_mangle)]
extern "C" fn facet_tile_fill(gap: &Rect, direction: i32, before: bool, both: bool, neighbour: &mut Rect) -> bool {
    custom::fill(*gap, direction, before, both, neighbour)
}

#[unsafe(no_mangle)]
extern "C" fn facet_quick_for_mode(mode: i32) -> i32 { quick::for_mode(mode) }

#[unsafe(no_mangle)]
extern "C" fn facet_quick_sane(mode: i32) -> i32 { quick::sane(mode) }

#[unsafe(no_mangle)]
extern "C" fn facet_quick_combined(pressed: i32, old: i32) -> i32 { quick::combined(pressed, old) }

#[unsafe(no_mangle)]
extern "C" fn facet_quick_mirrored(mode: i32, sideways: bool, vertical: bool) -> i32 { quick::mirrored(mode, sideways, vertical) }

#[unsafe(no_mangle)]
extern "C" fn facet_quick_edge(mode: i32) -> i32 { quick::edge(mode) }

#[unsafe(no_mangle)]
extern "C" fn facet_quick_for_border(border: i32) -> i32 { quick::for_border(border) }

#[unsafe(no_mangle)]
extern "C" fn facet_quick_initial(index: i32, rect: &mut Rect) -> i32 {
    let (mode, initial) = quick::initial(index);
    *rect = initial;
    mode
}

#[unsafe(no_mangle)]
extern "C" fn facet_quick_limit(split: f64, minimum: &Size, horizontal: bool) -> f64 { quick::limit(split, *minimum, horizontal) }

#[unsafe(no_mangle)]
extern "C" fn facet_quick_adjust(index: i32, rect: &mut Rect, horizontal: bool, split: f64) -> bool { quick::adjust(index, rect, horizontal, split) }

#[unsafe(no_mangle)]
extern "C" fn facet_quick_relayout(index: i32, rect: &Rect) -> Splits { quick::relayout(index, *rect) }

#[unsafe(no_mangle)]
extern "C" fn facet_quick_reset(occupied: u32) -> Splits { quick::reset(occupied) }
