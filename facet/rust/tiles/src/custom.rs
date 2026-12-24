// SPDX-FileCopyrightText: 2022 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{BOTTOM, FLOATING, HORIZONTAL, LEFT, RIGHT, ROOT, Rect, SCREEN, Size, TOP, VERTICAL, center, constrain, height, max, min, rect, width};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub rect: Rect,
    pub direction: i32,
    pub count: i32,
}

/// Index in this parent. If none, continue the search one level up.
/// Even floating children are traversed as a single row by keyboard shortcuts.
pub fn neighbour(index: i32, count: i32, direction: i32, edge: i32) -> i32 {
    let (before, after) = if direction == VERTICAL { (TOP, BOTTOM) } else { (LEFT, RIGHT) };
    if before == edge && index > 0 {
        index - 1
    } else if after == edge && index >= -1 && index < count.saturating_sub(1) {
        index + 1
    } else {
        -1
    }
}

#[repr(C)]
#[derive(Debug)]
pub struct Resize {
    pub rect: Rect,
    pub allowed: bool,
    pub neighbours: bool,
}

pub fn begin(current: Rect, target: Rect, minimum: Size, parent: Layout, locked: bool) -> Resize {
    let bounded = constrain(target.intersected(&SCREEN), minimum);
    let floating = parent.direction == FLOATING;
    Resize {
        rect: if floating { target.intersected(&parent.rect) } else { bounded },
        allowed: target != current && !(bounded.right > 1.0 || bounded.bottom > 1.0),
        neighbours: !locked && !floating && parent.direction != ROOT,
    }
}

impl Resize {
    /// A neighbour can resize us in turn. Read our live geometry after each change.
    pub fn next(&self, current: Rect, after: i32) -> i32 {
        let r = self.rect;
        let changes = [(LEFT, current.left != r.left), (TOP, current.top != r.top),
                       (RIGHT, current.right != r.right), (BOTTOM, current.bottom != r.bottom)];
        changes.into_iter().skip_while(|&(edge, _)| after != 0 && edge != after)
            .skip(usize::from(after != 0)).find(|&(_, changed)| changed).map_or(0, |(edge, _)| edge)
    }

    /// Equality also stops the resize. Changes made on earlier edges stand.
    pub fn offer(&self, edge: i32, other: &mut Rect, minimum: Size) -> bool {
        match edge {
            LEFT => other.right = self.rect.left,
            TOP => other.bottom = self.rect.top,
            RIGHT => other.left = self.rect.right,
            BOTTOM => other.top = self.rect.bottom,
            _ => return false,
        }
        let too_small = if edge == LEFT || edge == RIGHT { width(*other) <= minimum.width } else { height(*other) <= minimum.height };
        !too_small
    }

    /// Use the edge the neighbour actually accepted, or the edge of the screen.
    pub fn accept(&mut self, edge: i32, other: Option<Rect>) {
        match edge {
            LEFT => self.rect.left = other.map_or(0.0, |r| r.right),
            TOP => self.rect.top = other.map_or(0.0, |r| r.bottom),
            RIGHT => self.rect.right = other.map_or(1.0, |r| r.left),
            BOTTOM => self.rect.bottom = other.map_or(1.0, |r| r.top),
            _ => {}
        }
    }
}

pub fn fit(child: Rect, parent: Rect, direction: i32) -> Rect {
    let clipped = child.intersected(&parent);
    match direction {
        HORIZONTAL => Rect { top: parent.top, bottom: parent.bottom, ..clipped },
        VERTICAL => Rect { left: parent.left, right: parent.right, ..clipped },
        _ => clipped,
    }
}

/// After fitting all children, stretch the first and then the last, even if they are the same child.
pub fn stretch(child: &mut Rect, parent: Rect, direction: i32, first: bool, locked: bool) -> bool {
    if first {
        match direction {
            HORIZONTAL => child.left = parent.left,
            VERTICAL => child.top = parent.top,
            _ => {}
        }
    } else if !locked && direction != FLOATING {
        child.right = parent.right;
        child.bottom = parent.bottom;
    } else {
        return false;
    }
    true
}

fn move_to(r: Rect, x: f64, y: f64) -> Rect { Rect::new(x, y, r.right + (x - r.left), r.bottom + (y - r.top)) }

pub fn move_by(r: Rect, direction: i32, output: Size, dx: f64, dy: f64) -> Option<Rect> {
    (direction == FLOATING).then(|| move_to(r, r.left + dx / output.width, r.top + dy / output.height))
}

#[repr(C)]
#[derive(Debug)]
pub struct Split {
    pub first: Rect,
    pub second: Rect,
    pub sibling: bool,
    pub pair: bool,
}

pub fn split(r: Rect, parent: Layout, last: Rect, direction: i32) -> Split {
    let sibling = parent.direction != ROOT && (parent.count < 2 || parent.direction == direction);
    let mut first = r;
    let second = match direction {
        HORIZONTAL => {
            first.right = r.left + width(r) / 2.0;
            move_to(first, first.left + width(first), first.top)
        }
        VERTICAL => {
            first.bottom = r.top + height(r) / 2.0;
            move_to(first, first.left, first.top + height(first))
        }
        _ => {
            let (start, bounds, offset, h) = if sibling { (r, parent.rect, 0.1, 0.2) } else { (last, r, 0.05, 0.25) };
            let new = rect(start.left + offset, start.top + offset, 0.3, h);
            Rect::new(max(new.left, bounds.left), max(new.top, bounds.top), min(new.right, bounds.right), min(new.bottom, bounds.bottom))
        }
    };
    Split { first, second, sibling, pair: direction != FLOATING }
}

/// With two neighbours each takes half of the hole. With one it takes the whole hole.
pub fn fill(gap: Rect, direction: i32, before: bool, both: bool, neighbour: &mut Rect) -> bool {
    let (x, y) = center(gap);
    match (direction, before) {
        (HORIZONTAL, true) => neighbour.right = if both { x } else { gap.right },
        (HORIZONTAL, false) => neighbour.left = if both { x } else { gap.left },
        (VERTICAL, true) => neighbour.bottom = if both { y } else { gap.bottom },
        (VERTICAL, false) => neighbour.top = if both { y } else { gap.top },
        _ => return false,
    }
    true
}
