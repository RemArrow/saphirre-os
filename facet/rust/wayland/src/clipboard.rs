// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Whose text is pasted: the clipboard and the text that is marked follow the same rules.

/// Whether what a program copies comes in time. It says with a number which key or click that was; somebody else may have
/// copied something later. The numbers start again after the highest one, so half of them count as later.
pub fn in_time(serial: u32, last: u32) -> bool { serial == last || serial.wrapping_sub(last) < u32::MAX / 2 }

/// The number that counts for what a program copies, if `newest` is the last one that anybody was given. With one from the
/// future nobody else could copy anything until that is reached.
pub fn given(serial: u32, newest: u32) -> u32 { if in_time(serial, newest) { newest } else { serial } }

/// Whether a clipboard manager may put something in. What it only keeps in reserve (`reserve`) comes in when the program
/// that somebody has copied from is gone, and not when that has emptied the clipboard on purpose.
pub fn fills(reserve: bool, taken: bool, owner: bool) -> bool { !reserve || (!taken && !owner) }

/// What a program made its source for.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Purpose {
    Pasting,
    Dragging,
    /// It drags a whole window along.
    Window,
}

/// `version` is that of the source: before 3 nobody could say what may be done with it, and it always counts as copying.
pub fn purpose(actions: u32, version: u32, window: bool) -> Purpose {
    if actions != 0 && version >= 3 {
        Purpose::Dragging
    } else if window {
        Purpose::Window
    } else {
        Purpose::Pasting
    }
}

/// The compositor's own windows wait for what is pasted into them, and everything stands still meanwhile.
const LONGEST_PAUSE: i64 = 1000;
const LONGEST_PASTE: i64 = 3000;
const MOST_BYTES: i64 = 256 << 20;

/// How many milliseconds to wait for the next piece, after so many bytes and milliseconds. 0 is to give up: a program can
/// send one byte now and then, or never stop.
pub fn patience(bytes: i64, spent: i64) -> i32 { if bytes > MOST_BYTES { 0 } else { (LONGEST_PASTE - spent).clamp(0, LONGEST_PAUSE) as i32 } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_waits_for_good() {
        assert_eq!([(0, 0), (4096, 2000), (9, 2999), (9, 3000), (9, i64::MAX)].map(|(bytes, spent)| patience(bytes, spent)), [1000, 1000, 1, 0, 0]);
        assert_eq!([patience(MOST_BYTES, 5), patience(MOST_BYTES + 1, 5), patience(i64::MAX, 0)], [1000, 0, 0]);
    }

    #[test]
    fn nothing_from_the_future() {
        assert_eq!([given(4, 5), given(5, 5), given(6, 5), given(1 << 30, 5)], [4, 5, 5, 5]);
        assert_eq!([given(u32::MAX, 3), given(3, u32::MAX)], [u32::MAX, u32::MAX]);
    }

    #[test]
    fn who_was_last() {
        assert!(in_time(5, 5) && in_time(6, 5) && !in_time(4, 5));
        // Around the end of the numbers
        assert!(in_time(0, u32::MAX) && !in_time(u32::MAX, 0));
        assert!(in_time(u32::MAX / 2 - 1, 0) && !in_time(u32::MAX / 2, 0));
        // Exactly in between, both are too late
        assert!(!in_time(1 << 31, 0) && !in_time(0, 1 << 31));
    }

    #[test]
    fn managers() {
        assert!(fills(false, true, true));
        assert!(fills(true, false, false));
        assert!(!fills(true, true, false) && !fills(true, false, true));
    }

    #[test]
    fn made_for() {
        assert_eq!(purpose(0, 3, false), Purpose::Pasting);
        assert_eq!(purpose(1, 2, false), Purpose::Pasting);
        assert_eq!(purpose(1, 3, true), Purpose::Dragging);
        assert_eq!(purpose(1, 2, true), Purpose::Window);
    }
}
