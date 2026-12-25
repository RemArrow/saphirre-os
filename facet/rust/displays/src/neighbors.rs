// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2022 Natalie Clarius <natalie_clarius@yahoo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which screen is next to another one.
use facet_geometry::Rect;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    North,
    East,
    South,
    West,
    /// All screens in turn, row by row.
    Previous,
    Next,
}

/// The number of the screen in this direction. At the last one, `wrap` starts again on the other side, else it stays.
pub fn neighbor(screens: &[Rect<i32>], from: usize, direction: Direction, wrap: bool) -> usize {
    use Direction::*;
    let Some(here) = screens.get(from) else { return from };
    let beside = |screen: &Rect<i32>| match direction {
        East | West => screen.top < here.bottom && screen.bottom > here.top,
        South | North => screen.left < here.right && screen.right > here.left,
        Previous | Next => true,
    };
    // An empty screen isn't beside itself, but has to be in the list.
    let mut row: Vec<usize> = (0..screens.len()).filter(|&i| i == from || beside(&screens[i])).collect();
    sort(&mut row, |a, b| {
        let (a, b) = (&screens[a], &screens[b]);
        match direction {
            East | West => middle(a.left, a.right) < middle(b.left, b.right),
            South | North => middle(a.top, a.bottom) < middle(b.top, b.bottom),
            Previous | Next => a.bottom <= b.top || a.top < b.bottom && a.left < b.left,
        }
    });
    let (last, at) = (row.len() - 1, row.iter().position(|&i| i == from).unwrap_or(0));
    row[match direction {
        East | South | Next if at < last => at + 1,
        East | South | Next if wrap => 0,
        West | North | Previous if at > 0 => at - 1,
        West | North | Previous if wrap => last,
        _ => at,
    }]
}

fn middle(start: i32, end: i32) -> i32 { start + (end - start) / 2 }

/// Three screens can each be before the next one in a circle: the first left of the second, the second left of the third,
/// and the third above the first. Rust's own sorting may give up on that, this never does.
fn sort(list: &mut [usize], before: impl Fn(usize, usize) -> bool) {
    for i in 1..list.len() {
        let item = list[i];
        let place = if before(item, list[0]) { 0 } else { (1..i).rev().find(|&j| !before(item, list[j])).map_or(1, |j| j + 1) };
        list[place..=i].rotate_right(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{Direction::*, *};

    // A big one, one to its right, and one below both.
    const DESK: [Rect<i32>; 3] = [Rect { left: 0, top: 0, right: 2560, bottom: 1440 }, Rect { left: 2560, top: 200, right: 4480, bottom: 1280 }, Rect { left: 1500, top: 1440, right: 3420, bottom: 2520 }];

    #[test]
    fn finds_the_way_there_and_back() {
        assert_eq!(neighbor(&DESK, 0, East, false), 1);
        assert_eq!(neighbor(&DESK, 1, West, false), 0);
        assert_eq!(neighbor(&DESK, 1, South, false), 2);
        assert_eq!(neighbor(&DESK, 2, Next, true), 0);
        assert_eq!(neighbor(&DESK, 0, Previous, true), 2);
    }

    #[test]
    fn stays_at_the_border() {
        assert_eq!(neighbor(&DESK, 1, East, false), 1);
        assert_eq!(neighbor(&DESK, 1, East, true), 0);
        // Nothing else is at the height of the lowest one.
        assert_eq!(neighbor(&DESK, 2, East, true), 2);
    }

    #[test]
    fn a_circle_of_screens_is_no_trouble() {
        let circle = [Rect::new(0, 500, 100, 1000), Rect::new(100, 250, 200, 750), Rect::new(200, 0, 300, 300)];
        let mut seen: Vec<usize> = (0..3).map(|i| neighbor(&circle, i, Next, true)).collect();
        seen.sort_unstable();
        assert_eq!(seen, [0, 1, 2]);
    }

    #[test]
    fn strange_screens_are_no_trouble() {
        assert_eq!(neighbor(&[], 0, East, true), 0);
        assert_eq!(neighbor(&[Rect::default()], 0, East, true), 0);
    }
}
