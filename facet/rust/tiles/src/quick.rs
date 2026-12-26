// SPDX-FileCopyrightText: 2022 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Rect, SCREEN, Size, max, min};

// QuickTileFlag values, in creation order. The four corners share both splits.
const LEFT: i32 = 1;
const RIGHT: i32 = 2;
const TOP: i32 = 4;
const BOTTOM: i32 = 8;
const SIDEWAYS: i32 = LEFT | RIGHT;
const VERTICAL: i32 = TOP | BOTTOM;
const MODES: [i32; 8] = [LEFT, RIGHT, TOP, BOTTOM, LEFT | TOP, RIGHT | TOP, LEFT | BOTTOM, RIGHT | BOTTOM];

/// Without the pairs of sides that contradict each other.
pub fn sane(mode: i32) -> i32 {
    let mode = if mode & SIDEWAYS == SIDEWAYS { mode & !SIDEWAYS } else { mode };
    if mode & VERTICAL == VERTICAL { mode & !VERTICAL } else { mode }
}

/// The tile for a window in the tile `old` after the shortcut for `pressed`. The one for a corner always means that corner.
pub fn combined(pressed: i32, old: i32) -> i32 {
    let opposite = match pressed {
        LEFT | RIGHT => pressed ^ SIDEWAYS,
        TOP | BOTTOM => pressed ^ VERTICAL,
        _ => return pressed,
    };
    if (old & SIDEWAYS == 0) != (old & VERTICAL == 0) {
        // From one half of the screen to the other one, or to a quarter.
        old & !opposite | pressed
    } else if old & opposite != 0 {
        old & !opposite
    } else {
        old | pressed
    }
}

/// The tile on the next screen, when a window goes on in the same direction: it arrives at the side it comes from.
pub fn mirrored(mode: i32, sideways: bool, vertical: bool) -> i32 {
    let swap = |mode: i32, along: i32, across: i32| !mode & along | mode & across;
    let mode = if sideways { swap(mode, SIDEWAYS, VERTICAL) } else { mode };
    if vertical { swap(mode, VERTICAL, SIDEWAYS) } else { mode }
}

/// The edge a window crosses to get to the next tile, with the numbers of Qt::Edge. 0 if the mode has no side.
pub fn edge(mode: i32) -> i32 {
    // Of several sides, the last one counts.
    [(BOTTOM, 8), (TOP, 1), (RIGHT, 4), (LEFT, 2)].iter().find(|(side, _)| mode & side != 0).map_or(0, |(_, edge)| *edge)
}

pub fn for_mode(mode: i32) -> i32 { MODES.iter().position(|&m| m == mode).map_or(-1, |index| index as i32) }

pub fn for_border(border: i32) -> i32 {
    // Electric borders start at the top and go clockwise.
    [2, 5, 1, 7, 3, 6, 0, 4].get(border as usize).copied().unwrap_or(-1)
}

fn mode(index: i32) -> i32 { MODES.get(index as usize).copied().unwrap_or(0) }

pub fn initial(index: i32) -> (i32, Rect) {
    let mut r = SCREEN;
    adjust(index, &mut r, true, 0.5);
    adjust(index, &mut r, false, 0.5);
    (mode(index), r)
}

pub fn limit(split: f64, minimum: Size, horizontal: bool) -> f64 {
    let low = if horizontal { minimum.width } else { minimum.height };
    // The minimum can exceed half the screen. KWin stops with an error then.
    min(max(split, low), 1.0 - low)
}

pub fn adjust(index: i32, r: &mut Rect, horizontal: bool, split: f64) -> bool {
    let m = mode(index);
    if horizontal {
        if m & LEFT != 0 { r.right = split; }
        else if m & RIGHT != 0 { r.left = split; }
        else { return false; }
    } else if m & TOP != 0 {
        r.bottom = split;
    } else if m & BOTTOM != 0 {
        r.top = split;
    } else {
        return false;
    }
    true
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Splits {
    pub x: f64,
    pub y: f64,
    pub horizontal: bool,
    pub vertical: bool,
}

pub fn relayout(index: i32, r: Rect) -> Splits {
    let m = mode(index);
    Splits {
        x: if m & LEFT != 0 { r.right } else { r.left },
        y: if m & TOP != 0 { r.bottom } else { r.top },
        horizontal: m & (LEFT | RIGHT) != 0,
        vertical: m & (TOP | BOTTOM) != 0,
    }
}

/// One bit per tile, in creation order. A window in any corner holds both splits.
pub fn reset(occupied: u32) -> Splits {
    Splits { x: 0.5, y: 0.5, horizontal: occupied & 0b1111_0011 == 0, vertical: occupied & 0b1111_1100 == 0 }
}
