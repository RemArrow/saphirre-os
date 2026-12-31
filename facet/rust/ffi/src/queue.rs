// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{room, slice};
use facet_card::pace::{Loss, Pace};
use facet_card::queue::{self, Waiting};
use std::ffi::c_void;

#[unsafe(no_mangle)]
extern "C" fn facet_pace_set_mode(pace: &mut Pace, refresh: u32, vblank: i64, minimum: i64) { pace.set_mode(refresh, vblank, minimum); }

#[unsafe(no_mangle)]
extern "C" fn facet_pace_added(pace: &mut Pace, now: i64) -> i64 { pace.added(now) }

#[unsafe(no_mangle)]
extern "C" fn facet_pace_flipped(pace: &mut Pace, at: i64, waiting: bool, now: i64) { pace.flipped(at, waiting, now); }

#[unsafe(no_mangle)]
extern "C" fn facet_pace_postpone(pace: &mut Pace) { pace.postpone(); }

/// Below 0, `vrr` is not known.
#[unsafe(no_mangle)]
extern "C" fn facet_pace_sent(pace: &mut Pace, now: i64, vrr: i32, tearing: bool) { pace.sent(now, (vrr >= 0).then_some(vrr != 0), tearing); }

#[unsafe(no_mangle)]
extern "C" fn facet_pace_is_lost(pace: &Pace, now: i64) -> bool { pace.is_lost(now) }

#[unsafe(no_mangle)]
extern "C" fn facet_pace_give_up(pace: &mut Pace, now: i64) -> Loss { pace.give_up(now) }

/// Says for each commit whether it becomes one with those before it.
///
/// # Safety
/// `waiting` must point to `len` commits, and `joined` needs room for as many answers, which only this function uses.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_queue_join(waiting: *const Waiting, len: usize, joined: *mut bool) {
    unsafe { room(joined, len) }.write_copy_of_slice(&queue::joined(unsafe { slice(waiting, len) }));
}

/// Writes the new order and returns how many at its beginning become one.
///
/// # Safety
/// `waiting` must point to `len` commits, `order` needs room for as many numbers, which only this function uses, and `test`
/// must take the context.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_queue_reorder(
    waiting: *const Waiting, len: usize, order: *mut usize, context: *mut c_void, test: extern "C" fn(*mut c_void, *const usize, usize, bool) -> bool,
) -> usize {
    let (all, front) = queue::reorder(unsafe { slice(waiting, len) }, |numbers, more| test(context, numbers.as_ptr(), numbers.len(), more));
    unsafe { room(order, len) }.write_copy_of_slice(&all);
    front
}
