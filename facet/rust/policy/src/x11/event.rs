// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which window an event is about, and what it takes to show or hide one.

/// Where an event of the X server has the window that it is about: which one of the numbers after its first four bytes.
/// `shape` is the kind of event that tells of new shapes, which the server chooses when it starts.
pub fn window_place(kind: u8, shape: u8) -> Option<usize> {
    match kind {
        // Keys, buttons and the pointer: after the time and the root window
        2..=8 => Some(2),
        // The focus, drawing, visibility, wishes for a size, properties, colors and messages
        9 | 10 | 12..=15 | 25 | 28 | 32 | 33 => Some(0),
        // Everything that parents hear of as well: after the window that hears of it
        16..=24 | 26 | 27 => Some(1),
        _ if kind == shape => Some(0),
        _ => None,
    }
}

/// The numbers are those of `X11Window::MappingState`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mapping {
    /// The program doesn't show it.
    Withdrawn,
    Mapped,
    Unmapped,
    /// It should be hidden, but its picture is still of use.
    Kept,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub map: bool,
    pub unmap: bool,
    /// Windows that are only kept are below all others.
    pub restack: bool,
}

/// What the X server has to be told when a window goes from one state to another one.
pub fn change(from: Mapping, to: Mapping) -> Change {
    let there = matches!(from, Mapping::Mapped | Mapping::Kept);
    Change { map: !there && to != Mapping::Unmapped, unmap: there && to == Mapping::Unmapped, restack: from == Mapping::Kept || to == Mapping::Kept }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert_eq!([2, 6, 8, 9, 14, 16, 23, 25, 27, 28, 33].map(|kind| window_place(kind, 64)), [2, 2, 2, 0, 0, 1, 1, 0, 1, 0, 0].map(Some));
        assert_eq!([0, 1, 11, 29, 31, 34, 65].map(|kind| window_place(kind, 64)), [None; 7]);
        assert_eq!(window_place(64, 64), Some(0));
    }

    #[test]
    fn changes() {
        use Mapping::*;
        let told = |from, to| { let change = change(from, to); (change.map, change.unmap, change.restack) };
        assert_eq!([told(Withdrawn, Mapped), told(Unmapped, Mapped), told(Kept, Mapped)], [(true, false, false), (true, false, false), (false, false, true)]);
        assert_eq!([told(Withdrawn, Unmapped), told(Mapped, Unmapped), told(Kept, Unmapped)], [(false, false, false), (false, true, false), (false, true, true)]);
        assert_eq!([told(Withdrawn, Kept), told(Mapped, Kept), told(Unmapped, Kept)], [(true, false, true), (false, false, true), (true, false, true)]);
    }
}
