// SPDX-FileCopyrightText: 2007 Philip Falkner <philip.falkner@gmail.com>
// SPDX-FileCopyrightText: 2009 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2010 Alexandre Pereira <pereira.alex@gmail.com>
// SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2007 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2009 Marco Martin notmart @gmail.com
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Windows hinged along one edge, broken into pieces, or sliding in from a screen edge.
use facet_geometry::{Point, Rect, quads::Quad};

#[repr(C)]
pub struct Glide {
    pub edge: i32,
    pub angle: [f64; 2],
    pub distance: [f64; 2],
    pub opacity: [f64; 2],
}

/// The rows for x, y and the perspective divisor. Keep the order and precision of
/// the viewport, frustum and model operations. We never need the depth of a corner.
struct Projection([[f32; 4]; 3]);

impl Projection {
    fn new(rect: &Rect<f64>) -> Self {
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        let tangent = (60.0_f32.to_radians() / 2.0).tan();
        let y = 0.1 * tangent;
        let x = y * (width / height) as f32;
        let factor = (1.1 * f64::from(tangent) / f64::from(y)) as f32;
        let (half_width, half_height) = (width as f32 / 2.0, height as f32 / 2.0);
        let mut matrix = Self([
            [half_width * (0.2 / (2.0 * x)), 0.0, -(rect.left as f32 + half_width), 0.0],
            [0.0, half_height * (0.2 / (-2.0 * y)), -(rect.top as f32 + half_height), 0.0],
            [0.0, 0.0, -1.0, 0.0],
        ]);
        matrix.translate(-x * factor, y * factor, -1.1);
        matrix.scale((f64::from(2.0 * x * factor) / width) as f32, (f64::from(-2.0 * y * factor) / height) as f32, 0.001);
        matrix.translate(-rect.left as f32, -rect.top as f32, 0.0);
        matrix
    }

    fn translate(&mut self, x: f32, y: f32, z: f32) {
        for row in &mut self.0 {
            row[3] += row[0] * x + row[1] * y + row[2] * z;
        }
    }

    fn scale(&mut self, x: f32, y: f32, z: f32) {
        for row in &mut self.0 {
            row[0] *= x;
            row[1] *= y;
            row[2] *= z;
        }
    }

    fn turn(&mut self, size: Point, edge: i32, angle: f32, distance: f32) {
        // Clockwise from the top. A positive angle sends the free edge away.
        let vertical = matches!(edge, 1 | 3);
        let far = matches!(edge, 1 | 2);
        let hinge = |length: f64, fixed: bool| if !fixed { length as f32 / 2.0 } else if far { length as f32 } else { 0.0 };
        let (x, y) = (hinge(size.x, vertical), hinge(size.y, !vertical));
        self.translate(x, y, -distance);
        let (sin, cos) = match angle {
            90.0 | -270.0 => (1.0, 0.0),
            -90.0 | 270.0 => (-1.0, 0.0),
            180.0 | -180.0 => (0.0, -1.0),
            _ => angle.to_radians().sin_cos(),
        };
        let axis = usize::from(!vertical);
        for row in &mut self.0 {
            row[axis] = row[axis] * cos + row[2] * if far { sin } else { -sin };
        }
        self.translate(-x, -y, 0.0);
    }

    fn map(&self, quads: &mut [Quad]) {
        for vertex in quads.iter_mut().flat_map(|q| &mut q.0) {
            let [x, y, w] = self.0.map(|r| vertex.x * f64::from(r[0]) + vertex.y * f64::from(r[1]) + f64::from(r[3]));
            vertex.x = x / w;
            vertex.y = y / w;
        }
    }
}

pub fn glide(quads: &mut [Quad], rect: &Rect<f64>, size: Point, glide: &Glide, t: f64) -> f64 {
    let mix = |[a, b]: [f64; 2]| a * (1.0 - t) + b * t;
    if !rect.is_empty() {
        let mut matrix = Projection::new(rect);
        matrix.turn(size, glide.edge, mix(glide.angle) as f32, mix(glide.distance) as f32);
        matrix.map(quads);
    }
    mix(glide.opacity)
}

pub fn sheet(quads: &mut [Quad], rect: &Rect<f64>, window: &Rect<f64>, parent: i32, t: f64) {
    if !rect.is_empty() {
        let mut matrix = Projection::new(rect);
        matrix.scale(1.0, t as f32, t as f32);
        matrix.translate(0.0, (-(window.top - f64::from(parent)) * (1.0 - t)) as f32, 0.0);
        matrix.turn(Point { x: window.right - window.left, y: 0.0 }, 0, (-60.0 * (1.0 - t)) as f32, 0.0);
        matrix.map(quads);
    }
}

/// The first three draws of the system random number generator seeded with the
/// piece number. Keep this private to the effect so it never resets another user's sequence.
fn scatter(index: usize) -> [i32; 3] {
    let mut state = [0_u32; 31];
    state[0] = (index as u32).max(1);
    for i in 1..31 {
        state[i] = (u64::from(state[i - 1]) * 16807 % 2147483647) as u32;
    }
    for _ in 0..10 {
        for i in 0..31 {
            let next = (i + 3) % 31;
            state[next] = state[next].wrapping_add(state[i]);
        }
    }
    [0, 1, 2].map(|i| (state[i + 3].wrapping_add(state[i]) >> 1) as i32)
}

pub fn fall(quads: &mut [Quad], size: Point, progress: f64) -> f64 {
    let t = progress.clamp(0.0, 1.0);
    let t = t * t * t;
    for (i, Quad(corners)) in quads.iter_mut().enumerate() {
        let [x, y, spin] = scatter(i);
        let shift = |at: f64, length: f64, random: i32| {
            let speed = if length == 0.0 { 0.0 } else { (at - length / 2.0) / length * 100.0 };
            (speed + f64::from(random % 21 - 10)) * (t * 64.0)
        };
        let dx = shift(corners[0].x, size.x, x);
        let dy = shift(corners[0].y, size.y, y);
        let mut center = Point::default();
        for v in &mut *corners {
            v.x += dx;
            v.y += dy;
            center.x += v.x;
            center.y += v.y;
        }
        let center = center * 0.25;
        let by = progress * (f64::from(spin % 720 - 360) / 360.0 * std::f64::consts::TAU);
        for v in corners {
            let delta = Point { x: v.x, y: v.y } - center;
            let (sin, cos) = (delta.y.atan2(delta.x) + by).sin_cos();
            let distance = delta.length();
            v.x = center.x + distance * cos;
            v.y = center.y + distance * sin;
        }
    }
    1.0 - t
}

/// Numbered as SlidingPopupsEffect::Location.
#[repr(C)]
#[derive(Clone, Copy)]
pub enum Edge { Left, Top, Right, Bottom }

impl Edge {
    fn near(self) -> bool { matches!(self, Self::Left | Self::Top) }
    fn horizontal(self) -> bool { matches!(self, Self::Left | Self::Right) }
    fn edge(self, r: &Rect<f64>) -> f64 {
        match self { Self::Left => r.left, Self::Top => r.top, Self::Right => r.right, Self::Bottom => r.bottom }
    }
    fn signed(self, distance: f64) -> f64 { if self.near() { distance } else { -distance } }

    pub fn offset(self, screen: &Rect<f64>, window: &Rect<f64>, offset: i32) -> i32 {
        if offset == -1 { self.signed(self.edge(window) - self.edge(screen)).max(0.0) as i32 } else { offset.max(0) }
    }

    pub fn area(self, screen: &Rect<f64>, mut window: Rect<f64>, offset: i32) -> Rect<f64> {
        let edge = match self { Self::Left => &mut window.left, Self::Top => &mut window.top, Self::Right => &mut window.right, Self::Bottom => &mut window.bottom };
        *edge = self.edge(screen) + self.signed(f64::from(offset));
        window
    }

    pub fn slide(self, window: &Rect<f64>, length: i32, default: i32, t: f64) -> Popup {
        let size = if self.horizontal() { window.right - window.left } else { window.bottom - window.top };
        let length = f64::from(if length > 0 { length } else { default });
        let by = -self.signed(size.min(length) * (1.0 - t));
        let (x, y) = if self.horizontal() { (by, 0.0) } else { (0.0, by) };
        Popup { x, y, opacity: if length < size { t } else { 1.0 } }
    }
}

#[repr(C)]
pub struct Popup { pub x: f64, pub y: f64, pub opacity: f64 }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_and_closed() {
        let frame = Rect::new(0.0, 0.0, 400.0, 250.0);
        let mut pieces = [Quad::default()];
        pieces[0].0[0].y = 250.0;
        let params = Glide { edge: 1, angle: [70.0, 0.0], distance: [55.0, 0.0], opacity: [0.2, 1.0] };
        assert_eq!(glide(&mut pieces, &frame, Point { x: 400.0, y: 250.0 }, &params, 1.0), 1.0);
        assert!((pieces[0].0[0].y - 250.0).abs() < 0.0001);
        sheet(&mut pieces, &frame, &frame, -120, 0.0);
        assert_eq!(pieces[0].0[0].y, pieces[0].0[1].y);
        assert_eq!(fall(&mut pieces, Point::default(), 1.1), 0.0);
        assert!(pieces[0].0[0].x.is_finite());
        assert_eq!(scatter(0), [1804289383, 846930886, 1681692777]);
    }

    #[test]
    fn popup_limits() {
        let screen = Rect::new(-500.0, 0.0, 0.0, 800.0);
        let frame = Rect::new(-480.5, 5.0, -120.0, 85.0);
        assert_eq!(Edge::Left.offset(&screen, &frame, -1), 19);
        assert_eq!(Edge::Right.offset(&screen, &frame, -3), 0);
        assert_eq!(Edge::Bottom.area(&screen, frame, 0).bottom, 800.0);
        assert_eq!(Edge::Top.slide(&frame, 0, 80, 0.25).opacity, 1.0);
        assert_eq!(Edge::Right.slide(&frame, 40, 80, 0.25).x, 30.0);
    }
}
