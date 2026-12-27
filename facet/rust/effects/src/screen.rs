// SPDX-FileCopyrightText: 2010 Fredrik Höglund <fredrik@kde.org>
// SPDX-FileCopyrightText: 2011 Philipp Knechtges <philipp-dev@knechtges.com>
// SPDX-FileCopyrightText: 2018 Alex Nemeth <alex.nemeth329@gmail.com>
// SPDX-FileCopyrightText: 2021 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2022 Arjen Hiemstra <ahiemstra@heimr.nl>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Screen rotation, the two passes of a blur and the frame counter.
use crate::zoom::Place;
use facet_geometry::{Point, Rect, Transform};

pub fn angle(current: Transform, old: Transform) -> f64 {
    // Ignore reflections. For a half turn the sign matters.
    let turns = current as i32 % 4 - old as i32 % 4;
    f64::from(match turns { 3 => -1, -3 => 1, other => other } * 90)
}

#[repr(C)]
pub struct Rotation {
    pub area: Rect<f64>,
    pub angle: f64,
    pub center: Point,
}

pub fn rotate(old: &Rect<f64>, new: &Rect<f64>, angle: f64, t: f64) -> Rotation {
    let mix = |a: f64, b: f64| (1.0 - t) * a + t * b;
    let center = Point { x: new.left + (new.right - new.left) / 2.0, y: new.top + (new.bottom - new.top) / 2.0 };
    let width = mix(old.right - old.left, new.right - new.left);
    let height = mix(old.bottom - old.top, new.bottom - new.top);
    let (x, y) = (center.x - width / 2.0, center.y - height / 2.0);
    Rotation { area: Rect::new(x, y, width + x, height + y), angle: angle * (1.0 - t), center }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blur {
    pub iterations: i32,
    pub offset: i32,
    pub expand: i32,
}

/// The fifteen slider positions. Each additional pass halves the texture size.
/// Divide the positions in proportion to the useful range of offsets, rounding
/// up until the last pass. The shader receives the integer part of the offset.
pub fn blur(strength: i32) -> Blur {
    let strength = strength.clamp(1, 15);
    let (iterations, first, count, low, range, expand) = match strength {
        1..=2 => (1, 0, 2, 1.0, 1.0, 10),
        3..=4 => (2, 2, 2, 2.0, 1.0, 20),
        5..=9 => (3, 4, 5, 2.0, 3.0, 50),
        _ => (4, 9, 6, 3.0, 5.0, 150),
    };
    let offset = (low + (range / count as f32) * (strength - first) as f32) as i32;
    Blur { iterations, offset, expand }
}

pub fn texture(size: Place, level: u32) -> Place {
    let divisor = f64::from(1 << level.min(4));
    let reduce = |length| (f64::from(length) / divisor).round() as i32;
    Place { x: reduce(size.x), y: reduce(size.y) }
}

pub fn half_pixel(size: Place) -> Point { Point { x: 0.5 / f64::from(size.x), y: 0.5 / f64::from(size.y) } }

pub fn saturation(value: i32) -> [f32; 16] {
    let amount = f64::from(value) / 100.0;
    let mut matrix = [0.0; 16];
    for (i, weight) in [0.2126, 0.7152, 0.0722].into_iter().enumerate() {
        let gray = (1.0 - amount) * weight;
        matrix[4*i..4*i+3].fill(gray as f32);
        matrix[5*i] = (gray + amount) as f32;
    }
    matrix[15] = 1.0;
    matrix
}

pub fn should_blur(desktop: bool, fullscreen: bool, forced: bool, transformed: bool, scale: Point, by: Point) -> bool {
    let unchanged = |value: f64| (value - 1.0).abs() * 1e12 <= value.abs().min(1.0);
    !desktop && (forced || (!fullscreen && !transformed && by == Point::default() && (unchanged(scale.x) || unchanged(scale.y))))
}

pub fn native_box(frame: &Rect<f64>, scale: Point, by: Point, device: f64, background: &Rect<i32>) -> Rect<i32> {
    let (x, y) = (frame.left + by.x, frame.top + by.y);
    let native = Rect::new(x, y, x + (frame.right - frame.left) * scale.x, y + (frame.bottom - frame.top) * scale.y);
    native.scaled(device, device).rounded().translated(-background.left, -background.top)
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Vertex {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
}

/// Two triangles, with the texture counted from the bottom.
fn triangles(area: &Rect<f64>, u: [f32; 2], v: [f32; 2]) -> [Vertex; 6] {
    let x = [area.left as f32, area.right as f32];
    let y = [area.top as f32, area.bottom as f32];
    [(0,0), (1,1), (0,1), (0,0), (1,0), (1,1)].map(|(i,j)| Vertex { x: x[i], y: y[j], u: u[i], v: v[j] })
}

pub fn screen(area: &Rect<f64>, scale: f64) -> [Vertex; 6] {
    triangles(&area.scaled(scale, scale), [0.0, 1.0], [1.0, 0.0])
}

#[repr(C)]
pub struct Background {
    pub area: Rect<i32>,
    pub scaled: Rect<i32>,
    pub device: Rect<i32>,
    pub scale: f64,
}

/// First the whole texture for the offscreen passes, then only the visible parts.
pub fn vertices(background: &Background, shape: &[Rect<f64>], clips: Option<&[Rect<i32>]>, out: &mut Vec<Vertex>) {
    let Background { area, scaled, device, scale } = *background;
    let width = (scaled.right - scaled.left) as f32;
    let height = (scaled.bottom - scaled.top) as f32;
    if width == 0.0 || height == 0.0 { return; }
    let append = |rect: &Rect<f64>, out: &mut Vec<Vertex>| {
        if out.is_empty() {
            let local = Rect::new(0.0, 0.0, f64::from(area.right-area.left), f64::from(area.bottom-area.top));
            out.extend(screen(&local, 1.0));
        }
        let u = [rect.left, rect.right].map(|x| x as f32 / width);
        let v = [rect.top, rect.bottom].map(|y| 1.0 - y as f32 / height);
        out.extend(triangles(rect, u, v));
    };
    let local = |r: &Rect<f64>| r.translated(-f64::from(area.left), -f64::from(area.top)).scaled(scale, scale).rounded();
    if let Some(clips) = clips {
        for clip in clips {
            let clip = clip.translated(-device.left, -device.top);
            for r in shape {
                let visible = clip.intersected(&local(r));
                if !visible.is_empty() { append(&visible.into(), out); }
            }
        }
    } else {
        for r in shape { append(&local(r).into(), out); }
    }
}

#[repr(C)]
pub struct Counter {
    pub area: Rect<i32>,
    pub maximum: u32,
    pub frames: i32,
    pub update: bool,
}

pub fn counter(view: &Rect<f64>, refresh: u32, frames: i32, elapsed: i64) -> Counter {
    let x = (view.left + (view.right - view.left) - 300.0) as i32;
    let y = view.top as i32;
    let maximum = ((f64::from(refresh) / 1000.0).round() as u32).max(1);
    Counter { area: Rect::new(x, y, x+300, y+150), maximum, frames: frames.saturating_add(1), update: elapsed >= 1_000_000_000 }
}

/// Window View's touch gesture, in logical pixels.
pub fn progress(border: i32, delta: Point) -> f64 {
    let along = if matches!(border, 0 | 4) { delta.y } else { delta.x };
    (along.abs() / 500.0).min(1.0)
}

/// The closest of the views that end further on one side than another one does. The side is that of `Qt::Edge`. If two are
/// as close, the one that starts further down counts, or further to the right for the top and the bottom, then the first one.
pub fn next_view(views: &[Rect<i32>], from: &Rect<i32>, side: u32) -> Option<usize> {
    let place = |view: &Rect<i32>| {
        let [left, top, right, bottom] = [view.left, view.top, view.right, view.bottom].map(i64::from);
        match side {
            1 => Some((-top, left)),
            2 => Some((-left, top)),
            4 => Some((right, top)),
            8 => Some((bottom, left)),
            _ => None,
        }
    };
    let (start, _) = place(from)?;
    let further = views.iter().enumerate().filter_map(|(i, view)| place(view).filter(|(way, _)| *way > start).map(|(way, across)| ((way, -across), i)));
    further.min().map(|(_, i)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn turns() {
        assert_eq!(angle(Transform::Flip270, Transform::Normal), -90.0);
        let area = Rect::new(0.0, 0.0, 800.0, 600.0);
        let new = Rect::new(0.0, 0.0, 600.0, 800.0);
        assert_eq!(rotate(&area, &new, 90.0, 0.5).area, Rect::new(-50.0, 50.0, 650.0, 750.0));
    }

    #[test]
    fn passes() {
        assert_eq!(blur(-1), blur(1));
        assert_eq!(blur(16), Blur { iterations: 4, offset: 8, expand: 150 });
        assert_eq!(texture(Place { x: 7, y: 8 }, 1).x, 4);
        let area = Rect::new(0,0,50,40);
        let mut out = Vec::new();
        let background = Background { area, scaled: area, device: area, scale: 1.0 };
        vertices(&background, &[area.into()], Some(&[]), &mut out);
        assert!(out.is_empty());
        vertices(&background, &[area.into()], None, &mut out);
        assert_eq!(&out[0..6], &out[6..]);
    }

    #[test]
    fn count() {
        let next = counter(&Rect::default(), 0, 11, 1_000_000_000);
        assert!(next.update);
        assert_eq!((next.frames, next.maximum), (12,1));
        assert_eq!(progress(4, Point { x: 0.0, y: -550.0 }), 1.0);
    }
    #[test]
    fn views_next_to_each_other() {
        let at = |x, y| Rect::new(x, y, x + 100, y + 100);
        let views = [at(0, 0), at(100, 0), at(200, 0), at(200, 100), at(200, 100)];
        let next = |from: usize, side| next_view(&views, &views[from], side);
        assert_eq!((next(0, 4), next(1, 4), next(2, 4)), (Some(1), Some(3), None));
        assert_eq!((next(2, 2), next(0, 2)), (Some(1), None));
        assert_eq!((next(3, 1), next(0, 8), next(3, 8)), (Some(2), Some(3), None));
        assert_eq!((next(1, 0), next_view(&[], &at(0, 0), 1)), (None, None));
    }
}
