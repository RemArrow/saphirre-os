// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What lights up screens that are dark.
use crate::filter::Answer;

/// Keys for music and loudness work in the dark. The computer sends one itself when it wakes up, which means nobody is there.
pub fn key(is_media: bool, is_wake_up: bool, is_down: bool, is_up: bool) -> Answer {
    match () {
        () if is_media || is_wake_up || is_up => Answer::Pass,
        () if is_down => Answer::Act,
        () => Answer::Take,
    }
}

/// Whether a key types a letter or helps to type one. In front of a dark lock or login screen, only such a key belongs to the
/// password; every other one just wakes the screens. `letter` is what it types, or 0. The numbers are X11's names for keys.
pub fn types(keysym: u32, letter: u32) -> bool {
    char::from_u32(letter).is_some_and(|c| c != ' ' && !c.is_control())
        || matches!(
            keysym,
            0xfe01..=0xfe13 // other layouts, AltGr and the fifth level
                | 0xfe50..=0xfe93 // dead keys
                | 0xff20..=0xff3f // Compose, and what Japanese and Korean keyboards compose with
                | 0xff7e | 0xff7f // the other layout, Num Lock
                | 0xffe1..=0xffee // Shift, Control, Caps Lock, Meta, Alt, Super, Hyper
        )
}

/// What becomes of the time that the first of two taps began at
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    Stays,
    Now,
    Gone,
}

/// Two taps on a dark touchscreen
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taps {
    pub first: First,
    pub is_second: bool,
    pub lights_up: bool,
}

/// A finger comes down. `since` is how many milliseconds ago the first tap began, or less than 0 if there was none.
pub fn down(is_alone: bool, since: i64, is_second: bool, limit: i32) -> Taps {
    let (first, is_second) = match () {
        // Something lies on the screen.
        () if !is_alone => (First::Gone, false),
        () if since >= 0 && since < i64::from(limit) => (First::Stays, true),
        () => (First::Now, is_second),
    };
    Taps { first, is_second, lights_up: false }
}

/// A finger leaves. Nothing lights up in a pocket.
pub fn up(is_last: bool, since: i64, is_second: bool, limit: i32, is_covered: bool) -> Taps {
    if is_last && since >= 0 && is_second {
        Taps { first: First::Gone, is_second: false, lights_up: since < i64::from(limit) && !is_covered }
    } else {
        Taps { first: First::Stays, is_second, lights_up: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_in_the_dark() {
        assert_eq!(key(false, false, true, false), Answer::Act);
        assert_eq!([key(true, false, true, false), key(false, true, true, false), key(false, false, false, true)], [Answer::Pass; 3]);
        assert_eq!(key(false, false, false, false), Answer::Take); // held
    }

    #[test]
    fn keys_of_a_password() {
        // a, A, ß, a digit of the keypad
        assert!([(0x61, 'a'), (0x41, 'A'), (0xdf, 'ß'), (0xffb1, '1')].iter().all(|&(sym, c)| types(sym, u32::from(c))));
        // Shift, Caps Lock, AltGr, a dead accent, Compose, Num Lock
        assert!([0xffe1, 0xffe5, 0xfe03, 0xfe51, 0xff20, 0xff7f].iter().all(|&sym| types(sym, 0)));
        // Space, Enter, Escape, Backspace, Tab, Delete, an arrow, Shift with Tab, the power button, Scroll Lock, F1
        let others = [(0x20, 0x20), (0xff0d, 13), (0xff1b, 27), (0xff08, 8), (0xff09, 9), (0xffff, 127), (0xff51, 0), (0xfe20, 0),
            (0x1008_ff2a, 0), (0xff14, 0), (0xffbe, 0), (0x63, 3)]; // and c with Control
        assert!(others.iter().all(|&(sym, letter)| !types(sym, letter)));
    }

    #[test]
    fn two_taps() {
        let taps = |first, is_second, lights_up| Taps { first, is_second, lights_up };
        assert_eq!(down(true, -1, false, 400), taps(First::Now, false, false));
        assert_eq!(up(true, 50, false, 400, false), taps(First::Stays, false, false));
        assert_eq!(down(true, 399, false, 400), taps(First::Stays, true, false));
        assert_eq!(up(true, 399, true, 400, false), taps(First::Gone, false, true));
        // Too late, in a pocket, and with another finger on the screen
        assert_eq!(down(true, 400, false, 400), taps(First::Now, false, false));
        assert_eq!(up(true, 400, true, 400, false), taps(First::Gone, false, false));
        assert_eq!(up(true, 100, true, 400, true), taps(First::Gone, false, false));
        assert_eq!(down(false, 100, true, 400), taps(First::Gone, false, false));
        assert_eq!(up(false, 100, true, 400, false), taps(First::Stays, true, false));
    }
}
