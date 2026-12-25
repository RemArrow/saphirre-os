// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_policy::desktops::{self, Direction, Grid};
use facet_policy::focus::{Candidate, Change, Focus, Window};
use facet_policy::permission::{Arrival, Claim, Holder};

#[unsafe(no_mangle)]
extern "C" fn facet_focus_new() -> Box<Focus> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_focus_free(_focus: Option<Box<Focus>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_focus_desktop(focus: &mut Focus, desktop: usize, add: bool) {
    if add {
        focus.add_desktop(desktop);
    } else {
        focus.remove_desktop(desktop);
    }
}

#[unsafe(no_mangle)]
extern "C" fn facet_focus_remove(focus: &mut Focus, window: usize) { focus.remove(window); }

#[unsafe(no_mangle)]
extern "C" fn facet_focus_contains(focus: &Focus, window: usize, desktop: usize, recent: bool) -> bool {
    focus.contains(window, (!recent).then_some(desktop))
}

/// # Safety
/// The list holds len desktop pointers, read only as identities.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_focus_update(focus: &mut Focus, window: Window, change: Change, active: usize, current: usize, desktops: *const usize, len: usize) {
    focus.update(window, change, active, current, unsafe { slice(desktops, len) });
}

/// # Safety
/// As for facet_focus_update. The application query must not modify the chains.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_focus_move(focus: &mut Focus, window: Window, reference: usize, before: bool, desktops: *const usize, len: usize, same_app: extern "C" fn(usize, usize) -> bool) {
    focus.move_relative(window, reference, before, unsafe { slice(desktops, len) }, |id| same_app(reference, id));
}

#[unsafe(no_mangle)]
extern "C" fn facet_focus_first(focus: &Focus) -> usize { focus.first() }

#[unsafe(no_mangle)]
extern "C" fn facet_focus_next(focus: &Focus, reference: usize) -> usize { focus.next(reference) }

#[unsafe(no_mangle)]
extern "C" fn facet_focus_usable(candidate: Candidate, previous: bool, separate: bool) -> bool {
    !previous && candidate.usable(false, separate)
}

#[unsafe(no_mangle)]
extern "C" fn facet_focus_select(focus: &Focus, desktop: usize, previous: usize, activation: bool, separate: bool, output: usize,
                               query: extern "C" fn(usize, usize, bool, bool) -> Candidate) -> usize {
    focus.select(desktop, previous, activation, separate, |id| query(id, output, activation, separate))
}

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_layout(count: u32, rows: u32) -> Grid { desktops::layout(count, rows) }

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_neighbor(count: i32, width: i32, index: i32, direction: Direction, wrap: bool) -> i32 {
    desktops::neighbor(count, width, index, direction, wrap)
}

#[unsafe(no_mangle)]
extern "C" fn facet_desktop_swipe(count: i32, width: i32, index: i32, horizontal: bool, offset: f64, wrap: bool) -> i32 {
    desktops::swipe(count, width, index, horizontal, offset, wrap)
}

#[unsafe(no_mangle)]
extern "C" fn facet_permission_arrival(arrival: &Arrival) -> bool { arrival.allowed() }

#[unsafe(no_mangle)]
extern "C" fn facet_permission_focus(claim: &Claim, holder: Option<&Holder>) -> bool { claim.focus(holder.copied()) }

#[unsafe(no_mangle)]
extern "C" fn facet_permission_raise(claim: &Claim, holder: Option<&Holder>) -> bool { claim.raise(holder.copied()) }
