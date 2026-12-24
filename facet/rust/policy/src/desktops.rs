// SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
// SPDX-FileCopyrightText: 2012 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pager fills rows from left to right. The final row can be short and some rows can be empty.

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    Up,
    Down,
    Right,
    Left,
    Next,
    Previous,
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Grid {
    pub columns: i32,
    pub rows: i32,
}

pub fn layout(count: u32, rows: u32) -> Grid {
    let rows = rows.min(count).max(1);
    Grid { columns: count.div_ceil(rows) as i32, rows: rows as i32 }
}

/// The desktop next to `index`, or `index` itself at the end of a row or column. With `wrap` it goes on at the other end,
/// where the last row can be shorter.
pub fn neighbor(count: i32, width: i32, index: i32, direction: Direction, wrap: bool) -> i32 {
    use Direction::*;
    if !(0..count).contains(&index) || width <= 0 {
        return index;
    }
    let (first, end, step) = match direction {
        Next | Previous => (0, count, 1),
        Up | Down => (index % width, count, width),
        Left | Right => {
            let first = index - index % width;
            (first, first.saturating_add(width).min(count), 1)
        }
    };
    let last = first + ((end - 1 - first) / step) * step;
    if matches!(direction, Up | Left | Previous) {
        if index > first { index - step } else if wrap { last } else { index }
    } else if index < last {
        index + step
    } else if wrap {
        first
    } else {
        index
    }
}

/// How far a swipe has to go, as a part of the screen, to change over when it ends.
const FAR_ENOUGH: f64 = 0.25;

/// Where a swipe ends that moved `offset` screens along one axis.
pub fn swipe(count: i32, width: i32, index: i32, horizontal: bool, offset: f64, wrap: bool) -> i32 {
    use Direction::*;
    let direction = match (horizontal, offset) {
        (true, x) if x <= -FAR_ENOUGH => Left,
        (true, x) if x >= FAR_ENOUGH => Right,
        (false, y) if y <= -FAR_ENOUGH => Up,
        (false, y) if y >= FAR_ENOUGH => Down,
        _ => return index,
    };
    neighbor(count, width, index, direction, wrap)
}

#[cfg(test)]
mod tests {
    use super::Direction::*;
    use super::*;

    #[test]
    fn short_rows_and_empty_rows() {
        assert_eq!(layout(7, 3), Grid { columns: 3, rows: 3 });
        assert_eq!(layout(5, 4), Grid { columns: 2, rows: 4 });
        assert_eq!(neighbor(5, 2, 1, Up, true), 3);
        assert_eq!(neighbor(5, 2, 3, Down, false), 3);
        assert_eq!(neighbor(5, 2, 3, Down, true), 1);
        assert_eq!(neighbor(5, 2, 4, Left, true), 4);
        assert_eq!(neighbor(5, 2, 4, Next, true), 0);
        assert_eq!(neighbor(5, 2, 0, Previous, false), 0);
        assert_eq!(neighbor(0, 0, -1, Right, true), -1);
    }

    #[test]
    fn swipes() {
        assert_eq!(swipe(3, 2, 0, true, 0.25, false), 1);
        assert_eq!(swipe(3, 2, 0, false, -0.25, true), 2);
        assert_eq!(swipe(3, 2, 0, false, 0.2499, true), 0);
        assert_eq!(swipe(3, 2, 0, false, f64::NAN, true), 0);
    }
}
