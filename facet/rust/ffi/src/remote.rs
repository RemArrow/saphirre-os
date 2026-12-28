// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, slice};
use facet_geometry::Point;
use facet_remote::barrier::{self, Barrier};
use facet_remote::device::{self, KINDS, Kind};
use facet_remote::held::Held;
use facet_remote::scroll::{self, How, Move};
use facet_remote::symbol::{self, Typing};

#[unsafe(no_mangle)]
extern "C" fn facet_remote_kinds() -> &'static [Kind; 4] { &KINDS }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_allowed(portal: u32, text: bool) -> u32 { device::allowed(portal, text) }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_held_new() -> Box<Held> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_held_free(_held: Option<Box<Held>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_remote_press_key(held: &mut Held, code: u32, down: bool) -> bool { held.keys.change(code, down) }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_press_button(held: &mut Held, code: u32, down: bool) -> bool { held.buttons.change(code, down) }

fn next(code: &mut Out<u32>, from: Option<u32>) -> bool { from.map(|next| code.write(next)).is_some() }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_let_go_key(held: &mut Held, code: &mut Out<u32>) -> bool { next(code, held.keys.let_go()) }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_let_go_button(held: &mut Held, code: &mut Out<u32>) -> bool { next(code, held.buttons.let_go()) }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_touch(held: &mut Held, id: i32) { held.touch(id) }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_lift(held: &mut Held, id: i32) -> bool { held.lift(id) }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_lift_all(held: &mut Held) -> bool { held.lift_all() }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_typing(symbol: u32, pressed: bool, has_key: bool) -> Typing { symbol::typing(symbol, pressed, has_key) }

#[unsafe(no_mangle)]
extern "C" fn facet_remote_scrolled(how: How, amount: f64) -> Move { scroll::incoming(how, amount) }

#[repr(C)]
pub struct Scroll {
    how: How,
    amount: f64,
}

#[unsafe(no_mangle)]
extern "C" fn facet_remote_scroll(distance: f64, clicks: i32) -> Scroll {
    let (how, amount) = scroll::outgoing(distance, clicks);
    Scroll { how, amount }
}

#[unsafe(no_mangle)]
extern "C" fn facet_remote_barrier(id: u32, from: &[i32; 2], to: &[i32; 2], barrier: &mut Out<Barrier>) -> bool { Barrier::new(id, *from, *to).map(|new| barrier.write(new)).is_some() }

/// # Safety
/// `all` must point to `len` lines.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_remote_crossed(all: *const Barrier, len: usize, before: &Point, now: &Point, by: &Point) -> Option<&'static Barrier> {
    barrier::crossed(unsafe { slice(all, len) }, *before, *now, *by)
}
