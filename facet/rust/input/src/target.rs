// SPDX-FileCopyrightText: 2013, 2016 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which windows get an event, and which one a device talks to.

/// What someone looks for in the stack of windows, from the top.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    /// The window under a point.
    Event,
    /// The same while the screen is locked.
    LockedEvent,
    /// Where something that is dragged could be dropped.
    Drop,
    /// The lock screen's window for the keyboard, wherever it is.
    LockedKeys,
}

/// What matters about a window for that.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    /// It is closed, and only fades out.
    pub deleted: bool,
    /// It is on this desktop and in this activity, and neither minimized nor hidden.
    pub here: bool,
    /// It has a picture.
    pub ready: bool,
    pub lock_screen: bool,
    /// An on-screen keyboard or something else that is allowed above the lock screen.
    pub above_lock: bool,
    /// It belongs to a program, not to the compositor.
    pub client: bool,
}

impl Sight {
    /// Whether anything on the lock screen may go to this window.
    pub fn trusted(&self) -> bool { self.lock_screen || self.above_lock }

    pub fn counts(&self, search: Search) -> bool {
        !self.deleted
            && self.ready
            && match search {
                Search::Event => self.here,
                Search::LockedEvent => self.here && self.trusted(),
                Search::Drop => self.here && self.client,
                Search::LockedKeys => self.lock_screen,
            }
    }
}

/// Whether a press closes the open popups, and nobody else hears of it. `related` says that it is on a window of the
/// program with the popups. Its title bar is no part of the program.
pub fn closes_popups(related: bool, decorated: bool, inside: bool) -> bool { !related || decorated && !inside }

/// What a device talks to when it is over a window.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// No window, or only its title bar.
    Nothing,
    Window,
    /// An X11 window that is still without a surface. Look again when it has one.
    Later,
}

pub fn focus(title_bar: bool, window: bool, surface: bool, internal: bool) -> Focus {
    if title_bar || !window {
        Focus::Nothing
    } else if surface || internal {
        Focus::Window
    } else {
        Focus::Later
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Sight = Sight { deleted: false, here: true, ready: true, lock_screen: false, above_lock: false, client: true };
    const ALL: [Search; 4] = [Search::Event, Search::LockedEvent, Search::Drop, Search::LockedKeys];
    fn found(sight: Sight) -> [bool; 4] { ALL.map(|search| sight.counts(search)) }

    #[test]
    fn searching() {
        assert_eq!(found(PLAIN), [true, false, true, false]);
        assert_eq!(found(Sight { deleted: true, lock_screen: true, ..PLAIN }), [false; 4]);
        assert_eq!(found(Sight { ready: false, lock_screen: true, ..PLAIN }), [false; 4]);
        assert_eq!(found(Sight { here: false, ..PLAIN }), [false; 4]);
        assert_eq!(found(Sight { client: false, ..PLAIN }), [true, false, false, false]);
        assert_eq!(found(Sight { above_lock: true, ..PLAIN }), [true, true, true, false]);
        assert_eq!(found(Sight { lock_screen: true, ..PLAIN }), [true; 4]);
        // The password goes to the lock screen even from another desktop
        assert_eq!(found(Sight { lock_screen: true, here: false, ..PLAIN }), [false, false, false, true]);
    }

    #[test]
    fn popups() {
        assert!(closes_popups(false, false, true));
        assert!(!closes_popups(true, false, false));
        assert!(!closes_popups(true, true, true));
        assert!(closes_popups(true, true, false));
    }

    #[test]
    fn focusing() {
        assert_eq!(focus(false, false, false, false), Focus::Nothing);
        assert_eq!(focus(true, true, true, false), Focus::Nothing);
        assert_eq!(focus(false, true, true, false), Focus::Window);
        assert_eq!(focus(false, true, false, true), Focus::Window);
        assert_eq!(focus(false, true, false, false), Focus::Later);
        assert_eq!(focus(true, true, false, false), Focus::Nothing);
    }
}
