// SPDX-FileCopyrightText: 2007 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2008 Lucas Murray <lmurray@undefinedfire.com>
// SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The way from one virtual desktop to another. Places count in desktops: 1.2 is a fifth past the second one.
use crate::zoom::Place;
use facet_geometry::Point;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Path {
    pub start: Point,
    pub end: Point,
}

impl Path {
    /// The shortest way if there is no edge, and the first desktop comes again after the last.
    pub fn shortest(self, grid: Place) -> Path {
        let (left, right) = shortest(self.start.x, self.end.x, grid.x);
        let (top, bottom) = shortest(self.start.y, self.end.y, grid.y);
        Path { start: Point { x: left, y: top }, end: Point { x: right, y: bottom } }
    }
}

fn shortest(mut start: f64, mut end: f64, count: i32) -> (f64, f64) {
    let count = f64::from(count);
    let low = |start: f64, end: f64| if start >= count && end >= count { (start % count, end % count) } else { (start, end) };
    (start, end) = low(start, end);
    // If it is more than half the way around, the other direction is shorter. Nothing may be negative, so the lower one
    // goes up.
    if (start - end).abs() > count / 2.0 {
        let (lower, higher) = if start < end { (&mut start, end) } else { (&mut end, start) };
        while *lower < higher {
            *lower += count;
        }
        (start, end) = low(start, end);
    }
    (start, end)
}

/// Where fingers may move the desktops: anywhere if they go around, else up to the last one.
pub fn within(place: Point, grid: Place, around: bool) -> Point {
    let along = |place: f64, count: i32| {
        let count = f64::from(count);
        match place {
            _ if around && place < 0.0 => place + (-place / count).ceil() * count,
            _ if around => place,
            _ if place < 0.0 => 0.0,
            _ if place > count - 1.0 => count - 1.0,
            _ => place,
        }
    };
    Point { x: along(place.x, grid.x), y: along(place.y, grid.y) }
}
