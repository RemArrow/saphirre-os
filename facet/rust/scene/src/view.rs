// SPDX-FileCopyrightText: 2022, 2023 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Logical coordinates, device pixels and the (possibly turned) render target.
use crate::atlas::Pixels;
use facet_geometry::{Point, Rect, Transform};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub rect: Rect<f64>,
    pub scale: f64,
    pub offset: [i32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub enum Mapping {
    ToDevice,
    FromDevice,
    ToTexture,
    ToTarget,
}

impl View {
    pub fn device_rect(self) -> Rect<i32> {
        let [x, y] = self.offset;
        let size = |a: f64, b: f64| ((b - a) * self.scale).round() as i32;
        Rect::new(x, y, x.wrapping_add(size(self.rect.left, self.rect.right)), y.wrapping_add(size(self.rect.top, self.rect.bottom)))
    }

    pub fn device(self, r: Rect<f64>) -> Rect<f64> {
        let [x, y] = self.offset.map(f64::from);
        r.translated(-self.rect.left, -self.rect.top).scaled(self.scale, self.scale).translated(x, y)
    }

    #[inline]
    pub fn logical(self, r: Rect<f64>) -> Rect<f64> {
        let [x, y] = self.offset.map(f64::from);
        let inv = 1.0 / self.scale;
        r.translated(-x, -y).scaled(inv, inv).translated(self.rect.left, self.rect.top)
    }

    pub fn scaled(self) -> Rect<i32> { self.rect.scaled(self.scale, self.scale).rounded() }

    /// A render target starts at the nearest pixel, unlike the logical viewport.
    fn shift(self) -> [i32; 2] {
        let origin = self.scaled();
        [self.offset[0].wrapping_sub(origin.left), self.offset[1].wrapping_sub(origin.top)]
    }

    pub fn texture(self, r: Rect<f64>, whole: bool) -> Rect<f64> {
        let [x, y] = self.shift();
        let scaled = r.scaled(self.scale, self.scale);
        if whole { scaled.rounded().translated(x, y).into() } else { scaled.translated(x.into(), y.into()) }
    }

    #[inline]
    pub fn map(self, r: Rect<f64>, how: Mapping, whole: bool, turn: Transform, bounds: Pixels) -> Rect<f64> {
        match how {
            Mapping::ToDevice => self.device(r),
            Mapping::FromDevice => self.logical(r),
            Mapping::ToTexture => self.texture(r, whole),
            Mapping::ToTarget => turn.rect(&self.texture(r, whole), (bounds.width.into(), bounds.height.into())),
        }
    }

    pub fn target_point(self, p: Point, whole: bool, turn: Transform, bounds: Pixels) -> Point {
        // In this order, like the original. A rectangle gets the difference of the two in one step.
        let origin = self.scaled();
        let at = |v: f64, start: i32, by: i32| {
            let v = v * self.scale;
            (if whole { v.round() } else { v }) - f64::from(start) + f64::from(by)
        };
        let point = (at(p.x, origin.left, self.offset[0]), at(p.y, origin.top, self.offset[1]));
        let (x, y) = turn.point(point, (bounds.width.into(), bounds.height.into()));
        Point { x, y }
    }

    /// Keep the order of rounding and adding the offset. It differs between the two viewport classes.
    #[inline]
    pub fn aligned(self, r: Rect<f64>, how: Mapping, inside: bool, shift_last: bool) -> Rect<i32> {
        let view = if shift_last { View { offset: [0; 2], ..self } } else { self };
        let mapped = view.map(r, how, false, Transform::Normal, Pixels::default());
        let result = if inside { mapped.rounded_in() } else { mapped.rounded_out() };
        if shift_last { result.translated(self.offset[0], self.offset[1]) } else { result }
    }
}

pub fn projection_scale(size: Pixels, offset: [i32; 2]) -> Point {
    let factor = |len, by| (f64::from(len) - 2.0 * f64::from(by)) / f64::from(len);
    Point { x: factor(size.width, offset[0]), y: factor(size.height, offset[1]) }
}

/// Snap both edges independently. Prefer the smallest suitable hardware buffer, keeping the first on a tie.
pub fn viewport(r: Rect<f64>, scale: f64, sizes: &[Pixels]) -> Rect<f64> {
    let buffer = r.scaled(scale, scale);
    let fits = |s: &&Pixels| f64::from(s.width) >= buffer.right - buffer.left && f64::from(s.height) >= buffer.bottom - buffer.top;
    let best = sizes.iter().filter(fits).min_by_key(|s| i64::from(s.width) * i64::from(s.height));
    let snap = |v: f64| v.round() / scale;
    let (x, y) = (snap(buffer.left), snap(buffer.top));
    match best {
        Some(s) => crate::sized(x, y, f64::from(s.width) / scale, f64::from(s.height) / scale),
        None => Rect::new(x, y, snap(buffer.right), snap(buffer.bottom)),
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Display {
    pub view: View,
    pub refresh: u32,
}

/// Frame callbacks and presentation feedback go to the display with the most pixels of the surface.
pub fn primary(displays: &[Display], mut place: impl FnMut(f64) -> Rect<f64>) -> usize {
    let visible = |(index, d): (usize, &Display)| {
        let v = d.view;
        let r = v.device(place(v.scale)).rounded().intersected(&v.device_rect());
        let area = (i64::from(r.right) - i64::from(r.left)) * (i64::from(r.bottom) - i64::from(r.top));
        (!r.is_empty()).then_some((area, d.refresh, std::cmp::Reverse(index)))
    };
    displays.iter().enumerate().filter_map(visible).max().map_or(displays.len(), |(_, _, i)| i.0)
}
