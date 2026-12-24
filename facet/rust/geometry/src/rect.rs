// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::number::{Number, max, min};

/// A rectangle by its edges. Right and bottom are the first coordinates that are no longer inside.
/// The memory layout is that of `KWin::Rect` and `KWin::RectF`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect<T> {
    pub left: T,
    pub top: T,
    pub right: T,
    pub bottom: T,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Margins<T> {
    pub left: T,
    pub top: T,
    pub right: T,
    pub bottom: T,
}

impl<T: Number> Rect<T> {
    pub fn new(left: T, top: T, right: T, bottom: T) -> Self { Rect { left, top, right, bottom } }

    /// What `Region::infinite()` is made of: moving or scaling it has no effect.
    pub fn infinite() -> Self {
        let (edge, size) = T::INFINITE;
        Rect::new(edge, edge, edge.plus(size), edge.plus(size))
    }

    pub fn is_empty(&self) -> bool { self.left >= self.right || self.top >= self.bottom }

    pub fn contains(&self, other: &Self) -> bool {
        !self.is_empty() && self.left <= other.left && other.right <= self.right && self.top <= other.top && other.bottom <= self.bottom
    }

    pub fn contains_point(&self, x: T, y: T) -> bool { self.left <= x && x < self.right && self.top <= y && y < self.bottom }

    pub fn intersects(&self, other: &Self) -> bool {
        !self.is_empty() && !other.is_empty() && self.left < other.right && other.left < self.right && self.top < other.bottom && other.top < self.bottom
    }

    pub fn intersected(&self, other: &Self) -> Self {
        if self.is_empty() || other.is_empty() {
            return Self::default();
        }
        let both = Rect::new(max(self.left, other.left), max(self.top, other.top), min(self.right, other.right), min(self.bottom, other.bottom));
        if both.is_empty() { Self::default() } else { both }
    }

    /// The smallest rectangle around both.
    pub fn united(&self, other: &Self) -> Self {
        if self.is_empty() {
            *other
        } else if other.is_empty() {
            *self
        } else {
            Rect::new(min(self.left, other.left), min(self.top, other.top), max(self.right, other.right), max(self.bottom, other.bottom))
        }
    }

    pub fn translated(&self, x: T, y: T) -> Self { Rect::new(self.left.plus(x), self.top.plus(y), self.right.plus(x), self.bottom.plus(y)) }

    pub fn grown(&self, by: &Margins<T>) -> Self {
        Rect::new(self.left.minus(by.left), self.top.minus(by.top), self.right.plus(by.right), self.bottom.plus(by.bottom))
    }

    /// This rectangle's columns in the rows from `top` to `bottom`.
    pub(crate) fn rows(&self, top: T, bottom: T) -> Self { Rect::new(self.left, top, self.right, bottom) }
}

impl From<Rect<i32>> for Rect<f64> {
    fn from(r: Rect<i32>) -> Self { Rect { left: r.left.into(), top: r.top.into(), right: r.right.into(), bottom: r.bottom.into() } }
}

impl Rect<f64> {
    pub fn scaled(&self, x: f64, y: f64) -> Self { Rect { left: self.left * x, top: self.top * y, right: self.right * x, bottom: self.bottom * y } }

    // `as` stops at the largest and smallest i32, where C++ leaves the result open.
    pub fn rounded(&self) -> Rect<i32> {
        Rect { left: self.left.round() as i32, top: self.top.round() as i32, right: self.right.round() as i32, bottom: self.bottom.round() as i32 }
    }
    pub fn rounded_in(&self) -> Rect<i32> {
        Rect { left: self.left.ceil() as i32, top: self.top.ceil() as i32, right: self.right.floor() as i32, bottom: self.bottom.floor() as i32 }
    }
    pub fn rounded_out(&self) -> Rect<i32> {
        Rect { left: self.left.floor() as i32, top: self.top.floor() as i32, right: self.right.ceil() as i32, bottom: self.bottom.ceil() as i32 }
    }
}
