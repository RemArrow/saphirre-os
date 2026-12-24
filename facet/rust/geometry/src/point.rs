// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use std::ops::{Add, Mul, Sub};

/// A place, or a way from one place to another.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn length(self) -> f64 { (self.x * self.x + self.y * self.y).sqrt() }
}

impl Add for Point {
    type Output = Point;
    fn add(self, other: Point) -> Point { Point { x: self.x + other.x, y: self.y + other.y } }
}
impl Sub for Point {
    type Output = Point;
    fn sub(self, other: Point) -> Point { Point { x: self.x - other.x, y: self.y - other.y } }
}
impl Mul<f64> for Point {
    type Output = Point;
    fn mul(self, factor: f64) -> Point { Point { x: self.x * factor, y: self.y * factor } }
}
