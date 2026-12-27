// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 1997-2002 Cristian Tibirna <tibirna@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2022 Natalie Clarius <natalie_clarius@yahoo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decides where windows go: new ones, those that are sent to the next edge from the keyboard, those that come close to
//! something while they are moved or resized, or leave the screen, those that end up off the screen, and which one is above the other. Also how
//! hard it is to get the pointer from one screen to the next, how big a window may be, and what maximizing makes of it.
#![forbid(unsafe_code)]
pub mod area;
pub mod commit;
pub mod drag;
pub mod frame;
pub mod limits;
pub mod maximize;
pub mod plan;
pub mod restack;
pub mod room;
mod snap;
mod stack;
pub mod toward;
pub mod x11;
#[cfg(test)]
mod tests;

use facet_geometry::Rect;
pub use snap::{Gravity, Zones, snap_position, snap_size};
pub use stack::{Constraints, Layered};

/// Another window on the same desktop.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Other {
    pub frame: Rect<f64>,
    /// How bad it is to cover it. 0 for windows that are kept below others.
    pub weight: i32,
}

/// Finds the first place where a window covers nothing, going through rows from the top left. If there is none, takes
/// the place where it covers least.
///
/// This is SmartPlacement by Cristian Tibirna, with ideas from fvwm (by Anthony Martin) and from xfce (by Balaji Ramani).
/// Only places right next to another window or to the edge of the area are worth trying.
pub fn smart((width, height): (f64, f64), area: &Rect<f64>, others: &[Other]) -> (i32, i32) {
    let available = area.bottom - area.top;
    let (left, top) = (area.left as i32, area.top as i32);
    let right = (area.left + (area.right - area.left)).floor() as i32;
    let bottom = (area.top + available).floor() as i32;
    let (width, height) = (width.ceil() as i32, height.ceil() as i32);
    let too_tall = f64::from(height) >= available;
    let others: Vec<(Rect<i32>, i32)> = others.iter().map(|other| (whole(&other.frame), other.weight)).collect();

    let (mut x, mut y) = (left, top);
    let mut least = None;
    let mut best = (left, top);
    while y + height <= bottom || too_tall {
        if x + width > right {
            // Nothing in this row is free. On to the next one.
            let edges = others.iter().flat_map(|(other, _)| [other.bottom, other.top - height]);
            (x, y) = (left, next(y, bottom, height, edges));
        } else {
            let here = Rect::new(x, y, x + width, y + height);
            let covered = others.iter().map(|(other, weight)| i64::from(*weight) * size(&here.intersected(other))).sum::<i64>();
            if least.is_none_or(|least| covered < least) {
                (least, best) = (Some(covered), (x, y));
            }
            if covered == 0 {
                break;
            }
            let in_this_row = others.iter().filter(|(other, _)| y < other.bottom && other.top < y + height);
            x = next(x, right, width, in_this_row.flat_map(|(other, _)| [other.right, other.left - width]));
        }
        if y >= bottom {
            break;
        }
    }
    if too_tall { (best.0, top) } else { best }
}

fn whole(frame: &Rect<f64>) -> Rect<i32> {
    let (left, top) = (frame.left as i32, frame.top as i32);
    let right = (f64::from(left) + (frame.right - frame.left)) as i32;
    Rect::new(left, top, right, (f64::from(top) + (frame.bottom - frame.top)) as i32)
}

fn size(rect: &Rect<i32>) -> i64 { i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top) }

/// The closest of the `edges` behind `from`, but at most where the window ends at `end`.
fn next(from: i32, end: i32, length: i32, edges: impl Iterator<Item = i32>) -> i32 {
    let last = if end - length > from { end - length } else { end };
    edges.filter(|&edge| edge > from).fold(last, i32::min)
}

/// Moves a window away from others that it would cover completely, by `offset` from their top left corner. Stays where it
/// is if that leads out of the area.
///
/// `others` start with the one at the bottom.
pub fn cascade(window: &Rect<f64>, area: &Rect<f64>, offset: (f64, f64), others: &[Other]) -> Rect<f64> {
    let mut place = *window;
    while let Some(hidden) = hidden_by(&place, area, others) {
        let (x, y) = (hidden.left + offset.0, hidden.top + offset.1);
        place = Rect::new(x, y, place.right + (x - place.left), place.bottom + (y - place.top));
        if place.right > area.right || place.bottom > area.bottom {
            return *window;
        }
    }
    place
}

/// The topmost window that would disappear behind one at `place`. Those that are covered by others already don't count.
fn hidden_by<'a>(place: &Rect<f64>, area: &Rect<f64>, others: &'a [Other]) -> Option<&'a Rect<f64>> {
    let mut covered = Rect::default();
    for other in others.iter().rev().map(|other| &other.frame).filter(|other| other.intersects(place)) {
        if place.contains(other) && !covered.contains(other) {
            return Some(other);
        }
        covered = covered.united(other);
        if covered.contains(area) {
            break;
        }
    }
    None
}

/// Puts each window a step further down and right than the one before.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stagger {
    pub x: i32,
    pub y: i32,
}

const STEP: i32 = 24;

impl Default for Stagger {
    fn default() -> Self { Stagger { x: STEP, y: 2 * STEP } }
}

impl Stagger {
    pub fn next(&mut self, (width, height): (f64, f64), area: &Rect<i32>) -> (i32, i32) {
        let x = Self::advance(&mut self.x, STEP, width, area.left, area.right);
        let y = Self::advance(&mut self.y, 2 * STEP, height, area.top, area.bottom);
        (x, y)
    }

    fn advance(at: &mut i32, step: i32, length: f64, start: i32, end: i32) -> i32 {
        *at = (*at).max(start) + step;
        if *at > (end - start) / 2 {
            *at = start + STEP;
        }
        if f64::from(*at) + length <= f64::from(end) {
            return *at;
        }
        *at = start;
        ((f64::from(end) - length) as i32).max(0)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

/// Where the edge of a window at `from` goes when the window moves or grows towards one side: to the first edge of another
/// window, or to the end of `area`. If it is there already, it goes on to the end of `beyond`, which is behind that.
///
/// With `before`, the other window's edge is the one that it would bump into. Otherwise it is the far one.
pub fn pack(window: &Rect<f64>, area: &Rect<f64>, beyond: &Rect<f64>, others: &[Other], side: Side, from: f64, before: bool) -> f64 {
    let end = |area: &Rect<f64>| match side {
        Side::Left => area.left,
        Side::Right => area.right,
        Side::Up => area.top,
        Side::Down => area.bottom,
    };
    let room = |limit: &f64| if matches!(side, Side::Left | Side::Up) { from > *limit } else { from < *limit };
    let limit = Some(end(area)).filter(room).or_else(|| Some(end(beyond)).filter(room));
    limit.map_or(from, |limit| next_edge(window, others, side, from, limit, before))
}

/// The first edge of another window between `from` and `limit`.
fn next_edge(window: &Rect<f64>, others: &[Other], side: Side, from: f64, limit: f64, before: bool) -> f64 {
    let sideways = matches!(side, Side::Left | Side::Right);
    let mut nearest = limit;
    for Other { frame, .. } in others {
        let beside = if sideways {
            window.top <= frame.bottom - 1.0 && window.bottom - 1.0 >= frame.top
        } else {
            window.left <= frame.right - 1.0 && window.right - 1.0 >= frame.left
        };
        let edge = match (side, before) {
            (Side::Left, true) => frame.right,
            (Side::Left, false) => frame.left - 1.0,
            (Side::Right, true) => frame.left,
            (Side::Right, false) => frame.right + 1.0,
            (Side::Up, true) => frame.bottom,
            (Side::Up, false) => frame.top - 1.0,
            (Side::Down, true) => frame.top,
            (Side::Down, false) => frame.bottom + 1.0,
        };
        let between = if limit < from { nearest < edge && edge < from } else { from < edge && edge < nearest };
        if beside && between {
            nearest = edge;
        }
    }
    nearest
}
