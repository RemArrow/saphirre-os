// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::bands::{Bands, Operation, sweep};
use crate::number::{Number, min};
use crate::rect::{Margins, Rect};
use std::slice;

/// A region that belongs to someone else.
#[derive(Clone, Copy, Debug)]
pub struct View<'a, T> {
    pub bounds: Rect<T>,
    /// Empty if the region is just the rectangle `bounds`.
    pub rects: &'a [Rect<T>],
}

/// What an operation came to. Regions are shared in memory, so handing back one of the inputs costs nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer<T> {
    Empty,
    Left,
    Right,
    /// Just this rectangle.
    One(Rect<T>),
    /// The rectangles are in the buffer that was passed in; these are the bounds.
    Many(Rect<T>),
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rounding {
    Nearest,
    In,
    Out,
}

impl<T: Number> PartialEq for View<'_, T> {
    fn eq(&self, other: &Self) -> bool {
        // Two copies of one region share their rectangles, which is quick to see.
        self.bounds == other.bounds && self.rects.len() == other.rects.len() && (self.rects.as_ptr() == other.rects.as_ptr() || self.rects == other.rects)
    }
}

impl<'a, T: Number> View<'a, T> {
    pub fn is_empty(&self) -> bool { self.bounds.is_empty() }

    pub fn is_infinite(&self) -> bool { self.rects.is_empty() && self.bounds == Rect::infinite() }

    pub fn rects(&'a self) -> &'a [Rect<T>] {
        if self.is_empty() {
            &[]
        } else if self.rects.is_empty() {
            slice::from_ref(&self.bounds)
        } else {
            self.rects
        }
    }

    /// The rectangles from the first band on that ends below `y`.
    fn rows_below(&self, y: T) -> &'a [Rect<T>] {
        let start = self.rects.iter().position(|r| y < r.bottom).unwrap_or(self.rects.len());
        &self.rects[start..]
    }

    pub fn contains(&self, rect: &Rect<T>) -> bool {
        if self.is_empty() || rect.is_empty() {
            return false;
        } else if self.rects.is_empty() {
            return self.bounds.contains(rect);
        } else if !self.bounds.intersects(rect) {
            return false;
        }
        let mut line = rect.top;
        for r in self.rows_below(line) {
            if r.bottom <= line {
                continue;
            }
            // Either `rect` starts above the region or there is a gap between two bands.
            if line < r.top {
                return false;
            }
            if r.right <= rect.left {
                continue;
            }
            if rect.left < r.left || r.right < rect.right {
                return false;
            }
            line = r.bottom;
            if rect.bottom <= line {
                return true;
            }
        }
        false
    }

    pub fn contains_point(&self, x: T, y: T) -> bool {
        if self.is_empty() {
            return false;
        } else if self.rects.is_empty() {
            return self.bounds.contains_point(x, y);
        }
        // The first rectangle that is neither above nor to the left of the point decides.
        self.rows_below(y).iter().find(|r| y < r.top || x < r.right).is_some_and(|r| r.contains_point(x, y))
    }

    pub fn intersects_rect(&self, rect: &Rect<T>) -> bool {
        if self.is_empty() || !self.bounds.intersects(rect) {
            return false;
        }
        self.rects.is_empty() || self.rows_below(rect.top).iter().take_while(|r| r.top < rect.bottom).any(|r| r.left < rect.right && rect.left < r.right)
    }

    pub fn intersects(&self, other: &View<T>) -> bool {
        if !self.bounds.intersects(&other.bounds) {
            return false;
        }
        (self.rects.is_empty() && other.rects.is_empty()) || other.rects().iter().any(|r| self.intersects_rect(r))
    }
}

pub fn bounds_of<T: Number>(rects: &[Rect<T>]) -> Rect<T> { rects.iter().fold(Rect::default(), |all, r| all.united(r)) }

/// A single rectangle needs no list.
fn finish<T: Number>(rects: &[Rect<T>], bounds: Rect<T>) -> Answer<T> {
    match rects {
        [] => Answer::Empty,
        [one] if *one == bounds => Answer::One(bounds),
        _ => Answer::Many(bounds),
    }
}

pub fn united<T: Number>(left: &View<T>, right: &View<T>, out: &mut Vec<Rect<T>>) -> Answer<T> {
    if left.is_empty() || (left.rects.is_empty() && right.contains(&left.bounds)) {
        return Answer::Right;
    } else if right.is_empty() || (right.rects.is_empty() && left.contains(&right.bounds)) || left == right {
        return Answer::Left;
    }
    sweep(Operation::Unite, left.rects(), right.rects(), out);
    finish(out, left.bounds.united(&right.bounds))
}

pub fn subtracted<T: Number>(left: &View<T>, right: &View<T>, out: &mut Vec<Rect<T>>) -> Answer<T> {
    if left.is_empty() {
        return Answer::Empty;
    } else if !left.bounds.intersects(&right.bounds) {
        return Answer::Left;
    } else if left == right {
        return Answer::Empty;
    }
    sweep(Operation::Subtract, left.rects(), right.rects(), out);
    finish(out, bounds_of(out))
}

pub fn xored<T: Number>(left: &View<T>, right: &View<T>, out: &mut Vec<Rect<T>>) -> Answer<T> {
    if left.is_empty() {
        return Answer::Right;
    } else if right.is_empty() {
        return Answer::Left;
    } else if left == right {
        return Answer::Empty;
    }
    sweep(Operation::Xor, left.rects(), right.rects(), out);
    finish(out, bounds_of(out))
}

pub fn intersected<T: Number>(left: &View<T>, right: &View<T>, out: &mut Vec<Rect<T>>) -> Answer<T> {
    let both = left.bounds.intersected(&right.bounds);
    if both.is_empty() {
        return Answer::Empty;
    } else if left.rects.is_empty() && right.rects.is_empty() {
        return Answer::One(both);
    } else if left.rects.is_empty() && left.bounds.contains(&right.bounds) {
        return Answer::Right;
    } else if right.rects.is_empty() && right.bounds.contains(&left.bounds) {
        return Answer::Left;
    }
    sweep(Operation::Intersect, left.rects(), right.rects(), out);
    finish(out, bounds_of(out))
}

/// Makes a region out of rectangles that may overlap, as long as they are sorted by their top edge.
///
/// A line sweeps from top to bottom and stops at every top and bottom edge. `open` holds the rectangles it is
/// currently crossing, from left to right. What is open between two stops becomes a band.
fn sort_out<T: Number>(rects: &[Rect<T>], out: &mut Vec<Rect<T>>) {
    let mut out = Bands::new(out);
    let mut open: Vec<Rect<T>> = Vec::with_capacity(rects.len());
    let mut waiting = rects.iter().peekable();
    let Some(mut line) = waiting.peek().map(|r| r.top) else { return };
    loop {
        while let Some(r) = waiting.next_if(|r| r.top == line) {
            let place = open.partition_point(|o| o.left < r.left);
            open.insert(place, *r);
        }
        let next = waiting.peek().map(|r| r.top);
        let Some(end) = open.iter().map(|r| r.bottom).reduce(min) else {
            // Nothing is open: go on at the next rectangle, if there is one.
            match next {
                Some(top) => line = top,
                None => return,
            }
            continue;
        };
        let stop = next.map_or(end, |top| min(top, end));
        out.organize(&open, line, stop);
        line = stop;
        if stop == end {
            open.retain(|r| r.bottom != end);
        }
    }
}

pub fn from_rects_sorted_by_y<T: Number>(rects: &[Rect<T>], out: &mut Vec<Rect<T>>) -> Answer<T> {
    match rects {
        [] => Answer::Empty,
        [one] => Answer::One(*one),
        _ => {
            sort_out(rects, out);
            finish(out, bounds_of(out))
        }
    }
}

pub fn from_unsorted_rects<T: Number>(rects: &[Rect<T>], out: &mut Vec<Rect<T>>) -> Answer<T> {
    let mut sorted = rects.to_vec();
    sorted.sort_by(|a, b| a.top.partial_cmp(&b.top).unwrap_or(std::cmp::Ordering::Equal));
    from_rects_sorted_by_y(&sorted, out)
}

pub fn grown<T: Number>(region: &View<T>, by: &Margins<T>, out: &mut Vec<Rect<T>>) -> Answer<T> {
    let bounds = region.bounds.grown(by);
    if region.rects.is_empty() {
        return Answer::One(bounds);
    }
    let rects: Vec<_> = region.rects.iter().map(|r| r.grown(by)).collect();
    sort_out(&rects, out);
    finish(out, bounds)
}

/// Moves a region in place.
pub fn translate<T: Number>(bounds: &mut Rect<T>, rects: &mut [Rect<T>], x: T, y: T) {
    let region = View { bounds: *bounds, rects };
    if !region.is_infinite() && !region.is_empty() {
        *bounds = bounds.translated(x, y);
        rects.iter_mut().for_each(|r| *r = r.translated(x, y));
    }
}

/// Scales a region in place.
pub fn scale(bounds: &mut Rect<f64>, rects: &mut [Rect<f64>], x: f64, y: f64) {
    let region = View { bounds: *bounds, rects };
    if !region.is_infinite() && !region.is_empty() && (x, y) != (1.0, 1.0) {
        *bounds = bounds.scaled(x, y);
        rects.iter_mut().for_each(|r| *r = r.scaled(x, y));
    }
}

pub fn scaled(region: &View<i32>, x: f64, y: f64, out: &mut Vec<Rect<f64>>) -> Answer<f64> {
    if region.is_infinite() {
        return Answer::One(Rect::infinite());
    } else if region.is_empty() {
        return Answer::Empty;
    }
    let scaled = |r: &Rect<i32>| Rect::<f64>::from(*r).scaled(x, y);
    out.clear();
    out.extend(region.rects().iter().map(scaled));
    finish(out, scaled(&region.bounds))
}

pub fn scaled_and_rounded_out(region: &View<i32>, x: f64, y: f64, out: &mut Vec<Rect<i32>>) -> Answer<i32> {
    if region.is_empty() {
        return Answer::Empty;
    } else if region.is_infinite() || (x, y) == (1.0, 1.0) {
        return Answer::Left;
    }
    let scaled = |r: &Rect<i32>| Rect::<f64>::from(*r).scaled(x, y).rounded_out();
    if region.rects.is_empty() {
        return Answer::One(scaled(&region.bounds));
    }
    let rects: Vec<_> = region.rects.iter().map(scaled).collect();
    sort_out(&rects, out);
    finish(out, scaled(&region.bounds))
}

pub fn rounded(region: &View<f64>, rounding: Rounding, out: &mut Vec<Rect<i32>>) -> Answer<i32> {
    if region.is_empty() {
        return Answer::Empty;
    } else if region.is_infinite() {
        // The numbers don't fit into an i32, but everything is still everything.
        return Answer::One(Rect::infinite());
    }
    let round = match rounding {
        Rounding::Nearest => Rect::rounded,
        Rounding::In => Rect::rounded_in,
        Rounding::Out => Rect::rounded_out,
    };
    if region.rects.is_empty() {
        return Answer::One(round(&region.bounds));
    }
    if rounding == Rounding::Out {
        // Neighbours may overlap now.
        let rects: Vec<_> = region.rects.iter().map(round).collect();
        return from_rects_sorted_by_y(&rects, out);
    }
    out.clear();
    out.extend(region.rects.iter().map(round).filter(|r| !r.is_empty()));
    finish(out, bounds_of(out))
}
