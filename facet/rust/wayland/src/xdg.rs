// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the numbers of the xdg shell mean, and what a commit does to a window or a popup.
use crate::commit::Size;

/// Up to nine numbers for a list that goes to a program.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Numbers {
    pub count: u32,
    pub numbers: [u32; 9],
}

impl Numbers {
    fn new(numbers: impl Iterator<Item = u32>) -> Self {
        let mut list = Self::default();
        for (place, number) in list.numbers.iter_mut().zip(numbers) {
            *place = number;
            list.count += 1;
        }
        list
    }
}

// Qt::Edge
const TOP: u32 = 1;
const LEFT: u32 = 2;
const RIGHT: u32 = 4;
const BOTTOM: u32 = 8;

/// The edges behind the number of an anchor or a gravity.
pub fn edges(number: u32) -> Option<u32> {
    [0, TOP, BOTTOM, LEFT, RIGHT, TOP | LEFT, BOTTOM | LEFT, TOP | RIGHT, BOTTOM | RIGHT].get(number as usize).copied()
}

/// The `Gravity::Kind` behind the edge that a program wants to be resized at.
pub fn gravity(edge: u32) -> Option<u32> {
    Some(match edge {
        0 => 0,
        1 => 3,
        2 => 4,
        4 => 1,
        5 => 5,
        6 => 7,
        8 => 2,
        9 => 6,
        10 => 8,
        _ => return None,
    })
}

/// The states of a window as the protocol numbers them. The flags are `XdgToplevelInterface::State`; a program only gets
/// what its version knows.
pub fn states(flags: u32, version: u32) -> Numbers {
    // Which flags it takes, the number for the program, and since which version
    const STATES: [(u32, u32, u32); 9] =
        [(3, 1, 1), (4, 2, 1), (8, 3, 1), (0x10, 4, 1), (0x20, 5, 2), (0x40, 7, 2), (0x80, 6, 2), (0x100, 8, 2), (0x200, 9, 6)];
    Numbers::new(STATES.iter().filter(|(needed, _, since)| flags & needed == *needed && version >= *since).map(|state| state.1))
}

/// What the window manager can do, from `XdgToplevelInterface::Capability`: the same order as in the protocol.
pub fn capabilities(flags: u32) -> Numbers { Numbers::new((0..4).filter(|bit| flags & (1 << bit) != 0).map(|bit| bit + 1)) }

/// What a commit does to a window or a popup.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Apply,
    /// It is gone, and starts from the beginning the next time.
    Reset,
    /// A mistake: there is a picture before anybody said how big it should be.
    TooEarly,
}

pub fn step(picture: bool, configured: bool, had_picture: bool) -> Step {
    match (picture, configured, had_picture) {
        (true, false, _) => Step::TooEarly,
        (false, _, true) => Step::Reset,
        _ => Step::Apply,
    }
}

/// Which limits of a window contradict each other, the width first. Zero is no limit.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Conflict {
    None,
    Width,
    Height,
}

pub fn conflict(min: Size, max: Size) -> Conflict {
    let wrong = |min: f64, max: f64| min > 0.0 && max > 0.0 && min > max;
    if wrong(min.width, max.width) {
        Conflict::Width
    } else if wrong(min.height, max.height) {
        Conflict::Height
    } else {
        Conflict::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(numbers: Numbers) -> Vec<u32> { numbers.numbers[..numbers.count as usize].to_vec() }

    #[test]
    fn numbers_of_the_protocol() {
        assert_eq!(edges(0), Some(0));
        assert_eq!(edges(7), Some(TOP | RIGHT));
        assert_eq!(edges(9), None);
        assert_eq!(gravity(8), Some(2));
        assert_eq!([3, 7, 11, u32::MAX].map(gravity), [None; 4]);
    }

    #[test]
    fn states_a_program_knows() {
        assert_eq!(list(states(1, 7)), []); // only in one direction
        assert_eq!(list(states(3 | 0x10, 1)), [1, 4]);
        assert_eq!(list(states(0x3ff, 1)), [1, 2, 3, 4]);
        assert_eq!(list(states(0x3ff, 5)), [1, 2, 3, 4, 5, 7, 6, 8]);
        assert_eq!(list(states(0x3ff, 6)), [1, 2, 3, 4, 5, 7, 6, 8, 9]);
        assert_eq!(list(capabilities(0b1101)), [1, 3, 4]);
    }

    #[test]
    fn commits() {
        assert_eq!(step(false, false, false), Step::Apply); // the first one, without a picture
        assert_eq!(step(true, false, true), Step::TooEarly);
        assert_eq!(step(true, true, false), Step::Apply);
        assert_eq!(step(false, true, true), Step::Reset);
    }

    #[test]
    fn limits() {
        let size = |width, height| Size { width, height };
        assert_eq!(conflict(size(100.0, 100.0), size(0.0, 0.0)), Conflict::None);
        assert_eq!(conflict(size(100.0, 100.0), size(100.0, 99.0)), Conflict::Height);
        assert_eq!(conflict(size(100.0, 100.0), size(99.0, 99.0)), Conflict::Width);
    }
}
