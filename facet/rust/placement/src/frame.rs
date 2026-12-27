// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What people get hold of at the frame of a window, how the pointer looks then, and how keys pull instead of it.
use crate::snap::Gravity::{self, Bottom, BottomLeft, BottomRight, Center, Left, Right, Top, TopLeft, TopRight};
use facet_geometry::Point;

/// The edges that move with the pointer at a part of the frame, which has the number of `Qt::WindowFrameSection`. In the
/// middle of the title bar, the whole window does.
pub fn held(section: u32) -> Gravity {
    match section {
        1 => Left,
        2 => TopLeft,
        3 => Top,
        4 => TopRight,
        5 => Right,
        6 => BottomRight,
        7 => Bottom,
        8 => BottomLeft,
        _ => Center,
    }
}

/// The numbers of `Qt::CursorShape` and of KWin's `ExtendedCursor`.
pub fn pointer(gravity: Gravity, moving: bool) -> i32 {
    match gravity {
        TopLeft => 0x100,
        Top => 0x101,
        TopRight => 0x102,
        Right => 0x103,
        Left => 0x104,
        BottomRight => 0x105,
        Bottom => 0x106,
        BottomLeft => 0x107,
        // A hand that holds something, or the usual arrow
        Center => if moving { 18 } else { 0 },
    }
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Not for this
    Other,
    Step,
    Finish,
    Cancel,
}

/// What a key, with the number that Qt gives it, does while somebody pulls a window. Steps move `at`, small ones with the
/// control key and big ones with the alt key.
pub fn key(key: u32, control: bool, alt: bool, at: &mut Point) -> Key {
    let step = if control { 1.0 } else if alt { 32.0 } else { 8.0 };
    match key {
        0x0100_0012 => at.x -= step,
        0x0100_0013 => at.y -= step,
        0x0100_0014 => at.x += step,
        0x0100_0015 => at.y += step,
        // Space, and both keys that end a line
        0x20 | 0x0100_0004 | 0x0100_0005 => return Key::Finish,
        0x0100_0000 => return Key::Cancel,
        _ => return Key::Other,
    }
    Key::Step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!([0, 1, 2, 8, 9, 10].map(held), [Center, Left, TopLeft, BottomLeft, Center, Center]);
        assert_eq!([held(4), held(7)].map(|gravity| pointer(gravity, true)), [0x102, 0x106]);
        assert_eq!([true, false].map(|moving| pointer(Center, moving)), [18, 0]);
    }

    #[test]
    fn keys() {
        let mut at = Point { x: 10.5, y: 20.0 };
        assert_eq!(key(0x0100_0012, false, false, &mut at), Key::Step);
        assert_eq!(key(0x0100_0015, true, true, &mut at), Key::Step);
        assert_eq!(key(0x0100_0013, false, true, &mut at), Key::Step);
        assert_eq!((at.x, at.y), (2.5, -11.0));
        assert_eq!([0x20, 0x0100_0000, 0x41].map(|number| key(number, false, false, &mut at)), [Key::Finish, Key::Cancel, Key::Other]);
        assert_eq!((at.x, at.y), (2.5, -11.0));
    }
}
