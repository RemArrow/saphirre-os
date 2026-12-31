// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What one program may ask of all the others who read it. KDE's has no such limits, except for the number of all
//! notifications together. No program that behaves comes near them.
use std::time::Instant;

/// Bytes of a name, the text of a button and everything else that is one line
pub const NAME: usize = 1 << 10;
pub const TITLE: usize = 4 << 10;
pub const BODY: usize = 16 << 10;
/// Things that a program can say about a notification
pub const HINTS: usize = 64;
/// Texts in one list, such as those of files. Buttons take two each.
pub const LIST: usize = 100;
pub const BUTTONS: usize = 40;
/// Bytes of a picture, and of all pictures that we keep in case that the panel starts anew
pub const PICTURE: usize = 4 << 20;
pub const PICTURES: usize = 32 << 20;
/// So much can wait for a panel that hangs. After that, nobody can send anything until it goes on.
pub const WAITING: usize = 2000;
/// KDE's own limit, for the width and the height
pub const SIDE: i32 = 2048;
/// Notifications of one program and of all. The oldest one goes.
pub const OF_ONE: usize = 200;
pub const OF_ALL: usize = 1000;
/// Jobs of one program and of all, and of all that are over
pub const JOBS_OF_ONE: usize = 50;
pub const JOBS_OF_ALL: usize = 200;
/// Programs that want to hear of everything
pub const WATCHERS: usize = 32;
/// Wishes of one program that nothing pops up, and of all
pub const WISHES_OF_ONE: usize = 20;
pub const WISHES_OF_ALL: usize = 200;
/// So many notifications at once, and then so many in a second
const AT_ONCE: f64 = 100.;
const PER_SECOND: f64 = 20.;

/// Not longer than that, and with whole letters
pub fn cut(text: &str, limit: usize) -> &str { &text[..text.floor_char_boundary(limit)] }

/// How many more notifications a program may send now
pub struct Rate {
    left: f64,
    last: Instant,
}

impl Rate {
    pub fn new(now: Instant) -> Self { Self { left: AT_ONCE, last: now } }

    pub fn take(&mut self, now: Instant) -> bool {
        self.left = (self.left + now.saturating_duration_since(self.last).as_secs_f64() * PER_SECOND).min(AT_ONCE);
        self.last = now;
        let may = self.left >= 1.;
        if may {
            self.left -= 1.;
        }
        may
    }

    /// Nobody has to remember this one any more.
    pub fn is_full(&self, now: Instant) -> bool { self.left + now.saturating_duration_since(self.last).as_secs_f64() * PER_SECOND >= AT_ONCE }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn not_too_many_at_once() {
        let start = Instant::now();
        let mut rate = Rate::new(start);
        assert_eq!((0..1000).filter(|_| rate.take(start)).count(), 100);
        assert!(!rate.is_full(start + Duration::from_secs(4)) && rate.is_full(start + Duration::from_secs(6)));
        let later = start + Duration::from_secs(2);
        assert_eq!((0..1000).filter(|_| rate.take(later)).count(), 40);
        assert_eq!((0..1000).filter(|_| rate.take(later + Duration::from_secs(3600))).count(), 100);
        assert_eq!((cut("aéb", 2), cut("aéb", 3), cut("a", 9)), ("a", "aé", "a"));
    }
}
