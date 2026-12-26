// SPDX-FileCopyrightText: 2025 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How bright a display should be in how much light. Whenever somebody changes the brightness, the curve learns from it.
use crate::json::Value;
use std::ops::Range;

/// So much light, and how bright the display is then
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub light: f64,
    pub brightness: f64,
}

/// Which points have to go so that the new one fits, and whether that one is needed. Then it comes to where they were.
/// More light never means a darker display.
pub fn adjust(points: &[Point], new: Point) -> (Range<usize>, bool) {
    let mut first = points.partition_point(|p| p.light < new.light);
    let mut last = points.partition_point(|p| p.light <= new.light);
    while first > 0 && points[first - 1].brightness >= new.brightness {
        first -= 1;
    }
    while last < points.len() && points[last].brightness <= new.brightness {
        last += 1;
    }
    // Of those that are equally bright, the outer ones stay.
    if first != last && points[first].brightness == new.brightness && points[first].light < new.light {
        first += 1;
    }
    if first != last && points[last - 1].brightness == new.brightness && points[last - 1].light > new.light {
        last -= 1;
    }
    let is_needed = first == 0 || last == points.len() || points[first - 1].brightness != points[last].brightness;
    (first..last, is_needed)
}

/// From a file. In old ones there is only the light, for steps of the same size.
pub fn read(all: &[Value]) -> Option<Vec<Point>> {
    let mut points = Vec::new();
    for (i, one) in all.iter().enumerate() {
        let new = match one.list() {
            Some([light, brightness]) => Point { light: light.number()?, brightness: brightness.number()? },
            Some(_) => return None,
            None => Point { light: one.number()?, brightness: i as f64 / (all.len() - 1) as f64 },
        };
        let (old, is_needed) = adjust(&points, new);
        points.splice(old, is_needed.then_some(new));
    }
    (!all.is_empty()).then_some(points)
}

pub fn write(points: &[Point]) -> Value { points.iter().map(|p| vec![p.light.into(), p.brightness.into()].into()).collect::<Vec<_>>().into() }

#[cfg(test)]
mod tests {
    use super::*;

    fn learn(all: &[(f64, f64)]) -> Vec<(f64, f64)> {
        let mut points = vec![Point { light: 0.0, brightness: 1.0 }];
        for (light, brightness) in all {
            let new = Point { light: *light, brightness: *brightness };
            let (old, is_needed) = adjust(&points, new);
            points.splice(old, is_needed.then_some(new));
        }
        points.iter().map(|p| (p.light, p.brightness)).collect()
    }

    #[test]
    fn it_never_goes_down() {
        assert_eq!(learn(&[(10.0, 0.3)]), [(10.0, 0.3)]);
        assert_eq!(learn(&[(10.0, 0.3), (100.0, 0.8), (50.0, 0.5)]), [(10.0, 0.3), (50.0, 0.5), (100.0, 0.8)]);
        assert_eq!(learn(&[(10.0, 0.3), (100.0, 0.8), (50.0, 0.9)]), [(10.0, 0.3), (50.0, 0.9)]);
        // Three with the same brightness are one too many.
        assert_eq!(learn(&[(10.0, 0.3), (100.0, 0.3), (50.0, 0.3)]), [(10.0, 0.3), (100.0, 0.3)]);
        assert_eq!(learn(&[(10.0, 0.3), (100.0, 0.3), (200.0, 0.3)]), [(10.0, 0.3), (200.0, 0.3)]);
    }

    #[test]
    fn files() {
        let read = |text: &str| super::read(Value::read(text.as_bytes()).unwrap().list().unwrap());
        assert_eq!(read("[0, 10, 100]").unwrap().iter().map(|p| p.brightness).collect::<Vec<_>>(), [0.0, 0.5, 1.0]);
        assert_eq!(write(&read("[[0, 0.25], [10, 1]]").unwrap()).write(), "[\n    [\n        0,\n        0.25\n    ],\n    [\n        10,\n        1\n    ]\n]\n");
        assert!(read("[]").is_none() && read("[[1]]").is_none() && read("[1, true]").is_none() && read("[[1, \"a\"]]").is_none());
    }
}
