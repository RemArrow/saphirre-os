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
/// More light never means a darker display. Nobody learns from nonsense.
pub fn adjust(points: &[Point], new: Point) -> (Range<usize>, bool) {
    if !new.light.is_finite() || !(0.0..=1.0).contains(&new.brightness) {
        return (0..0, false);
    }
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

/// How bright the display should be. Between two points, it's in between.
pub fn sample(points: &[Point], light: f64) -> f64 {
    let next = points.partition_point(|p| p.light < light);
    match (next.checked_sub(1).map(|before| points[before]), points.get(next)) {
        (Some(before), Some(after)) => mix(before.brightness, after.brightness, (light - before.light) / (after.light - before.light)),
        (one, other) => one.as_ref().or(other).map_or(0.0, |p| p.brightness),
    }
}

/// C++'s `std::lerp`, to the last digit: never past `b` on the way there.
fn mix(a: f64, b: f64, t: f64) -> f64 {
    if a <= 0.0 && b >= 0.0 || a >= 0.0 && b <= 0.0 {
        return t * b + (1.0 - t) * a;
    }
    if t == 1.0 {
        return b;
    }
    let mixed = a + t * (b - a);
    if (t > 1.0) == (b > a) { if b < mixed { mixed } else { b } } else if b > mixed { mixed } else { b }
}

/// From a file. In old ones there is only the light, for steps of the same size.
pub fn read(all: &[Value]) -> Option<Vec<Point>> {
    let mut points = Vec::new();
    for (i, one) in all.iter().enumerate() {
        let new = match one.list() {
            Some([light, brightness]) => Point { light: light.number()?, brightness: brightness.number()?.clamp(0.0, 1.0) },
            None if all.len() > 1 => Point { light: one.number()?, brightness: i as f64 / (all.len() - 1) as f64 },
            _ => return None,
        };
        let (old, is_needed) = adjust(&points, new);
        points.splice(old, is_needed.then_some(new));
    }
    (!points.is_empty()).then_some(points)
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
    fn nonsense_teaches_nothing() {
        let nonsense = [(f64::NAN, 0.5), (f64::INFINITY, 0.5), (5.0, f64::NAN), (5.0, 1.5), (5.0, -0.1)];
        assert_eq!(learn(&nonsense), [(0.0, 1.0)]);
        assert_eq!(learn(&[(10.0, 0.0), (20.0, 1.0)]), [(10.0, 0.0), (20.0, 1.0)]);
    }

    #[test]
    fn in_between() {
        let points = [(10.0, 0.25), (20.0, 0.75), (40.0, 0.75)].map(|(light, brightness)| Point { light, brightness });
        assert_eq!([0.0, 10.0, 15.0, 20.0, 30.0, 40.0, 99.0].map(|light| sample(&points, light)), [0.25, 0.25, 0.5, 0.75, 0.75, 0.75, 0.75]);
        assert_eq!((sample(&points[..1], 5.0), sample(&[], 5.0)), (0.25, 0.0));
        assert_eq!([(0.0, 1.0, 0.25), (0.1, 0.7, 1.0), (0.7, 0.1, 1.0), (0.2, 0.2, 0.3)].map(|(a, b, t)| mix(a, b, t)), [0.25, 0.7, 0.1, 0.2]);
    }

    #[test]
    fn files() {
        let read = |text: &str| super::read(Value::read(text.as_bytes()).unwrap().list().unwrap());
        assert_eq!(read("[0, 10, 100]").unwrap().iter().map(|p| p.brightness).collect::<Vec<_>>(), [0.0, 0.5, 1.0]);
        assert_eq!(write(&read("[[0, 0.25], [10, 1]]").unwrap()).write(), "[\n    [\n        0,\n        0.25\n    ],\n    [\n        10,\n        1\n    ]\n]\n");
        // Brighter than possible, and a single step, which says nothing
        assert_eq!(read("[[0, -1], [10, 7]]").unwrap().iter().map(|p| p.brightness).collect::<Vec<_>>(), [0.0, 1.0]);
        assert!(read("[12]").is_none());
        assert!(read("[]").is_none() && read("[[1]]").is_none() && read("[1, true]").is_none() && read("[[1, \"a\"]]").is_none());
    }
}
