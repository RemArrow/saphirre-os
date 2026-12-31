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
