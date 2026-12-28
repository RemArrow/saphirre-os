// SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Something from an X program is dragged over a Wayland window. The program only sees X windows, so a window of ours lies
//! there in its place, answers in its name, and disappears when the pointer leaves or drops.

use crate::names::{DragNames, action};
use crate::selection::NONE;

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum News {
    /// The message is not one of a drag.
    #[default]
    Foreign,
    Nothing,
    /// The drag is here, with types that nobody knows yet.
    Entered,
    /// The program waits for an answer.
    Moved,
    /// The same, and the source has to hear of a new action before.
    Wants,
    /// Dropped, or gone without: nothing more comes.
    Finished,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Heard {
    pub news: News,
    /// The program said what time it is.
    pub timed: bool,
    pub time: u32,
}

impl From<News> for Heard {
    fn from(news: News) -> Self {
        Heard { news, ..Default::default() }
    }
}

impl Proxy {
    /// A message of the type `kind` for our window. `there` says whether there is still a window below.
    pub fn hear(&mut self, kind: u32, numbers: &[u32; 5], there: bool, names: &DragNames) -> Heard {
        let &[source, second, dropped_at, moved_at, wish] = numbers;
        if kind == names.enter {
            if self.entered {
                return News::Nothing.into();
            }
            (self.source, self.version, self.entered) = (source, second >> 24, true);
            return News::Entered.into();
        }
        if ![names.position, names.drop, names.leave].contains(&kind) {
            return News::Foreign.into();
        }
        self.source = source;
        if kind == names.position {
            let news = if there && self.wants(wish, names) { News::Wants } else { News::Moved };
            if !there {
                (self.action, self.atom) = (action::NONE, NONE);
            }
            return Heard { news, timed: there, time: moved_at };
        }
        self.finished = true;
        if kind == names.leave {
            self.entered = false;
            return News::Finished.into();
        }
        self.dropped = true;
        Heard { news: News::Finished, timed: true, time: dropped_at }
    }

    /// Whether the program wants something else than before.
    fn wants(&mut self, wish: u32, names: &DragNames) -> bool {
        // Copying is always possible, and the first version of the protocol knows nothing else
        let known = if self.version > 1 { names.action(wish) } else { action::NONE };
        let action = if known == action::NONE { action::COPY } else { known };
        if self.action == action {
            return false;
        }
        (self.action, self.atom) = (action, names.atom(action));
        true
    }

    fn accepted(&self, chosen: u32) -> u32 {
        if self.action != action::NONE && (chosen == self.action || chosen == action::COPY) { self.atom } else { NONE }
    }

    /// The numbers that answer a position, if the window below has `chosen` that action. The first one is always our window.
    pub fn status(&self, chosen: u32) -> [u32; 4] {
        let atom = self.accepted(chosen);
        // Without the second bit, the program would not have to say where the pointer is as long as it is in a rectangle
        [u32::from(atom != NONE) | 1 << 1, 0, 0, atom]
    }

    /// The same for the last message to the program.
    pub fn end(&self, chosen: u32) -> [u32; 4] {
        let atom = if self.entered { self.accepted(chosen) } else { NONE };
        [u32::from(atom != NONE), atom, 0, 0]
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

/// Whether a drag that was dropped or cancelled is over. `visit` is the visit to the window below, if there is one, and `gone`
/// says that the program does not drag any more, for example because it does not exist any more.
pub fn close(visit: Option<&Proxy>, cancelled: bool, received: bool, gone: bool) -> Close {
    match visit {
        // Not dropped on a Wayland window
        None => Close::End,
        // The program still has to say that it dropped or left, and the window below that it has everything
        Some(visit) if visit.finished && (cancelled || received) => Close::TellAndEnd,
        Some(_) if cancelled && gone => Close::End,
        Some(_) => Close::Wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: DragNames = DragNames { enter: 10, position: 11, status: 12, leave: 13, drop: 14, finished: 15, copy: 21, to_move: 22 };

    fn entered(version: u32) -> Proxy {
        let mut it = Proxy::default();
        assert_eq!(it.hear(10, &[7, version << 24 | 1, 0, 0, 0], true, &NAMES), News::Entered.into());
        assert_eq!(it.hear(10, &[8, 0, 0, 0, 0], true, &NAMES), News::Nothing.into());
        assert_eq!((it.source, it.version), (7, version));
        it
    }

    fn moved(it: &mut Proxy, wish: u32) -> News {
        let heard = it.hear(11, &[7, 0, 50, 60, wish], true, &NAMES);
        assert_eq!((heard.timed, heard.time), (true, 60));
        heard.news
    }

    #[test]
    fn the_program_decides_what_happens() {
        let mut it = entered(5);
        assert_eq!(moved(&mut it, 22), News::Wants);
        assert_eq!(moved(&mut it, 22), News::Moved);
        assert_eq!(it.status(action::MOVE), [3, 0, 0, 22]);
        assert_eq!(it.status(action::COPY), [3, 0, 0, 22]);
        assert_eq!(it.status(action::NONE), [2, 0, 0, NONE]);
        assert_eq!(moved(&mut it, 300), News::Wants);
        assert_eq!((it.action, it.atom), (action::COPY, 21));
        assert_eq!(it.status(action::MOVE), [2, 0, 0, NONE]);
    }

    #[test]
    fn the_first_version_only_copies() {
        let mut it = entered(1);
        assert_eq!(moved(&mut it, 22), News::Wants);
        assert_eq!((it.action, it.atom), (action::COPY, 21));
    }

    #[test]
    fn nothing_happens_over_nothing() {
        let mut it = entered(5);
        moved(&mut it, 22);
        let heard = it.hear(11, &[9, 0, 50, 60, 22], false, &NAMES);
        assert_eq!((heard.news, heard.timed), (News::Moved, false));
        assert_eq!((it.source, it.status(action::COPY)), (9, [2, 0, 0, NONE]));
    }

    #[test]
    fn who_left_gets_nothing() {
        let mut it = entered(5);
        moved(&mut it, 21);
        let mut dropped = it;
        assert_eq!(dropped.hear(14, &[7, 0, 50, 60, 0], true, &NAMES), Heard { news: News::Finished, timed: true, time: 50 });
        assert_eq!(dropped.end(action::COPY), [1, 21, 0, 0]);
        assert!(dropped.dropped && dropped.finished);
        assert_eq!(it.hear(13, &[7, 0, 50, 60, 0], true, &NAMES), News::Finished.into());
        assert_eq!(it.end(action::COPY), [0; 4]);
        assert!(!it.dropped && it.finished);
    }

    #[test]
    fn other_messages_change_nothing() {
        let mut it = entered(5);
        let before = it;
        for kind in [12, 15, 0, 99] {
            assert_eq!(it.hear(kind, &[1, 2, 3, 4, 5], true, &NAMES), News::Foreign.into());
        }
        assert_eq!(it, before);
    }

    #[test]
    fn when_it_is_over() {
        let mut it = entered(5);
        assert_eq!(close(None, false, false, false), Close::End);
        assert_eq!(close(Some(&it), true, true, false), Close::Wait);
        // Nobody will ever say that the drag has left
        assert_eq!(close(Some(&it), true, false, true), Close::End);
        assert_eq!(close(Some(&it), false, true, true), Close::Wait);
        it.hear(14, &[7, 0, 50, 60, 0], true, &NAMES);
        assert_eq!(close(Some(&it), false, false, true), Close::Wait);
        assert_eq!(close(Some(&it), false, true, false), Close::TellAndEnd);
        assert_eq!(close(Some(&it), true, false, false), Close::TellAndEnd);
    }
}
