// SPDX-FileCopyrightText: 2012 Filip Wieladek <wattos@gmail.com>
// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2007 Christian Nitschkowski <christian.nitschkowski@kdemail.net>
// SPDX-FileCopyrightText: 2023 Andrew Shark <ashark at linuxcomp.ru>
// SPDX-FileCopyrightText: 2010 Jorge Mata <matamax123@gmail.com>
// SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2010 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2020 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2001 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2007 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2011 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Rings, drawing, finding and enlarging the area under the pointer.
use crate::zoom::Place;
use facet_geometry::{Point, Rect};
use std::f64::consts::PI;

#[repr(C)]
pub struct Ring {
    pub radius: f32,
    pub alpha: f32,
}

pub fn ring(life: f32, count: i32, max: f32, time: i32, press: bool, index: i32) -> Ring {
    let time = time as f32;
    let delay = life / (count as f32 * 3.0) * index as f32;
    let elapsed = if press { time } else { life - time };
    Ring { radius: ((elapsed - delay) / life) * max, alpha: (life - time - delay) / life }
}

pub fn fade(time: i32, life: f32) -> f32 {
    let t = (time as f32 * 2.0 - life) / life;
    if t < 0.0 { 1.0 } else { 1.0 - t * t }
}

/// At full pressure even the innermost ring must make progress.
pub fn spacing(size: f32, pressure: f64) -> i32 { ((f64::from(size) * (1.0 - pressure)) as i32).max(1) }

pub fn click_area(pos: Point, size: f32, line: f32) -> Rect<i32> {
    let radius = (size + line) as i32;
    let start = |at: f64| (at - f64::from(radius)) as i32;
    let (x, y) = (start(pos.x), start(pos.y));
    Rect::new(x, y, x + 2 * radius, y + 2 * radius)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex(pub f32, pub f32);

pub fn circle(cx: f32, cy: f32, radius: f32, scale: f32, vertices: &mut [Vertex; 80]) {
    // Keep the original rounded value of pi.
    let (sin, cos) = ((2.0 * 31415926.0 / 10000000.0 / 80.0) as f32).sin_cos();
    let (mut x, mut y) = (radius, 0.0);
    for v in vertices {
        *v = Vertex((x + cx) * scale, (y + cy) * scale);
        (x, y) = (cos * x - sin * y, sin * x + cos * y);
    }
}

#[repr(C)]
pub enum Button { Update, Press, Release }

pub fn button(down: bool, before: bool, held: bool, time: i32, life: f32) -> Button {
    if down && !before { Button::Press } else if before && !down && (!held || time as f32 > life) { Button::Release } else { Button::Update }
}

pub fn mark_area(a: Point, b: Point, width: i32) -> Rect<i32> {
    // Round outwards, including the stroke on the far side of a fractional point.
    Rect::new(a.x.min(b.x).floor() as i32 - width, a.y.min(b.y).floor() as i32 - width,
              a.x.max(b.x).ceil() as i32 + width, a.y.max(b.y).ceil() as i32 + width)
}

/// The tail stays at the start as the arrow moves. Free drawing can continue at its head.
pub fn arrow(head: Point, tail: Point) -> [Point; 6] {
    let direction = tail - head;
    let angle = direction.y.atan2(direction.x);
    let tip = |a: f64| head + Point { x: (50.0 * a.cos()).trunc(), y: (50.0 * a.sin()).trunc() };
    [tail, head, tip(angle + PI / 6.0), head, tip(angle - PI / 6.0), head]
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tracking { Modifiers, Shortcut, Inactive }

impl Tracking {
    pub fn next(self, toggle: bool, matches: bool) -> Self {
        use Tracking::*;
        match (self, toggle, matches) {
            (Shortcut, true, _) => Inactive,
            (Shortcut, _, _) | (_, true, _) => Shortcut,
            (_, _, true) => Modifiers,
            _ => Inactive,
        }
    }
}

pub fn angle(second: i32, millis: i32) -> f64 { f64::from(second % 4) * 90.0 + f64::from(millis) / 1000.0 * 90.0 }

#[repr(C)]
pub struct Feedback {
    pub progress: i32,
    pub color: i32,
    pub scale: Point,
    pub by: Point,
}

pub fn feedback(progress: i32, elapsed: i32) -> Feedback {
    let progress = (progress + elapsed).rem_euclid(500);
    let color = [0, 1, 2, 3, 2][((progress + 50) / 100 % 5) as usize];
    let squeeze = ((f64::from(progress) / 500.0 - 0.25) * PI).cos().powi(2) * 24.0 - 12.0;
    let size = Point { x: (64.0 + squeeze).trunc(), y: (64.0 - squeeze).trunc() };
    Feedback { progress, color, scale: size * (1.0 / 64.0), by: size * (-1.0 / 16.0) }
}

pub fn offset(cursor: Point, cursor_size: i32, icon: Place, screen: &Rect<f64>, progress: i32, bouncing: bool) -> Point {
    let gap = match cursor_size { ..=16 => 15.0, ..=32 => 23.0, ..=48 => 31.0, _ => 39.0 };
    let margin = gap / 4.0;
    let bound = |at: f64, size: i32, start: f64, end: f64| {
        let first = at + gap;
        let last = first + f64::from(size);
        if last > end - margin { gap + (end - margin - last) } else if first < start + margin { gap + (start + margin - first) } else { gap }
    };
    let bounce = if bouncing { (((f64::from(progress) / 500.0 + 1.0) * PI).sin() * 24.0 + 8.0).trunc() } else { 0.0 };
    Point { x: bound(cursor.x, icon.x, screen.left, screen.right), y: bound(cursor.y, icon.y, screen.top, screen.bottom) + bounce }
}

pub fn magnify(zoom: f64, target: f64, elapsed: i32, duration: i64) -> f64 {
    let part = f64::from(elapsed) / duration as f64;
    if target > zoom { (zoom * (1.0 + part).max(1.2)).min(target) } else { (zoom * (1.0 - part).min(0.8)).max(target) }
}

pub fn target(zoom: f64, delta: f64) -> f64 { (zoom + delta * (zoom / 2.0)).clamp(1.0, 100.0) }

pub fn lens(pos: Point, size: Place, frame: bool) -> Rect<i32> {
    let edge = if frame { 5 } else { 0 };
    let start = |at: f64, length: i32| (at - f64::from(length / 2)) as i32;
    let (x, y) = (start(pos.x, size.x), start(pos.y, size.y));
    Rect::new(x - edge, y - edge, x + size.x + edge, y + size.y + edge)
}

pub fn source(pos: Point, size: Place, zoom: f64) -> Rect<i32> {
    let (w, h) = (f64::from(size.x) / zoom, f64::from(size.y) / zoom);
    let (x, y) = (pos.x - w / 2.0, pos.y - h / 2.0);
    Rect::new(x, y, x + w, y + h).rounded()
}

pub fn frame(pos: Point, size: Place, scale: f64, vertices: &mut [Vertex; 24]) {
    let bounds = |outer| Rect::<f64>::from(lens(pos, size, outer)).scaled(scale, scale);
    let (inside, outside) = (bounds(false), bounds(true));
    let strips = [Rect { bottom: inside.top, ..outside }, Rect { right: inside.left, ..outside },
                  Rect { left: inside.right, ..outside }, Rect { top: inside.bottom, ..outside }];
    for (r, out) in strips.iter().zip(vertices.chunks_exact_mut(6)) {
        let [l, t, r, b] = [r.left, r.top, r.right, r.bottom].map(|v| v as f32);
        out.copy_from_slice(&[Vertex(r,t), Vertex(l,t), Vertex(l,b), Vertex(l,b), Vertex(r,b), Vertex(r,t)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks() {
        assert_eq!(spacing(20.0, 1.0), 1);
        assert_eq!(spacing(20.0, 0.5), 10);
        assert_eq!(fade(50, 100.0), 1.0);
        assert_eq!(ring(100.0, 3, 60.0, 25, false, 0).radius, 45.0);
        assert!(matches!(button(false, true, true, 50, 100.0), Button::Update));
    }

    #[test]
    fn across_zero() {
        let a = Point { x: -35.5, y: 2.0 };
        let b = Point { x: 0.0, y: -12.5 };
        assert_eq!(mark_area(a, b, 2), Rect::new(-38, -15, 2, 4));
        assert_eq!(arrow(a,b)[5], a);
        assert_eq!(arrow(a,b)[0], b);
    }

    #[test]
    fn arcs_and_bounce() {
        assert_eq!(Tracking::Modifiers.next(true, false), Tracking::Shortcut);
        assert_eq!(Tracking::Shortcut.next(false, false), Tracking::Shortcut);
        assert_eq!(angle(4, 0), 0.0);
        assert_eq!(feedback(499, 51).color, 1);
        assert_eq!(feedback(125, 0).scale.x, 76.0 / 64.0);
        let screen = Rect::new(0.0, 0.0, 50.0, 50.0);
        assert_eq!(offset(Point::default(), 24, Place { x: 32, y: 32 }, &screen, 0, false).x, 12.25);
    }

    #[test]
    fn odd_lens() {
        let size = Place { x: 51, y: 31 };
        assert_eq!(lens(Point::default(), size, true), Rect::new(-30, -20, 31, 21));
        assert_eq!(source(Point::default(), size, 2.0), Rect::new(-13, -8, 13, 8));
        assert_eq!(magnify(1.0, 2.0, 0, 500), 1.2);
        assert_eq!(target(95.0, 1.0), 100.0);
    }
}
