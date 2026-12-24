// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{BOTTOM, LEFT, RIGHT, Size, Span, TOP};
use facet_geometry::{Point, Rect};

const HORIZONTAL: u32 = 1; // Qt::Orientation
const VERTICAL: u32 = 2;

/// What a program wants for its popup. The rectangle and the offset are in the parent's scale, the size is in its own.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Positioner {
    pub rect: Rect<i32>,
    pub offset: Point,
    pub size: Size,
    pub parent_scale: f64,
    pub popup_scale: f64,
    /// The edges of the rectangle it starts from, and the direction it opens to.
    pub anchor: u32,
    pub gravity: u32,
    /// What may be done if there is no room, and in which direction.
    pub flip: u32,
    pub slide: u32,
    pub resize: u32,
}

#[derive(Clone, Copy)]
enum Side {
    Start,
    Middle,
    End,
}

impl Side {
    fn new(edges: u32, start: u32, end: u32) -> Self {
        match (edges & start != 0, edges & end != 0) {
            (true, false) => Self::Start,
            (false, true) => Self::End,
            _ => Self::Middle,
        }
    }
    fn flipped(self) -> Self {
        match self {
            Self::Start => Self::End,
            Self::End => Self::Start,
            Self::Middle => Self::Middle,
        }
    }
}

/// qRound
fn round(value: f64) -> f64 { f64::from((value + 0.5_f64.copysign(value)) as i32) }

struct Axis {
    rect: Span,
    offset: f64,
    size: f64,
    anchor: Side,
    gravity: Side,
    flip: bool,
    slide: bool,
    resize: bool,
}

impl Axis {
    fn position(&self, anchor: Side, gravity: Side) -> Span {
        let point = match anchor {
            Side::Start => self.rect.start,
            Side::Middle => round(self.rect.center()),
            Side::End => self.rect.start + self.rect.length(),
        };
        let shift = match gravity {
            Side::Start => -self.size,
            Side::Middle => round(-self.size / 2.0),
            Side::End => 0.0,
        };
        Span::new(point + shift + self.offset, self.size)
    }

    /// `other`: the other dimension. If it has no length, there is nothing left to resize.
    fn constrain(&self, mut span: Span, bounds: Span, other: Span) -> Span {
        if self.flip && !span.within(bounds) {
            let flipped = self.position(self.anchor.flipped(), self.gravity.flipped());
            if flipped.within(bounds) {
                span.move_start(flipped.start);
            }
        }
        if self.slide {
            span.slide(bounds);
        }
        if self.resize {
            let start = if span.start < bounds.start { bounds.start } else { span.start };
            let end = if span.end > bounds.end { bounds.end } else { span.end };
            let resized = Span { start, end };
            if !resized.rect(other).is_empty() {
                return resized;
            }
        }
        span
    }
}

impl Positioner {
    pub fn place(&self, bounds: Rect<f64>) -> Rect<f64> {
        let scale = 1.0 / self.parent_scale;
        let rect = Rect::<f64>::from(self.rect).scaled(scale, scale);
        let axis = |rect, offset: f64, size: f64, (start, end), direction| Axis {
            rect,
            offset: offset / self.parent_scale,
            size: size / self.popup_scale,
            anchor: Side::new(self.anchor, start, end),
            gravity: Side::new(self.gravity, start, end),
            flip: self.flip & direction != 0,
            slide: self.slide & direction != 0,
            resize: self.resize & direction != 0,
        };
        let x = axis(Span::x(rect), self.offset.x, self.size.width, (LEFT, RIGHT), HORIZONTAL);
        let y = axis(Span::y(rect), self.offset.y, self.size.height, (TOP, BOTTOM), VERTICAL);
        let top = y.position(y.anchor, y.gravity);
        let left = x.constrain(x.position(x.anchor, x.gravity), Span::x(bounds), top);
        left.rect(y.constrain(top, Span::y(bounds), left))
    }
}
