// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The sweep behind every region operation.
//!
//! A region is a list of rectangles, sorted from top to bottom and then from left to right, and cut into
//! *bands*: rectangles of one band share their top and bottom edge and neither touch nor overlap.
//!
//! To combine two regions, a line sweeps from top to bottom and stops at every edge of a band:
//!
//! ```text
//!   a |---------------|
//!     |     left      |
//!   b |            |---------------|
//!     |            |  |            |
//!   c |------------|--|   right    |
//!                  |               |
//!   d              |---------------|
//! ```
//!
//! Between two stops, here a-b, b-c and c-d, there is only the left region, both, or only the right one.
//! What an operation keeps in each of these cases is all that sets joining, subtracting, exclusive or and
//! intersecting apart. A new band that continues the one above it is merged with it.
use crate::number::{Number, max, min};
use crate::rect::Rect;
use std::ops::Range;

/// The region being made, and where its last band is.
pub(crate) struct Bands<'a, T> {
    rects: &'a mut Vec<Rect<T>>,
    last: Range<usize>,
}

/// How many rectangles at the start of `rects` make up its first band.
fn band<T: Number>(rects: &[Rect<T>]) -> usize {
    match rects.first() {
        Some(first) => rects.iter().take_while(|r| r.top == first.top).count(),
        None => 0,
    }
}

impl<'a, T: Number> Bands<'a, T> {
    pub fn new(rects: &'a mut Vec<Rect<T>>) -> Self {
        rects.clear();
        Bands { rects, last: 0..0 }
    }

    /// Ends the band that was just added. If it continues the band above, that one grows instead.
    fn finish(&mut self) {
        let new = self.last.end..self.rects.len();
        let (above, below) = (&self.rects[self.last.clone()], &self.rects[new.clone()]);
        let continues = !below.is_empty()
            && above.len() == below.len()
            && above[0].bottom == below[0].top
            && above.iter().zip(below).all(|(a, b)| a.left == b.left && a.right == b.right);
        if continues {
            let bottom = below[0].bottom;
            self.rects.truncate(new.start);
            self.rects[self.last.clone()].iter_mut().for_each(|r| r.bottom = bottom);
        } else {
            self.last = new;
        }
    }

    /// Adds the part from `left` to `right`, or makes the band's last rectangle longer if they touch or overlap.
    fn extend(&mut self, next: Rect<T>) {
        match self.rects[self.last.end..].last_mut() {
            Some(before) if next.left <= before.right => {
                if before.right < next.right {
                    before.right = next.right;
                }
            }
            _ => self.rects.push(next),
        }
    }

    /// A band of `rects` as they are.
    fn slice(&mut self, rects: &[Rect<T>], top: T, bottom: T) {
        self.rects.extend(rects.iter().map(|r| r.rows(top, bottom)));
        self.finish();
    }

    /// A band of rectangles that are sorted from left to right but may overlap.
    pub fn organize(&mut self, rects: &[Rect<T>], top: T, bottom: T) {
        rects.iter().for_each(|r| self.extend(r.rows(top, bottom)));
        self.finish();
    }

    fn unite(&mut self, mut left: &[Rect<T>], mut right: &[Rect<T>], top: T, bottom: T) {
        while let (Some(l), Some(r)) = (left.first(), right.first()) {
            if l.left < r.left {
                self.extend(l.rows(top, bottom));
                left = &left[1..];
            } else {
                self.extend(r.rows(top, bottom));
                right = &right[1..];
            }
        }
        left.iter().chain(right).for_each(|r| self.extend(r.rows(top, bottom)));
        self.finish();
    }

    fn intersect(&mut self, mut left: &[Rect<T>], mut right: &[Rect<T>], top: T, bottom: T) {
        while let (Some(l), Some(r)) = (left.first(), right.first()) {
            let (from, to) = (max(l.left, r.left), min(l.right, r.right));
            if from < to {
                self.rects.push(Rect::new(from, top, to, bottom));
            }
            let (l_ends, r_ends) = (l.right == to, r.right == to);
            left = &left[l_ends as usize..];
            right = &right[r_ends as usize..];
        }
        self.finish();
    }

    /// What is only in `left` and, for the exclusive or, what is only in `right`.
    /// This is the same sweep once more, now from left to right.
    fn differ(&mut self, mut left: &[Rect<T>], mut right: &[Rect<T>], top: T, bottom: T, keep_right: bool) {
        let mut line = min(left[0].left, right[0].left);
        while let (Some(l), Some(r)) = (left.first(), right.first()) {
            let (first, second, keep) = if l.left <= r.left { (l, r, true) } else { (r, l, keep_right) };
            let from = max(first.left, line);
            if from < second.left {
                line = min(first.right, second.left);
                let part = Rect::new(from, top, line, bottom);
                if keep_right {
                    self.extend(part);
                } else if keep {
                    self.rects.push(part);
                }
            } else {
                line = min(l.right, r.right);
            }
            let (l_ends, r_ends) = (l.right == line, r.right == line);
            left = &left[l_ends as usize..];
            right = &right[r_ends as usize..];
        }
        let rest = if !left.is_empty() { left } else if keep_right { right } else { &[] };
        if let Some((first, others)) = rest.split_first() {
            let part = Rect::new(max(first.left, line), top, first.right, bottom);
            if keep_right { self.extend(part) } else { self.rects.push(part) }
            self.rects.extend(others.iter().map(|r| r.rows(top, bottom)));
        }
        self.finish();
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Operation {
    Unite,
    Subtract,
    Xor,
    Intersect,
}

/// Neither region may be empty.
pub(crate) fn sweep<T: Number>(op: Operation, mut left: &[Rect<T>], mut right: &[Rect<T>], out: &mut Vec<Rect<T>>) {
    use Operation::*;
    let keep_left = op != Intersect;
    let keep_right = matches!(op, Unite | Xor);
    let mut out = Bands::new(out);
    out.rects.reserve(left.len() + right.len());

    let mut line = min(left[0].top, right[0].top);
    let (mut l_band, mut r_band) = (band(left), band(right));
    while let (Some(l), Some(r)) = (left.first(), right.first()) {
        let left_first = l.top <= r.top;
        let (first, second) = if left_first { (l, r) } else { (r, l) };
        let from = max(first.top, line);
        if from < second.top {
            line = min(first.bottom, second.top);
            if left_first && keep_left {
                out.slice(&left[..l_band], from, line);
            } else if !left_first && keep_right {
                out.slice(&right[..r_band], from, line);
            }
        } else {
            line = min(l.bottom, r.bottom);
            let (a, b) = (&left[..l_band], &right[..r_band]);
            match op {
                Unite => out.unite(a, b, from, line),
                Intersect => out.intersect(a, b, from, line),
                Subtract => out.differ(a, b, from, line, false),
                Xor => out.differ(a, b, from, line, true),
            }
        }
        let (l_ends, r_ends) = (l.bottom == line, r.bottom == line);
        if l_ends {
            left = &left[l_band..];
            l_band = band(left);
        }
        if r_ends {
            right = &right[r_band..];
            r_band = band(right);
        }
    }

    // Below the end of one region, the other one goes on alone.
    let (rest, first_band) = if !left.is_empty() && keep_left { (left, l_band) } else if keep_right { (right, r_band) } else { return };
    if let Some(first) = rest.first() {
        out.slice(&rest[..first_band], max(first.top, line), first.bottom);
        out.rects.extend_from_slice(&rest[first_band..]);
    }
}
