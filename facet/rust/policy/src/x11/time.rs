// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When someone last used a window or a group of windows, in milliseconds of the X server. Who was used later may take the
//! keyboard. Zero means that a window doesn't want it.
use crate::permission::not_before;

const UNKNOWN: u32 = u32::MAX;
fn later(a: u32, b: u32) -> bool { a != b && not_before(a, b) }

/// Someone uses it. Here a time of zero means now.
pub fn update(old: u32, time: u32, now: u32) -> u32 {
    let time = if time == 0 { now } else { time };
    if time != UNKNOWN && (old == 0 || later(time, old)) { time } else { old }
}

/// A program that was started just now brings the time of the click that started it. Unlike a group, a window without a time
/// takes any, and one that doesn't want the keyboard keeps its zero.
pub fn startup(old: u32, time: u32, group: bool) -> u32 {
    let replace = if group { old != UNKNOWN && later(time, old) } else { old != 0 && (old == UNKNOWN || later(time, old)) };
    if time != 0 && replace { time } else { old }
}

/// Using one window of a group counts for all of them.
pub fn used(time: u32, group: u32) -> u32 {
    if time == UNKNOWN || time != 0 && group != UNKNOWN && later(group, time) { group } else { time }
}

/// Nobody knows when it was used: about a quarter of an hour ago, so that everything else is newer.
pub fn fallback(time: u32, now: u32) -> u32 {
    if !matches!(time, 0 | UNKNOWN) { return time; }
    let old = now.wrapping_sub(1_000_000);
    if matches!(old, 0 | UNKNOWN) { old.wrapping_add(10) } else { old }
}

/// The others often show up before the window that someone waits for.
pub fn main_window(kind: i32) -> bool { !matches!(kind, super::SPLASH | super::TOOLBAR | super::UTILITY | super::MENU) }

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing { Refuse, Unknown, Creation }

/// What to take for a new window that doesn't say when it was used. If someone works with an `other` program, a further
/// window of one that is `running` already doesn't get the keyboard. The first one counts from its creation, but not while
/// the session starts, when many programs open windows at the same time.
///
/// `transient` is a dialog: a `child` of the window with the keyboard, or one for its whole `group`.
pub fn missing(session: bool, prevent: bool, other: bool, transient: bool, child: bool, group: bool, running: bool) -> Missing {
    let first = if transient { child || group && !running } else { !running };
    if other && !first && prevent { Missing::Refuse } else if session { Missing::Unknown } else { Missing::Creation }
}

/// The time with which a window asks for another one. KWin takes the result of a comparison for the time itself, and so do we.
pub fn requestor(time: u32, used: u32) -> u32 {
    if used != 0 || time == 0 { 0 } else if later(time, 0) { 1 } else { UNKNOWN }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusEvent {
    Ignore,
    /// The active window took it by itself. Remember the number of the request.
    Record,
    /// Someone else did. It has to be allowed.
    Check,
}

/// The X server says that a window has the keyboard. `serial` is the request that caused it and `last` is our newest one:
/// what came before that is out of date.
pub fn focus(mode: u8, detail: u8, shown: bool, current: bool, serial: u32, last: u32, active: bool) -> FocusEvent {
    // A grab or a notification about the pointer says nothing about keyboard focus.
    if matches!(mode, 1 | 2) || detail == 5 || !shown || !current || !not_before(serial, last) || active && serial == last {
        FocusEvent::Ignore
    } else if active {
        FocusEvent::Record
    } else {
        FocusEvent::Check
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_and_special_values() {
        assert_eq!(update(UNKNOWN, 0, 3), 3);
        assert_eq!(update(5, UNKNOWN, 3), 5);
        assert_eq!(startup(0, 7, false), 0);
        assert_eq!(startup(UNKNOWN, 7, true), UNKNOWN);
        assert_eq!(used(0, 99), 0);
        assert_eq!(used(UNKNOWN - 1, 3), 3);
        assert_eq!(fallback(0, 999_999), 9);
        assert_eq!(fallback(UNKNOWN, 1_000_000), 10);
        assert_eq!(requestor(50, 100), 0);
        assert_eq!(requestor(50, 0), 1);
        assert_eq!(focus(0, 0, true, true, 1, UNKNOWN, true), FocusEvent::Record);
        assert_eq!(focus(0, 0, true, true, 0x7fff_ffff, 0, false), FocusEvent::Ignore);
    }

    #[test]
    fn a_standalone_dialog_can_take_focus() {
        assert_eq!(missing(false, true, true, true, false, true, false), Missing::Creation);
        assert_eq!(missing(true, true, true, true, false, true, true), Missing::Refuse);
        assert_eq!(missing(true, false, true, true, false, true, true), Missing::Unknown);
    }
}
