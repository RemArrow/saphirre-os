// SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A selection of X: the clipboard, the primary selection, or what is being dragged. Either an X window owns it, and Wayland
//! programs get a source in its name, or a Wayland program has it, and a window of ours owns it in X.

/// Nobody, for a window, and nothing, for an atom.
pub const NONE: u32 = 0;

/// The X server's own time.
const NOW: u32 = 0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum News {
    #[default]
    Nothing,
    /// An X window has it now.
    Claimed,
    /// The X window that had it does not have it any more.
    Disowned,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Selection {
    /// Our own window.
    pub window: u32,
    pub owner: u32,
    /// Since when the owner has it, in the X server's time.
    pub since: u32,
    /// When the owner was asked for its types, if the answer still counts.
    pub asked: u32,
    pub asking: bool,
}

impl Selection {
    /// Somebody else owns it now.
    pub fn owned(&mut self, owner: u32, since: u32) -> News {
        let before = std::mem::replace(&mut self.owner, owner);
        if owner == NONE {
            return if before == self.window { News::Nothing } else { News::Disowned };
        }
        self.since = since;
        if owner == self.window { News::Nothing } else { News::Claimed }
    }

    /// A Wayland program has it now, or none. Answers which window has to own it in X from when on, if that has to change.
    pub fn give(&mut self, any: bool) -> Option<(u32, u32)> {
        if any {
            // What an X window answers now is out of date
            self.asking = false;
            return Some((self.window, NOW));
        }
        (self.owner == self.window).then_some((NONE, self.since))
    }

    pub fn ask(&mut self) {
        (self.asked, self.asking) = (self.since, true);
    }

    /// Whether an answer from this time is the one to the last question.
    pub fn is_answer(&self, time: u32) -> bool {
        self.asking && self.asked == time
    }
}

/// The names of what can be asked for that is no data.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Special {
    pub targets: u32,
    pub multiple: u32,
    pub timestamp: u32,
    pub save_targets: u32,
    pub delete: u32,
}

impl Special {
    /// Whether the name stands for no type of data in a list of targets.
    pub fn is_no_type(&self, atom: u32) -> bool {
        [self.targets, self.multiple, self.timestamp, self.save_targets].contains(&atom)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Reply {
    #[default]
    No,
    /// Yes, without anything to send.
    Yes,
    /// The list of types.
    Targets,
    Timestamp,
    Data,
}

/// What an X window gets that asks for `target`. It only may while an X window is active, so that no X program can read along
/// what is copied between Wayland programs.
pub fn reply(target: u32, special: &Special, x_active: bool, has_source: bool) -> Reply {
    if !x_active || !has_source {
        Reply::No
    } else if target == special.targets {
        Reply::Targets
    } else if target == special.timestamp {
        Reply::Timestamp
    } else if target == special.delete {
        Reply::Yes
    } else {
        Reply::Data
    }
}

/// What X programs may read now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Offer {
    /// The same as before.
    #[default]
    Keep,
    Nothing,
    /// The selection of the Wayland program.
    Current,
}

/// `any` says whether there is a selection at all, `ours` whether it stands for one of an X window. This is asked when the
/// selection is a new one, and when another window becomes active.
pub fn offer(any: bool, ours: bool, x_active: bool, new: bool) -> Offer {
    match (any && !ours, x_active, new) {
        (false, _, true) => Offer::Nothing,
        (false, _, false) => Offer::Keep,
        (true, true, _) => Offer::Current,
        (true, false, true) => Offer::Keep,
        (true, false, false) => Offer::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners() {
        let mut it = Selection { window: 5, ..Default::default() };
        assert_eq!(it.owned(9, 100), News::Claimed);
        assert_eq!((it.owner, it.since), (9, 100));
        assert_eq!(it.owned(NONE, 200), News::Disowned);
        // Only an owner has a time
        assert_eq!(it.since, 100);
        assert_eq!(it.owned(5, 300), News::Nothing);
        assert_eq!(it.owned(NONE, 400), News::Nothing);
        assert_eq!(it.since, 300);
    }

    #[test]
    fn only_the_last_question_counts() {
        let mut it = Selection { window: 5, ..Default::default() };
        assert!(!it.is_answer(0));
        it.owned(9, 100);
        it.ask();
        assert!(it.is_answer(100) && !it.is_answer(99));
        it.asking = false;
        assert!(!it.is_answer(100));
    }

    #[test]
    fn only_what_is_ours_is_given_up() {
        let mut it = Selection { window: 5, ..Default::default() };
        it.owned(9, 100);
        it.ask();
        assert_eq!(it.give(false), None);
        assert!(it.is_answer(100));
        assert_eq!(it.give(true), Some((5, NOW)));
        assert!(!it.is_answer(100));
        it.owned(5, 300);
        assert_eq!(it.give(false), Some((NONE, 300)));
    }

    #[test]
    fn who_gets_what() {
        let special = Special { targets: 1, multiple: 2, timestamp: 3, save_targets: 4, delete: 5 };
        let ask = |target| reply(target, &special, true, true);
        assert_eq!([1, 2, 3, 4, 5, 6].map(ask), [Reply::Targets, Reply::Data, Reply::Timestamp, Reply::Data, Reply::Yes, Reply::Data]);
        assert_eq!(reply(1, &special, false, true), Reply::No);
        assert_eq!(reply(1, &special, true, false), Reply::No);
        assert_eq!([1, 2, 3, 4, 5, 6].map(|atom| special.is_no_type(atom)), [true, true, true, true, false, false]);
    }

    #[test]
    fn x_programs_read_only_while_active() {
        assert_eq!(offer(true, false, true, true), Offer::Current);
        assert_eq!(offer(true, false, false, true), Offer::Keep);
        assert_eq!(offer(true, false, false, false), Offer::Nothing);
        for (any, ours) in [(false, false), (true, true)] {
            assert_eq!(offer(any, ours, true, true), Offer::Nothing);
            assert_eq!(offer(any, ours, true, false), Offer::Keep);
        }
    }
}
