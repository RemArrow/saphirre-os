// SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Something from a Wayland program is dragged over an X window. The window hears that it entered, where it is, and that it
//! left or was dropped (the XDND protocol). It answers each position, and until it has, it gets no further one.

use crate::steps::Steps;

/// The version of XDND that we speak.
pub const VERSION: u32 = 5;

/// What can happen to something that is dropped. The numbers are those of Wayland.
pub mod action {
    pub const NONE: u32 = 0;
    pub const COPY: u32 = 1;
    pub const MOVE: u32 = 2;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    /// Tell the window where the pointer is.
    #[default]
    Here,
    /// Tell the window the position that it did not get before.
    Kept,
    /// Tell the source what will happen: `action`.
    Action,
    Leave,
    Drop,
    /// Tell the source that the window has everything.
    Received,
    /// The visit is over. Nothing comes after this.
    Finish,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Step {
    pub kind: Kind,
    pub action: u32,
}

impl From<Kind> for Step {
    fn from(kind: Kind) -> Self {
        Step { kind, action: action::NONE }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Visit {
    pub version: u32,
    /// What the source can do, a bit for each action.
    pub supported: u32,
    /// What the window would like.
    pub preferred: u32,
    /// What we tell the window.
    pub proposed: u32,
    /// The last position that had to wait.
    pub kept: [i32; 2],
    pub keeps: bool,
    /// The window has not answered the last position yet.
    pub unanswered: bool,
    pub accepts: bool,
    pub entered: bool,
    pub drop_wanted: bool,
    pub dropped: bool,
    pub finished: bool,
}

impl Visit {
    /// The window says which version it speaks, if it does. Answers whether it can be visited.
    pub fn meet(&mut self, version: Option<u32>) -> bool {
        self.version = version.map_or(0, |version| version.min(VERSION));
        self.finished = self.version < 1;
        !self.finished
    }

    fn can(&self, action: u32) -> bool {
        // Like QFlags::testFlag: nothing is there only if there is nothing else
        if action == action::NONE { self.supported == 0 } else { self.supported & action == action }
    }

    /// Finds out anew what will happen, because the source or the window changed its mind.
    fn negotiate(&mut self, steps: &mut Steps<Step>) {
        let before = self.proposed;
        self.proposed = [self.preferred, action::COPY].into_iter().find(|&action| self.can(action)).unwrap_or(action::NONE);
        if before != self.proposed && self.entered {
            steps.push(Kind::Here.into());
        }
        let wanted = if self.preferred == action::NONE { action::COPY } else { self.preferred };
        let action = [wanted, action::COPY, action::MOVE].into_iter().find(|&action| self.can(action)).unwrap_or(wanted);
        steps.push(Step { kind: Kind::Action, action });
    }

    /// The source can do this now.
    pub fn offer(&mut self, supported: u32) -> Steps<Step> {
        self.supported = supported;
        let mut steps = Steps::default();
        self.negotiate(&mut steps);
        steps
    }

    /// Whether the position can be sent. If not, it is kept for later.
    pub fn moved(&mut self, position: [i32; 2]) -> bool {
        if self.unanswered {
            (self.kept, self.keeps) = (position, true);
            return false;
        }
        self.unanswered = true;
        true
    }

    /// The window answers a position.
    pub fn answered(&mut self, accepts: bool, wish: u32) -> Steps<Step> {
        (self.accepts, self.unanswered) = (accepts, false);
        let mut steps = Steps::default();
        if !self.drop_wanted {
            self.preferred = wish;
            self.negotiate(&mut steps);
        }
        if std::mem::take(&mut self.keeps) {
            steps.push(Kind::Kept.into());
        } else if self.drop_wanted {
            self.settle(&mut steps);
        }
        steps
    }

    /// The window says that it is done.
    pub fn done(&mut self) -> Steps<Step> {
        let mut steps = Steps::default();
        if self.drop_wanted {
            steps.push(Kind::Received.into());
        }
        self.finish(&mut steps);
        steps
    }

    /// The pointer is somewhere else now.
    pub fn leave(&mut self) -> Steps<Step> {
        let mut steps = Steps::default();
        // After a drop, the window still has to fetch the data
        if !self.drop_wanted && !self.finished {
            if self.entered {
                steps.push(Kind::Leave.into());
            }
            self.finish(&mut steps);
        }
        steps
    }

    pub fn drop(&mut self) -> Steps<Step> {
        self.drop_wanted = true;
        let mut steps = Steps::default();
        self.settle(&mut steps);
        steps
    }

    /// Drops, if the window knows everything by now.
    fn settle(&mut self, steps: &mut Steps<Step>) {
        if !self.entered || self.unanswered || self.dropped {
            return;
        }
        self.dropped = true;
        steps.push(if self.accepts { Kind::Drop } else { Kind::Leave }.into());
        // The first version has no message for the end
        if !self.accepts || self.version < 2 {
            self.finish(steps);
        }
    }

    fn finish(&mut self, steps: &mut Steps<Step>) {
        (self.finished, self.keeps) = (true, false);
        steps.push(Kind::Finish.into());
    }
}

/// The two numbers of the enter message that come before the types: ours, with the version, and whether there is a list.
pub fn greeting(version: u32, types: usize) -> u32 {
    version << 24 | u32::from(types > 3)
}

/// Where the pointer is, in one number. A negative y spoils the x, as in KWin.
pub fn packed(x: i16, y: i16) -> u32 {
    (i32::from(x) << 16 | i32::from(y)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(steps: Steps<Step>) -> Vec<Kind> {
        steps.as_slice().iter().map(|step| step.kind).collect()
    }

    fn visit(version: u32, supported: u32) -> Visit {
        let mut it = Visit::default();
        assert!(it.meet(Some(version)));
        it.offer(supported);
        it.entered = true;
        assert!(it.moved([1, 2]));
        it
    }

    #[test]
    fn a_drop_waits_for_the_answer() {
        let mut it = visit(5, 3);
        assert_eq!(kinds(it.drop()), []);
        assert_eq!(kinds(it.answered(true, 2)), [Kind::Drop]);
        assert_eq!(kinds(it.leave()), []);
        assert_eq!(kinds(it.done()), [Kind::Received, Kind::Finish]);
    }

    #[test]
    fn positions_wait_too() {
        let mut it = visit(5, 1);
        assert!(!it.moved([3, 4]));
        assert!(!it.moved([5, 6]));
        assert_eq!(kinds(it.answered(true, 1)), [Kind::Action, Kind::Kept]);
        assert_eq!((it.kept, it.keeps), ([5, 6], false));
    }

    #[test]
    fn an_unwelcome_drop_leaves() {
        let mut it = visit(5, 1);
        it.answered(false, 0);
        assert_eq!(kinds(it.drop()), [Kind::Leave, Kind::Finish]);
        assert!(it.finished);
    }

    #[test]
    fn the_first_version_has_no_end() {
        let mut it = visit(1, 1);
        it.answered(true, 1);
        assert_eq!(kinds(it.drop()), [Kind::Drop, Kind::Finish]);
    }

    #[test]
    fn who_speaks_nothing_is_not_visited() {
        for version in [None, Some(0)] {
            let mut it = Visit::default();
            assert!(!it.meet(version));
            assert!(it.finished);
        }
        let mut it = Visit::default();
        assert!(it.meet(Some(77)));
        assert_eq!(it.version, VERSION);
    }

    #[test]
    fn actions() {
        let mut it = visit(5, action::MOVE);
        assert_eq!(it.offer(action::MOVE).as_slice(), [Step { kind: Kind::Action, action: action::MOVE }]);
        assert_eq!(it.proposed, action::NONE);
        let steps = it.answered(true, action::MOVE);
        assert_eq!(steps.as_slice(), [Kind::Here.into(), Step { kind: Kind::Action, action: action::MOVE }]);
        assert_eq!(it.proposed, action::MOVE);
        // Nobody can do anything
        assert_eq!(it.offer(0).as_slice(), [Kind::Here.into(), Step { kind: Kind::Action, action: action::MOVE }]);
    }

    #[test]
    fn numbers_in_messages() {
        assert_eq!((greeting(5, 3), greeting(4, 4)), (5 << 24, 4 << 24 | 1));
        assert_eq!((packed(3, 4), packed(3, -1)), (3 << 16 | 4, u32::MAX));
    }
}
