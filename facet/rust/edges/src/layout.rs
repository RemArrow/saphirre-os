// SPDX-FileCopyrightText: 2011 Arthur Arlt <a.arlt@stud.uni-heidelberg.de>
// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{BOTTOM, BOTTOM_LEFT, BOTTOM_RIGHT, Border, LEFT, RIGHT, TOP, TOP_LEFT, TOP_RIGHT};
use facet_geometry::{Point, Rect};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Part {
    pub border: i32,
    pub geometry: Rect<i32>,
}

/// One side with up to two corners.
#[repr(C)]
#[derive(Default)]
pub struct Parts {
    pub parts: [Part; 3],
    pub len: usize,
}

impl Parts {
    fn add(&mut self, border: Border, geometry: Rect<i32>) {
        if let Some(part) = self.parts.get_mut(self.len) {
            *part = Part { border: border.0, geometry };
            self.len += 1;
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Screen {
    pub area: Rect<i32>,
    pub full: Rect<i32>,
    pub offset: i32,
    pub target: i32,
    pub all_corners: bool,
}

impl Screen {
    // Even a partial neighbour hides a whole side. Touching at just one point does not.
    fn exposed(&self, border: Border, outputs: &[Rect<i32>]) -> bool {
        let r = self.area;
        let outside = match border {
            LEFT => r.left == self.full.left,
            RIGHT => r.right == self.full.right,
            TOP => r.top == self.full.top,
            BOTTOM => r.bottom == self.full.bottom,
            _ => return false,
        };
        outside || outputs.len() == 1 || !outputs.iter().any(|o| {
            *o != r && match border {
                LEFT => r.left == o.right && r.top < o.bottom && r.bottom > o.top,
                RIGHT => r.right == o.left && r.top < o.bottom && r.bottom > o.top,
                TOP => r.top == o.bottom && r.left < o.right && r.right > o.left,
                BOTTOM => r.bottom == o.top && r.left < o.right && r.right > o.left,
                _ => false,
            }
        })
    }

    /// The part of this output not already covered by earlier outputs is processed one rectangle at a time.
    pub fn side(&self, border: Border, outputs: &[Rect<i32>]) -> Parts {
        let mut parts = Parts::default();
        if !self.exposed(border, outputs) {
            return parts;
        }
        let vertical = matches!(border, LEFT | RIGHT);
        let (start, end) = if vertical { (TOP, BOTTOM) } else { (LEFT, RIGHT) };
        let trim_start = self.all_corners || self.exposed(start, outputs);
        let trim_end = self.all_corners || self.exposed(end, outputs);
        if vertical && !self.all_corners {
            let (first, last) = if border == LEFT { (TOP_LEFT, BOTTOM_LEFT) } else { (TOP_RIGHT, BOTTOM_RIGHT) };
            if trim_start {
                parts.add(first, first.approach(self.area, self.target));
            }
            if trim_end {
                parts.add(last, last.approach(self.area, self.target));
            }
        }
        let mut strip = border.approach(self.area, self.target);
        let (lo, hi) = if vertical { (&mut strip.top, &mut strip.bottom) } else { (&mut strip.left, &mut strip.right) };
        let length = hi.wrapping_sub(*lo);
        if trim_start {
            *lo = lo.wrapping_add(self.offset);
        }
        if trim_end {
            *hi = hi.wrapping_sub(self.offset);
        }
        // With per-output corners KWin tests the length before trimming, even on very small outputs.
        let tested = if self.all_corners { length } else { hi.wrapping_sub(*lo) };
        if tested > self.offset {
            parts.add(border, strip);
        }
        parts
    }
}

impl Border {
    pub fn approach(self, mut r: Rect<i32>, distance: i32) -> Rect<i32> {
        if self.left() {
            r.right = r.left.wrapping_add(distance);
        } else if self.right() {
            r.left = r.right.wrapping_sub(distance);
        }
        if self.top() {
            r.bottom = r.top.wrapping_add(distance);
        } else if self.bottom() {
            r.top = r.bottom.wrapping_sub(distance);
        }
        r
    }

    /// A hidden panel uses its own span, even if part of it extends past the screen.
    pub fn panel(self, screen: Rect<i32>, frame: Rect<f64>) -> Option<Rect<i32>> {
        let mut r = frame.rounded();
        match self {
            TOP => r.top = screen.top,
            RIGHT => r.right = screen.right,
            BOTTOM => r.bottom = screen.bottom,
            LEFT => r.left = screen.left,
            _ => return None,
        }
        Some(self.approach(r, 1))
    }

    /// How close the pointer is, from 0 to 256. None: it is not even near.
    pub fn progress(self, area: Rect<i32>, point: Point, offset: i32) -> Option<i32> {
        let area = Rect::<f64>::from(area);
        if !area.contains_point(point.x, point.y) {
            return None;
        }
        let dx = if self.left() { point.x - area.left } else if self.right() { area.right - point.x } else { 0.0 };
        let dy = if self.top() { point.y - area.top } else if self.bottom() { area.bottom - point.y } else { 0.0 };
        Some(256_i32.wrapping_sub((dx.max(dy) * 256.0 / f64::from(offset)) as i32))
    }
}
