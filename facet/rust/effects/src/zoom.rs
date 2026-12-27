// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2010 Sebastian Sauer <sebsauer@kdab.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which part of the screen the magnifier shows.
use facet_geometry::Rect;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
}

/// What the visible part follows, numbered as KWin's MouseTrackingType. The one that pushes is [`Push`].
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tracking {
    Proportional = 0,
    /// Never shows anything beyond the screen.
    Centered = 1,
    Disabled = 3,
    CenteredStrict = 4,
}

impl Tracking {
    /// People can write any number into the settings file. One that means nothing is what nobody has to choose.
    pub fn new(number: i32) -> Tracking {
        [Tracking::Centered, Tracking::Disabled, Tracking::CenteredStrict].into_iter().find(|tracking| *tracking as i32 == number).unwrap_or(Tracking::Proportional)
    }
}

/// The next zoom on the way from `source` to `target`, which takes `total` milliseconds.
pub fn step(zoom: f64, target: f64, source: f64, time: i32, total: i64) -> f64 {
    let step = f64::from((target - source).abs() as f32 * time as f32 / total as f32);
    if target > zoom { (zoom + step).min(target) } else { (zoom - step).max(target) }
}

/// How far everything moves so that the point is in view.
pub fn translation(tracking: Tracking, zoom: f64, point: Place, size: Place) -> Place {
    let along = |point: i32, size: i32| {
        let centered = (f64::from(size / 2) - f64::from(point) * zoom) as i32;
        match tracking {
            Tracking::Proportional => proportional(point, zoom),
            Tracking::CenteredStrict => centered,
            Tracking::Centered | Tracking::Disabled => centered.max((f64::from(size) - f64::from(size) * zoom) as i32).min(0),
        }
    };
    Place { x: along(point.x, size.x), y: along(point.y, size.y) }
}

fn proportional(point: i32, zoom: f64) -> i32 { -((f64::from(point) * (zoom - 1.0)) as i32) }

/// Sides of a screen where another one begins.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Neighbours {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

/// The visible part stays until the pointer touches the edge of a screen, and then moves that way.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Push {
    pub zoom: f64,
    /// This point of the screen is shown where it is.
    pub fixed: Place,
    pub movement: Place,
}

impl Push {
    /// Where the pointer appears on the screen.
    pub fn aim(&mut self, zoom: f64, pointer: Place, size: Place) -> Place {
        if zoom != self.zoom && zoom > 1.0 {
            // Zooms towards the pointer by keeping it at the same place.
            let factor = (self.zoom - 1.0) / (zoom - 1.0);
            let anchor = |fixed: i32, pointer: i32, size: i32| {
                let way = f64::from(fixed - pointer) * factor;
                pointer.saturating_add((way + 0.5_f64.copysign(way)) as i32).max(0).min(size)
            };
            self.fixed = Place { x: anchor(self.fixed.x, pointer.x, size.x), y: anchor(self.fixed.y, pointer.y, size.y) };
        }
        self.zoom = zoom;
        let shown = |fixed: i32, pointer: i32| (f64::from(pointer) * zoom - f64::from(fixed) * (zoom - 1.0)) as i32;
        Place { x: shown(self.fixed.x, pointer.x), y: shown(self.fixed.y, pointer.y) }
    }

    /// Moves on if the pointer is at an edge of the screen without a neighbour, and says how far everything moves.
    pub fn push(&mut self, at: Place, screen: &Rect<i32>, neighbours: Neighbours) -> Place {
        const THRESHOLD: i32 = 4;
        let along = |at: i32, low: i32, high: i32, below: bool, above: bool| {
            let beyond = if at < low + THRESHOLD && !below {
                at - THRESHOLD - low
            } else if at > high - THRESHOLD && !above {
                at + THRESHOLD - high
            } else {
                0
            };
            (f64::from(beyond) / self.zoom) as i32
        };
        self.movement = Place {
            x: along(at.x, screen.left, screen.right, neighbours.left, neighbours.right),
            y: along(at.y, screen.top, screen.bottom, neighbours.top, neighbours.bottom),
        };
        self.fixed = Place { x: self.fixed.x + self.movement.x, y: self.fixed.y + self.movement.y };
        Place { x: proportional(self.fixed.x, self.zoom), y: proportional(self.fixed.y, self.zoom) }
    }
}
