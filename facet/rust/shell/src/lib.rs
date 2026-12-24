// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where popups, panels and the on-screen keyboard go.
#![forbid(unsafe_code)]
pub mod keyboard;
pub mod panel;
pub mod popup;
#[cfg(test)]
mod tests;

use facet_geometry::Rect;

// Qt::Edge
pub const TOP: u32 = 1;
pub const LEFT: u32 = 2;
pub const RIGHT: u32 = 4;
pub const BOTTOM: u32 = 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// One dimension of a rectangle. It moves by adding the way to both ends, as RectF does: calculating the other end from
/// the length again would round differently.
#[derive(Clone, Copy)]
struct Span {
    start: f64,
    end: f64,
}

impl Span {
    fn new(start: f64, length: f64) -> Self { Self { start, end: start + length } }
    fn x(r: Rect<f64>) -> Self { Self { start: r.left, end: r.right } }
    fn y(r: Rect<f64>) -> Self { Self { start: r.top, end: r.bottom } }
    fn rect(self, y: Self) -> Rect<f64> { Rect { left: self.start, top: y.start, right: self.end, bottom: y.end } }
    fn length(self) -> f64 { self.end - self.start }
    fn center(self) -> f64 { self.start + self.length() / 2.0 }
    fn within(self, bounds: Self) -> bool { self.start >= bounds.start && self.end <= bounds.end }

    fn move_start(&mut self, to: f64) {
        self.end += to - self.start;
        self.start = to;
    }
    fn move_end(&mut self, to: f64) {
        self.start += to - self.end;
        self.end = to;
    }
    fn move_center(&mut self, to: f64) { self.move_start(to - self.length() / 2.0); }
    /// Into the bounds. The end wins if it is too long.
    fn slide(&mut self, bounds: Self) {
        if self.start < bounds.start {
            self.move_start(bounds.start);
        }
        if self.end > bounds.end {
            self.move_end(bounds.end);
        }
    }
}
