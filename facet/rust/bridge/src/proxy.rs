// SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Something from an X program is dragged over a Wayland window. The program only sees X windows, so a window of ours lies
//! there in its place, answers in its name, and disappears when the pointer leaves or drops.

use crate::visit::action;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Proxy {
    /// The window that the drag comes from.
    pub source: u32,
    pub version: u32,
    /// What the program wants to happen, and its name in X.
    pub action: u32,
    pub atom: u32,
    pub entered: bool,
    pub dropped: bool,
    pub finished: bool,
}

/// The three numbers of an answer after our window's own: whether it is accepted, and what will happen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Answer {
    pub accepted: bool,
    pub atom: u32,
}

impl Proxy {
    /// Answers whether this is news. The numbers are those of the message.
    pub fn enter(&mut self, source: u32, second: u32) -> bool {
        if self.entered {
            return false;
        }
        (self.source, self.version, self.entered) = (source, second >> 24, true);
        true
    }

    /// The pointer moved, or the program wants something else: `wish` has the name `atom`, and `copy` is the name for copying.
    /// Answers whether the source has to hear of a new action. `there` says whether there is still a window below.
    pub fn moved(&mut self, source: u32, there: bool, wish: u32, atom: u32, copy: u32) -> bool {
        self.source = source;
        if !there {
            (self.action, self.atom) = (action::NONE, 0);
            return false;
        }
        // Copying is always possible, and the first version of the protocol knows nothing else
        let (wish, atom) = if self.version > 1 && wish != action::NONE { (wish, atom) } else { (action::COPY, copy) };
        let new = self.action != wish;
        if new {
            (self.action, self.atom) = (wish, atom);
        }
        new
    }

    /// Dropped, or gone without: nothing more comes.
    pub fn finish(&mut self, source: u32, dropped: bool) {
        self.source = source;
        self.finished = true;
        if dropped {
            self.dropped = true;
        } else {
            self.entered = false;
        }
    }

    /// The answer to a position, if the window below has `chosen` that action.
    pub fn status(&self, chosen: u32) -> Answer {
        let accepted = self.action != action::NONE && (chosen == self.action || chosen == action::COPY);
        Answer { accepted, atom: if accepted { self.atom } else { 0 } }
    }

    /// The last message to the program.
    pub fn end(&self, chosen: u32) -> Answer {
        if self.entered { self.status(chosen) } else { Answer::default() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Close {
    /// Not yet.
    #[default]
    Wait,
    /// The drag is over.
    End,
    /// The same, and the program has to hear it.
    TellAndEnd,
}

/// Whether a drag that was dropped or cancelled is over. `visit` is the visit to the window below, if there is one.
pub fn close(visit: Option<&Proxy>, cancelled: bool, received: bool) -> Close {
    match visit {
        // Not dropped on a Wayland window
        None => Close::End,
        // The program still has to say that it dropped or left, and the window below that it has everything
        Some(visit) if visit.finished && (cancelled || received) => Close::TellAndEnd,
        Some(_) => Close::Wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COPY: u32 = 100;
    const MOVE: u32 = 200;

    fn entered(version: u32) -> Proxy {
        let mut it = Proxy::default();
        assert!(it.enter(7, version << 24 | 1));
        assert!(!it.enter(8, 0));
        assert_eq!((it.source, it.version), (7, version));
        it
    }

    #[test]
    fn the_program_decides_what_happens() {
        let mut it = entered(5);
        assert!(it.moved(7, true, action::MOVE, MOVE, COPY));
        assert!(!it.moved(7, true, action::MOVE, MOVE, COPY));
        assert_eq!(it.status(action::MOVE), Answer { accepted: true, atom: MOVE });
        assert_eq!(it.status(action::COPY), Answer { accepted: true, atom: MOVE });
        assert_eq!(it.status(action::NONE), Answer::default());
        assert!(it.moved(7, true, action::NONE, 300, COPY));
        assert_eq!((it.action, it.atom), (action::COPY, COPY));
        assert_eq!(it.status(action::MOVE), Answer::default());
    }

    #[test]
    fn the_first_version_only_copies() {
        let mut it = entered(1);
        assert!(it.moved(7, true, action::MOVE, MOVE, COPY));
        assert_eq!((it.action, it.atom), (action::COPY, COPY));
    }

    #[test]
    fn nothing_happens_over_nothing() {
        let mut it = entered(5);
        it.moved(7, true, action::MOVE, MOVE, COPY);
        assert!(!it.moved(9, false, action::MOVE, MOVE, COPY));
        assert_eq!((it.source, it.status(action::COPY)), (9, Answer::default()));
    }

    #[test]
    fn who_left_gets_nothing() {
        let mut it = entered(5);
        it.moved(7, true, action::COPY, COPY, COPY);
        let mut dropped = it;
        dropped.finish(7, true);
        assert!(dropped.end(action::COPY).accepted && dropped.dropped && dropped.finished);
        it.finish(7, false);
        assert!(!it.end(action::COPY).accepted && !it.dropped && it.finished);
    }

    #[test]
    fn when_it_is_over() {
        let mut it = entered(5);
        assert_eq!(close(None, false, false), Close::End);
        assert_eq!(close(Some(&it), true, true), Close::Wait);
        it.finish(7, true);
        assert_eq!(close(Some(&it), false, false), Close::Wait);
        assert_eq!(close(Some(&it), false, true), Close::TellAndEnd);
        assert_eq!(close(Some(&it), true, false), Close::TellAndEnd);
    }
}
