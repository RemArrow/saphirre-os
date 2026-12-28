// SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Something from a Wayland program is dragged over an X window. The window hears that it entered, where it is, and that it
//! left or was dropped (the XDND protocol). It answers each position, and until it has, it gets no further one.

use crate::names::{DragNames, action};
use crate::selection::NONE;
use crate::steps::Steps;

/// The version of XDND that we speak.
pub const VERSION: u32 = 5;

/// So many types fit into the message for entering.
pub const IN_MESSAGE: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    /// Send the window a message: `what` is its type, and `numbers` come after our own window.
    #[default]
    Send,
    /// Tell the window where the pointer is.
    Here,
    /// Tell the window the position that it did not get before.
    Kept,
    /// Tell the source what will happen: `what`.
    Action,
    /// Tell the source that the window has everything.
    Received,
    /// Tell the source that nobody takes it here.
    Refused,
    /// Tell the source that the window is gone with what was dropped on it.
    Lost,
    /// The visit is over. Nothing comes after this.
    Finish,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Step {
    pub kind: Kind,
    pub what: u32,
    pub numbers: [u32; 4],
}

impl From<Kind> for Step {
    fn from(kind: Kind) -> Self {
        Step { kind, ..Default::default() }
    }
}

fn send(what: u32, numbers: [u32; 4]) -> Step {
    Step { kind: Kind::Send, what, numbers }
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
        let what = [wanted, action::COPY, action::MOVE].into_iter().find(|&action| self.can(action)).unwrap_or(wanted);
        steps.push(Step { kind: Kind::Action, what, ..Default::default() });
    }

    /// The source can do this now.
    pub fn offer(&mut self, supported: u32) -> Steps<Step> {
        self.supported = supported;
        let mut steps = Steps::default();
        self.negotiate(&mut steps);
        steps
    }

    /// The pointer is over the window now. `types` are the names of what the source has, and more than three are in a list.
    pub fn enter(&mut self, types: &[u32], names: &DragNames) -> Step {
        self.entered = true;
        let mut numbers = [self.version << 24 | u32::from(types.len() > IN_MESSAGE), NONE, NONE, NONE];
        let first = types.iter().take(IN_MESSAGE).filter(|&&atom| atom != NONE);
        numbers[1..].iter_mut().zip(first).for_each(|(to, &atom)| *to = atom);
        send(names.enter, numbers)
    }

    /// Sends the position, or keeps it for later.
    pub fn moved(&mut self, position: [i16; 2], names: &DragNames) -> Steps<Step> {
        if self.unanswered {
            (self.kept, self.keeps) = (position.map(i32::from), true);
            return Steps::default();
        }
        self.unanswered = true;
        [send(names.position, [0, packed(position), 0, names.atom(self.proposed)])].into()
    }

    /// The window answers a position. `wish` is the name of what it would like.
    pub fn answered(&mut self, accepts: bool, wish: u32, names: &DragNames) -> Steps<Step> {
        (self.accepts, self.unanswered) = (accepts, false);
        let mut steps = Steps::default();
        if !self.drop_wanted {
            self.preferred = names.action(wish);
            self.negotiate(&mut steps);
        }
        if std::mem::take(&mut self.keeps) {
            steps.push(Kind::Kept.into());
        } else if self.drop_wanted {
            self.settle(&mut steps, names);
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

    /// The window does not exist any more, so it will never answer.
    pub fn gone(&mut self) -> Steps<Step> {
        let mut steps = Steps::from([if self.drop_wanted { Kind::Lost } else { Kind::Refused }.into()]);
        self.finish(&mut steps);
        steps
    }

    /// The pointer is somewhere else now.
    pub fn leave(&mut self, names: &DragNames) -> Steps<Step> {
        let mut steps = Steps::default();
        // After a drop, the window still has to fetch the data
        if !self.drop_wanted && !self.finished {
            if self.entered {
                steps.push(send(names.leave, [0; 4]));
            }
            self.finish(&mut steps);
        }
        steps
    }

    pub fn drop(&mut self, names: &DragNames) -> Steps<Step> {
        self.drop_wanted = true;
        let mut steps = Steps::default();
        self.settle(&mut steps, names);
        steps
    }

    /// Drops, if the window knows everything by now.
    fn settle(&mut self, steps: &mut Steps<Step>, names: &DragNames) {
        if !self.entered || self.unanswered || self.dropped {
            return;
        }
        self.dropped = true;
        steps.push(send(if self.accepts { names.drop } else { names.leave }, [0; 4]));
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

/// Where the pointer is, in one number. A negative y spoils the x, as in KWin.
fn packed([x, y]: [i16; 2]) -> u32 {
    (i32::from(x) << 16 | i32::from(y)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: DragNames = DragNames { enter: 10, position: 11, status: 12, leave: 13, drop: 14, finished: 15, copy: 21, to_move: 22 };
    const DROP: Step = Step { kind: Kind::Send, what: 14, numbers: [0; 4] };
    const LEAVE: Step = Step { kind: Kind::Send, what: 13, numbers: [0; 4] };

    fn action(what: u32) -> Step {
        Step { kind: Kind::Action, what, numbers: [0; 4] }
    }

    fn position(place: u32, action: u32) -> Step {
        send(NAMES.position, [0, place, 0, action])
    }

    fn visit(version: u32, supported: u32) -> Visit {
        let mut it = Visit::default();
        assert!(it.meet(Some(version)));
        it.offer(supported);
        it.enter(&[], &NAMES);
        assert_eq!(it.moved([1, 2], &NAMES).count, 1);
        it
    }

    #[test]
    fn a_drop_waits_for_the_answer() {
        let mut it = visit(5, 3);
        assert_eq!(it.drop(&NAMES).as_slice(), []);
        assert_eq!(it.answered(true, 22, &NAMES).as_slice(), [DROP]);
        assert_eq!(it.leave(&NAMES).as_slice(), []);
        assert_eq!(it.done().as_slice(), [Kind::Received.into(), Kind::Finish.into()]);
    }

    #[test]
    fn positions_wait_too() {
        let mut it = visit(5, 1);
        assert_eq!(it.moved([3, 4], &NAMES).count, 0);
        assert_eq!(it.moved([5, -6], &NAMES).count, 0);
        assert_eq!(it.answered(true, 21, &NAMES).as_slice(), [action(action::COPY), Kind::Kept.into()]);
        assert_eq!((it.kept, it.keeps), ([5, -6], false));
        assert_eq!(it.moved([5, 6], &NAMES).as_slice(), [position(5 << 16 | 6, 21)]);
    }

    #[test]
    fn an_unwelcome_drop_leaves() {
        let mut it = visit(5, 1);
        it.answered(false, 0, &NAMES);
        assert_eq!(it.drop(&NAMES).as_slice(), [LEAVE, Kind::Finish.into()]);
        assert!(it.finished);
    }

    #[test]
    fn the_first_version_has_no_end() {
        let mut it = visit(1, 1);
        it.answered(true, 21, &NAMES);
        assert_eq!(it.drop(&NAMES).as_slice(), [DROP, Kind::Finish.into()]);
    }

    #[test]
    fn who_speaks_nothing_is_not_visited() {
        for version in [None, Some(0)] {
            let mut it = Visit::default();
            assert!(!it.meet(version));
            assert!(it.finished);
        }
        let mut it = Visit::default();
        assert!(it.meet(Some(u32::MAX)));
        assert_eq!(it.version, VERSION);
    }

    #[test]
    fn a_window_can_vanish_at_any_time() {
        let mut it = visit(5, 1);
        assert_eq!(it.gone().as_slice(), [Kind::Refused.into(), Kind::Finish.into()]);
        let mut it = visit(5, 1);
        it.drop(&NAMES);
        assert_eq!(it.gone().as_slice(), [Kind::Lost.into(), Kind::Finish.into()]);
        let mut it = visit(5, 1);
        it.answered(true, 21, &NAMES);
        it.drop(&NAMES);
        assert_eq!(it.gone().as_slice(), [Kind::Lost.into(), Kind::Finish.into()]);
    }

    #[test]
    fn actions() {
        let mut it = visit(5, action::MOVE);
        assert_eq!(it.offer(action::MOVE).as_slice(), [action(action::MOVE)]);
        assert_eq!(it.proposed, action::NONE);
        assert_eq!(it.answered(true, 22, &NAMES).as_slice(), [Kind::Here.into(), action(action::MOVE)]);
        assert_eq!(it.proposed, action::MOVE);
        // Nobody can do anything
        assert_eq!(it.offer(0).as_slice(), [Kind::Here.into(), action(action::MOVE)]);
    }

    #[test]
    fn what_the_window_hears_first() {
        let mut it = Visit::default();
        it.meet(Some(4));
        assert_eq!(it.enter(&[7, NONE, 8], &NAMES), send(10, [4 << 24, 7, 8, NONE]));
        assert_eq!(it.enter(&[NONE, 7, 8, 9], &NAMES), send(10, [4 << 24 | 1, 7, 8, NONE]));
        assert_eq!(it.enter(&[], &NAMES), send(10, [4 << 24, NONE, NONE, NONE]));
        assert_eq!((packed([3, 4]), packed([3, -1])), (3 << 16 | 4, u32::MAX));
    }
}
