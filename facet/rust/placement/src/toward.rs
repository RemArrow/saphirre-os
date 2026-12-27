// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window to switch to in a direction.

/// The middle of a window.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Middle {
    pub x: i32,
    pub y: i32,
}

/// As in `KWin::Workspace::Direction`. No window comes before or after another one.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    North,
    East,
    South,
    West,
    Previous,
    Next,
}

/// The number of the closest window in a direction, or else of the closest one from the other end of a desk of this size.
/// The first one wins if several are as close.
pub fn toward(windows: &[Middle], from: Middle, (width, height): (i32, i32), direction: Direction) -> Option<usize> {
    let other_end = match direction {
        Direction::North => Middle { y: height, ..from },
        Direction::East => Middle { x: 0, ..from },
        Direction::South => Middle { y: 0, ..from },
        Direction::West => Middle { x: width, ..from },
        Direction::Previous | Direction::Next => return None,
    };
    closest(windows, from, direction).or_else(|| closest(windows, other_end, direction))
}

fn closest(windows: &[Middle], from: Middle, direction: Direction) -> Option<usize> {
    let price = |window: &Middle| {
        let (right, down) = (window.x.wrapping_sub(from.x), window.y.wrapping_sub(from.y));
        let (ahead, aside) = match direction {
            Direction::North => (down.wrapping_neg(), right),
            Direction::East => (right, down),
            Direction::South => (down, right),
            _ => (right.wrapping_neg(), down),
        };
        let aside = aside.wrapping_abs();
        // The further ahead it is, the more it can be off to the side.
        (ahead > 0).then(|| ahead.wrapping_add(aside).wrapping_add(aside.wrapping_mul(aside) / ahead))
    };
    let prices = windows.iter().enumerate().filter_map(|(i, window)| Some((price(window)?, i)));
    prices.min().map(|(_, i)| i)
}

#[cfg(test)]
mod tests {
    use super::{Direction::*, *};

    const DESK: (i32, i32) = (1000, 800);

    fn at(x: i32, y: i32) -> Middle { Middle { x, y } }

    #[test]
    fn straight_ahead_is_closer() {
        let windows = [at(300, 100), at(500, 400), at(500, 420), at(100, 700)];
        assert_eq!(toward(&windows, at(100, 400), DESK, East), Some(1));
        assert_eq!(toward(&windows, at(500, 700), DESK, North), Some(2));
        assert_eq!(toward(&windows, at(500, 700), DESK, West), Some(3));
        assert_eq!(toward(&windows, at(300, 90), DESK, South), Some(0));
    }

    #[test]
    fn goes_on_at_the_other_end() {
        let windows = [at(200, 400), at(800, 400)];
        assert_eq!(toward(&windows, at(900, 400), DESK, East), Some(0));
        assert_eq!(toward(&windows, at(100, 400), DESK, West), Some(1));
        assert_eq!(toward(&windows, at(200, 100), DESK, North), Some(0));
        assert_eq!(toward(&windows, at(800, 700), DESK, South), Some(1));
    }

    #[test]
    fn nothing_there() {
        assert_eq!(toward(&[], at(5, 5), DESK, East), None);
        assert_eq!(toward(&[at(5, 9)], at(5, 5), DESK, Next), None);
        // Even with the end of the desk
        assert_eq!(toward(&[at(0, 5)], at(5, 5), DESK, East), None);
        // As close as another one
        assert_eq!(toward(&[at(9, 5), at(9, 5)], at(5, 5), DESK, East), Some(0));
        assert_eq!(toward(&[at(i32::MAX, i32::MIN)], at(-5, 5), DESK, East), Some(0));
    }
}
