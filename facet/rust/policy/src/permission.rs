// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which windows may take the keyboard, or come to the front, although nobody asked for them just now.

/// How strict to be. People choose it for all windows, and window rules for single ones.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    None,
    Low,
    Medium,
    High,
    Extreme,
}

/// A Wayland window that just appeared, or whose program asks for the keyboard.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Arrival {
    pub level: Level,
    /// It belongs to the window with the keyboard, like a dialog.
    pub child: bool,
    /// Nobody has clicked or typed anywhere else since they used a window that it belongs to. This is a question about
    /// unsaved changes after closing a window, for example.
    pub answers: bool,
    /// There is a token from the program that was used last, and nothing was clicked or typed since then.
    pub expected: bool,
    /// It came with that token.
    pub token: bool,
    /// The token was meant for its program.
    pub program: bool,
    /// It covers the whole screen of the window with the keyboard, like the question before logging out. Whatever someone
    /// types would go to a window that they don't see.
    pub covers: bool,
}

impl Arrival {
    /// If another window has the keyboard.
    pub fn allowed(&self) -> bool {
        self.level == Level::None
            || self.child
            || self.answers
            || self.expected && self.token
            || self.level < Level::Extreme && (self.expected && self.program || self.covers)
    }
}

/// An X11 window that wants something. X11 has no tokens, only the time when someone last used a window.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Claim {
    pub level: Level,
    /// When it was used, in milliseconds. `u32::MAX` if nobody knows.
    pub used: u32,
    /// The session is being saved, and every window has to be able to ask something.
    pub saving: bool,
}

/// The window that has the keyboard.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Holder {
    /// How much it is protected.
    pub level: Level,
    pub used: u32,
    pub desktop: bool,
    /// Both belong to the same program.
    pub related: bool,
}

/// X11's clock starts again after 49 days.
pub(crate) fn not_before(a: u32, b: u32) -> bool { a == b || a.wrapping_sub(b) < 0x7fff_ffff }

impl Claim {
    /// Whether it gets the keyboard.
    pub fn focus(&self, holder: Option<Holder>) -> bool {
        use Level::*;
        if self.saving && self.level <= Medium || self.level == None {
            return true;
        }
        let Some(holder) = holder.filter(|holder| holder.level != None) else { return true };
        match () {
            _ if self.level == Extreme || holder.level == Extreme => false,
            _ if holder.desktop || holder.related && holder.level < High => true,
            _ if self.level > Medium && holder.level > Low => false,
            _ if self.used == u32::MAX => self.level < Medium && holder.level < High,
            _ => not_before(self.used, holder.used),
        }
    }

    /// Whether it comes to the front of all windows, and not only of those of its own program.
    pub fn raise(&self, holder: Option<Holder>) -> bool {
        match self.level {
            Level::Low | Level::Medium if self.saving => true,
            Level::None => true,
            Level::Extreme => false,
            level => holder.is_none_or(|holder| holder.desktop || holder.related || level < Level::High && not_before(self.used, holder.used)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARRIVAL: Arrival = Arrival { level: Level::Medium, child: false, answers: false, expected: false, token: false, program: false, covers: false };
    const CLAIM: Claim = Claim { level: Level::Medium, used: 1000, saving: false };
    const HOLDER: Holder = Holder { level: Level::Medium, used: 2000, desktop: false, related: false };

    #[test]
    fn a_stranger_waits() {
        assert!(!ARRIVAL.allowed());
        assert!(!CLAIM.focus(Some(HOLDER)));
        assert!(!CLAIM.raise(Some(HOLDER)));
    }

    #[test]
    fn a_dialog_comes_even_if_strict() {
        for level in [Level::Low, Level::High, Level::Extreme] {
            assert!(Arrival { level, child: true, ..ARRIVAL }.allowed());
            assert!(Arrival { level, answers: true, ..ARRIVAL }.allowed());
        }
    }

    #[test]
    fn a_token_counts_until_someone_does_something_else() {
        assert!(Arrival { level: Level::Extreme, expected: true, token: true, ..ARRIVAL }.allowed());
        assert!(!Arrival { token: true, program: true, ..ARRIVAL }.allowed());
        assert!(Arrival { expected: true, program: true, ..ARRIVAL }.allowed());
        assert!(!Arrival { level: Level::Extreme, expected: true, program: true, covers: true, ..ARRIVAL }.allowed());
    }

    #[test]
    fn the_later_one_wins_also_when_the_clock_starts_again() {
        assert!(Claim { used: 2000, ..CLAIM }.focus(Some(HOLDER)));
        assert!(Claim { used: 5, ..CLAIM }.focus(Some(Holder { used: u32::MAX - 5, ..HOLDER })));
        assert!(!Claim { used: u32::MAX - 5, ..CLAIM }.focus(Some(Holder { used: 5, ..HOLDER })));
    }

    #[test]
    fn a_window_of_unknown_age_needs_low_protection() {
        let unknown = Claim { used: u32::MAX, ..CLAIM };
        assert!(!unknown.focus(Some(HOLDER)));
        assert!(Claim { level: Level::Low, ..unknown }.focus(Some(HOLDER)));
        assert!(!Claim { level: Level::Low, ..unknown }.focus(Some(Holder { level: Level::High, ..HOLDER })));
    }

    #[test]
    fn nobody_is_disturbed_on_an_empty_desktop() {
        assert!(CLAIM.focus(None));
        assert!(CLAIM.focus(Some(Holder { desktop: true, ..HOLDER })));
        assert!(CLAIM.raise(None));
    }
}
