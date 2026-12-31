// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
// SPDX-FileCopyrightText: 2010, 2011 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2009 Michael Zanetti <michael_zanetti@gmx.net>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Windows that move aside when another one comes to the front.
use facet_geometry::{Point, Rect};

/// Same fields as Motion<double> or Motion<QPointF>.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Motion<T> {
    pub value: T,
    pub start: T,
    pub target: T,
    pub velocity: T,
    pub strength: f64,
    pub smoothness: f64,
}

fn near(a: f64, b: f64) -> bool {
    if a == 0.0 || b == 0.0 { (a-b).abs() <= 1e-12 } else { (a-b).abs() * 1e12 <= a.abs().min(b.abs()) }
}

pub(crate) fn same(a: Point, b: Point) -> bool { near(a.x, b.x) && near(a.y, b.y) }

impl Motion<f64> {
    pub fn advance(&mut self, time: i32) {
        if self.value == self.target && self.velocity == 0.0 { return; }
        for _ in 0..(time / 5).max(1) {
            self.velocity = (self.smoothness * self.velocity + (self.target - self.value) * self.strength) / (self.smoothness + 1.0);
            self.value += self.velocity;
        }
    }
}

impl Motion<Point> {
    pub fn new(pos: Point, factor: f64, scale: bool) -> Self {
        let factor = if factor == 0.0 { 1.0 } else { factor };
        let strength = 0.12 / factor;
        let smoothness = factor * 2.5;
        if scale {
            Self { value: Point { x: 1.0, y: 1.0 }, strength: strength * 1.33, smoothness: smoothness / 2.0, ..Self::default() }
        } else {
            Self { value: pos, strength, smoothness, ..Self::default() }
        }
    }

    pub fn advance(&mut self, time: i32) {
        if same(self.value, self.target) && same(self.velocity, Point::default()) { return; }
        for _ in 0..(time / 5).max(1) {
            let delta = self.velocity * self.smoothness + (self.target - self.value) * self.strength;
            let divisor = self.smoothness + 1.0;
            self.velocity = Point { x: delta.x / divisor, y: delta.y / divisor };
            self.value = self.value + self.velocity;
        }
    }

    pub fn step(&mut self, time: i32, scale: bool, animate: bool) -> bool {
        if animate {
            if same(self.target - self.value, Point::default()) { return true; }
            self.advance(time);
            // Test in the direction of travel, including when the window overshoots.
            let (distance, speed) = if scale { (0.001, 0.05) } else { (0.5, 0.2) };
            let stopped = |target: f64, start: f64, at: f64, velocity: f64| {
                let back = if scale { target < 1.0 } else { target <= start };
                let sign = if back { -1.0 } else { 1.0 };
                (target - at) * sign / distance < 1.0 && velocity * sign / speed < 1.0
            };
            if !stopped(self.target.x, self.start.x, self.value.x, self.velocity.x)
                || !stopped(self.target.y, self.start.y, self.value.y, self.velocity.y) { return false; }
        }
        self.value = self.target;
        self.velocity = Point::default();
        true
    }

    fn aim(&mut self, target: Point) {
        self.start = self.value;
        self.target = target;
    }
}

pub fn move_to(position: &mut Motion<Point>, scale: &mut Motion<Point>, target: Point, mut size: Point) -> bool {
    if size.y == 0.0 { size.y = size.x; }
    if same(position.value, target) && same(scale.value, size) { return false; }
    position.aim(target);
    scale.aim(size);
    true
}

/// QRectF stores a size instead of the two far edges.
#[repr(C)]
pub struct Geometry { pub pos: Point, pub size: Point }

pub fn geometry(frame: &Rect<f64>, pos: Point, scale: Point) -> Geometry {
    Geometry { pos, size: Point { x: (frame.right - frame.left) * scale.x, y: (frame.bottom - frame.top) * scale.y } }
}

pub fn scale(frame: &Rect<f64>, size: Point) -> Point {
    Point { x: size.x / (frame.right - frame.left), y: size.y / (frame.bottom - frame.top) }
}

/// QRect counts the last pixel on both sides, so a slide by 20 leaves 19 clear pixels.
/// Ties go up before left, and to the first edge on each axis.
pub fn destination(under: &Rect<i32>, over: &Rect<i32>) -> Rect<i32> {
    let way = |start: i32, end: i32, first: i32, last: i32| {
        let (back, forward) = (start - last - 19, end - first + 19);
        if back.unsigned_abs() > forward.unsigned_abs() { forward } else { back }
    };
    let x = way(under.left, under.right, over.left, over.right);
    let y = way(under.top, under.bottom, over.top, over.bottom);
    if x.unsigned_abs() < y.unsigned_abs() { over.translated(x, 0) } else { over.translated(0, y) }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action { Leave, Raise, Slide, Lower }

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Window {
    pub frame: Rect<f64>,
    pub at: Rect<i32>,
    pub eligible: bool,
    pub dock: bool,
    pub above: bool,
    pub action: Action,
    pub extra: bool,
}

pub fn usable(normal: bool, dialog: bool, above: bool, deleted: bool, minimized: bool) -> bool {
    (normal || dialog) && !above && !deleted && !minimized
}

/// In stacking order. On the first pass, raise anything overlapping an elevated
/// window. On the return trip compare with every earlier member of the old list.
pub fn cover(group: &Rect<i32>, active: &Rect<f64>, windows: &mut [Window], first: usize, returning: bool) {
    use Action::*;
    for i in first..windows.len() {
        let (before, rest) = windows.split_at_mut(i);
        let w = &mut rest[0];
        let overlaps = || before.iter().any(|other| (returning || other.action != Leave || other.extra) && w.frame.intersects(&other.frame));
        w.extra = !returning && (w.dock || w.above);
        w.action = if returning {
            if !w.dock && !w.above && active.intersects(&w.at.into()) { Slide }
            else if !w.dock && !overlaps() { Lower } else { Leave }
        } else if w.eligible && group.intersects(&w.at) {
            Slide
        } else if w.eligible && overlaps() {
            Raise
        } else {
            Leave
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_and_ties() {
        let r = Rect::new(0, 0, 100, 100);
        assert_eq!(destination(&r, &r), r.translated(0, -119));
        assert_eq!(destination(&r, &r.translated(88, 0)), r.translated(119, 0));
        let window = |x| Window { frame: r.translated(x, 0).into(), at: r.translated(x, 0), eligible: true, dock: false, above: false, action: Action::Leave, extra: false };
        let mut stack = [window(80), window(160), window(250), window(400)];
        cover(&r, &r.into(), &mut stack, 0, false);
        assert_eq!(stack.map(|w| w.action), [Action::Slide, Action::Raise, Action::Raise, Action::Leave]);
    }

    #[test]
    fn step_and_stop() {
        let mut pos = Motion::new(Point::default(), 1.0, false);
        let mut scale = Motion::new(Point::default(), 1.0, true);
        let target = Point { x: 150.0, y: -50.0 };
        assert!(move_to(&mut pos, &mut scale, target, Point { x: 2.0, y: 0.0 }));
        assert!(!pos.step(0, false, true));
        assert!(pos.step(16, false, false));
        assert_eq!(pos.value, target);
        assert_eq!(scale.target.y, 2.0);
    }
}
