// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{BOTTOM, LEFT, RIGHT, Size, Span, TOP};
use facet_geometry::{Margins, Rect};

/// A panel, wallpaper or notification, which holds on to edges of the screen.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Panel {
    /// Zero: from one edge to the other.
    pub size: Size,
    pub margins: Margins<f64>,
    pub anchor: u32,
    /// How much space it takes from the windows, and on which side. Negative: it ignores what others take.
    pub zone: f64,
    pub edge: u32,
    /// The on-screen keyboard over it, or empty.
    pub keyboard: Rect<f64>,
}

fn align(bounds: Span, length: f64, (start, end): (bool, bool), before: f64, after: f64) -> Span {
    let mut span = Span::new(0.0, length);
    if (start || end) && length == 0.0 {
        span = bounds;
    } else if start {
        span.move_start(bounds.start);
    } else if end {
        span.move_end(bounds.end);
    } else {
        span.move_center(bounds.center());
    }
    match (start, end) {
        (true, true) => Span { start: span.start + before, end: span.end - after },
        (true, false) => Span { start: span.start + before, end: span.end + before },
        (false, true) => Span { start: span.start - after, end: span.end - after },
        (false, false) => span,
    }
}

impl Panel {
    /// Takes its space from the work area. If there is no room for it, the result is empty and the work area stays.
    pub fn place(&self, output: Rect<i32>, work: &mut Rect<i32>) -> Rect<f64> {
        let bounds = Rect::from(if self.zone < 0.0 { output } else { *work });
        let at = |edge| self.anchor & edge != 0;
        let x = align(Span::x(bounds), self.size.width, (at(LEFT), at(RIGHT)), self.margins.left, self.margins.right);
        let y = align(Span::y(bounds), self.size.height, (at(TOP), at(BOTTOM)), self.margins.top, self.margins.bottom);
        let mut rect = x.rect(y);
        if self.zone >= 0.0 && !self.keyboard.is_empty() && rect.bottom > self.keyboard.top {
            rect.bottom = self.keyboard.top;
        }
        if !rect.is_empty() && self.zone > 0.0 {
            // Whole pixels, cut off before they are added.
            let Margins { left, top, right, bottom } = self.margins;
            match self.edge {
                LEFT => work.left = work.left.wrapping_add((left + self.zone) as i32),
                RIGHT => work.right = work.right.wrapping_add((-right - self.zone) as i32),
                TOP => work.top = work.top.wrapping_add((top + self.zone) as i32),
                BOTTOM => work.bottom = work.bottom.wrapping_add((-bottom - self.zone) as i32),
                _ => {}
            }
        }
        rect
    }
}
