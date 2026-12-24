// SPDX-FileCopyrightText: 2021, 2022 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Window visibility, buffer coordinates and the rate at which surfaces change.
use crate::{Size, corners, sized};
use facet_geometry::quads::{Quad, Vertex};
use facet_geometry::{Point, Rect, Transform};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Surface {
    pub source: Rect<f64>,
    pub buffer: Size,
    pub destination: Size,
    pub turn: Transform,
}

impl Surface {
    fn unturn(&self, r: Rect<f64>) -> Rect<f64> { self.turn.inverted().rect(&r, (self.buffer.width, self.buffer.height)) }

    fn scale(&self) -> (f64, f64) {
        let b = self.unturn(self.source);
        ((b.right - b.left) / self.destination.width, (b.bottom - b.top) / self.destination.height)
    }

    pub fn damage(&self, r: Rect<i32>) -> Rect<i32> {
        let b = self.unturn(self.source);
        let x = self.destination.width / (b.right - b.left);
        let y = self.destination.height / (b.bottom - b.top);
        let p = self.unturn(r.into()).translated(-b.left, -b.top);
        sized(p.left * x, p.top * y, (p.right - p.left) * x, (p.bottom - p.top) * y).rounded_out()
    }

    /// A change may reach a neighbouring sample when the scales disagree.
    pub fn padding(&self, scale: f64) -> [i32; 2] {
        let (x, y) = self.scale();
        if (x, y) == (scale, scale) { [0; 2] } else { [x, y].map(|s| if s == 0. { 0 } else { (0.5 / s).ceil() as i32 }) }
    }

    pub fn quad(&self, rect: Rect<f64>) -> Quad {
        let (sx, sy) = self.scale();
        let b = self.unturn(self.source);
        Quad(corners(rect).map(|(x, y)| {
            let (u, v) = self.turn.point((x * sx, y * sy), (b.right - b.left, b.bottom - b.top));
            Vertex { x, y, u: (self.source.left + u).round(), v: (self.source.top + v).round() }
        }))
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Window {
    pub ready: bool,
    pub locked: bool,
    pub lock_screen: bool,
    pub input_method: bool,
    pub lock_overlay: bool,
    pub interactive: bool,
    pub hidden: bool,
    pub desktop: bool,
    pub minimized: bool,
    pub activity: bool,
    pub forced: [i32; 4],
}

impl Window {
    pub fn visible(self) -> bool {
        if !self.ready {
            return false;
        }
        if self.locked {
            return self.lock_screen || self.input_method || self.lock_overlay;
        }
        self.interactive || [self.hidden, !self.desktop, self.minimized, !self.activity].into_iter().zip(self.forced).all(|(off, n)| !off || n != 0)
    }
}

pub fn suspend(visible: bool, asleep: bool, offscreen: bool) -> bool { (!visible || asleep) && !offscreen }

pub fn force(counts: &mut [i32; 4], reasons: i32, change: i32) {
    for (i, n) in counts.iter_mut().enumerate() {
        if reasons & (1 << i) != 0 {
            *n = n.saturating_add(change).max(0);
        }
    }
}

pub fn cursor(size: Size, ratio: f64) -> Size {
    Size { width: (size.width / ratio).round(), height: (size.height / ratio).round() }
}

pub fn position(buffer: Point, frame: Point) -> Point { buffer - frame }

/// Keep the last hundred intervals. The samples themselves remain in the surface's queue.
pub fn sample(total: i64, elapsed: i64, oldest: i64, count: usize) -> (i64, bool) {
    let full = count >= 100;
    (total.saturating_add(elapsed).saturating_sub(if full { oldest } else { 0 }), full)
}

pub fn estimate(total: i64, count: usize, idle: i64) -> Option<i64> {
    if idle > 100_000_000 { None } else { total.checked_div(count as i64) }
}
