// SPDX-FileCopyrightText: 2008 Cédric Borgese <cedric.borgese@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_geometry::quads::Quad;
use facet_geometry::{Point, Rect};
use std::array::from_fn;
use std::ops::Add;

/// Makes both coordinates 0 if they are smaller than `least`, and not larger than `most`.
fn limited(point: Point, least: f64, most: f64) -> Point {
    let limit = |value: f64| if value.abs() < least { 0.0 } else { value.min(most).max(-most) };
    Point { x: limit(point.x), y: limit(point.y) }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// How strongly the points pull at each other.
    pub stiffness: f64,
    /// How much of the speed is left after each step.
    pub drag: f64,
    pub move_factor: f64,
    pub min_velocity: f64,
    pub max_velocity: f64,
    /// It comes to rest once speed and acceleration of all points together are below these.
    pub stop_velocity: f64,
    pub min_acceleration: f64,
    pub max_acceleration: f64,
    pub stop_acceleration: f64,
}

const SIDE: usize = 4;
type Grid<T> = [T; SIDE * SIDE];

/// A window as a sheet of cloth: a grid of points, connected by springs. The pointer holds one of them, which follows
/// the window, and all others follow that one. In between, the sheet is a Bézier surface.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Sheet {
    position: Grid<Point>,
    velocity: Grid<Point>,
    held: Grid<bool>,
    /// The sides that may move away from the window. While resizing, that's only those that have moved.
    loose: Sides,
    /// Where the window was when resizing started.
    before: Rect<f64>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Sides {
    left: bool,
    top: bool,
    right: bool,
    bottom: bool,
}

/// The points around one, itself not included. With `diagonal`, those at its corners are part of them.
fn around(index: usize, diagonal: bool) -> impl Iterator<Item = (usize, Point)> {
    let (column, row) = (index % SIDE, index / SIDE);
    let near = |place: usize| place.saturating_sub(1)..(place + 2).min(SIDE);
    near(row).flat_map(move |other_row| near(column).map(move |other_column| (other_column, other_row))).filter_map(move |(x, y)| {
        let steps = Point { x: x as f64 - column as f64, y: y as f64 - row as f64 };
        let distance = steps.x.abs() + steps.y.abs();
        (distance == 1.0 || diagonal && distance == 2.0).then_some((y * SIDE + x, steps))
    })
}

/// Half of each point stays, and the other half is the average of those around it.
fn smooth(points: &Grid<Point>) -> Grid<Point> {
    from_fn(|i| {
        let (sum, count) = around(i, true).fold((Point::default(), 0.0), |(sum, count), (other, _)| (sum + points[other], count + 1.0));
        (sum + points[i] * count) * (0.5 / count)
    })
}

/// How far apart the points are when nothing pulls.
fn spacing(window: Rect<f64>) -> Point {
    Point { x: (window.right - window.left) / (SIDE - 1) as f64, y: (window.bottom - window.top) / (SIDE - 1) as f64 }
}

/// Where the points are when nothing pulls.
fn resting(window: Rect<f64>) -> Grid<Point> {
    let gap = spacing(window);
    from_fn(|i| Point { x: window.left + gap.x * (i % SIDE) as f64, y: window.top + gap.y * (i / SIDE) as f64 })
}

impl Sheet {
    pub fn new(window: Rect<f64>) -> Sheet {
        let loose = Sides { left: true, top: true, right: true, bottom: true };
        Sheet { position: resting(window), velocity: Default::default(), held: Default::default(), loose, before: window }
    }

    /// The pointer takes hold of the window, to move or to resize it.
    pub fn grab(&mut self, pointer: Point, window: Rect<f64>, resizing: bool) {
        let gap = spacing(window);
        // The pointer can be outside, because borders reach further than the window.
        let nearest = |distance: f64, gap: f64| ((distance / gap).round().max(0.0) as usize).min(SIDE - 1);
        self.held[nearest(pointer.y - window.top, gap.y) * SIDE + nearest(pointer.x - window.left, gap.x)] = true;
        let loose = !resizing;
        self.loose = Sides { left: loose, top: loose, right: loose, bottom: loose };
        self.before = window;
    }

    /// The window has been moved or resized to there.
    pub fn follow(&mut self, window: Rect<f64>) {
        self.loose.left |= window.left != self.before.left;
        self.loose.top |= window.top != self.before.top;
        self.loose.right |= window.right != self.before.right;
        self.loose.bottom |= window.bottom != self.before.bottom;
    }

    /// Moves everything on by so many milliseconds. Returns false once it has come to rest.
    pub fn step(&mut self, window: Rect<f64>, milliseconds: f64, settings: &Settings) -> bool {
        let (gap, resting) = (spacing(window), resting(window));
        let pull = from_fn(|i| {
            if self.held[i] {
                return (resting[i] - self.position[i]) * settings.stiffness;
            }
            let springs = around(i, false).map(|(other, steps)| self.position[other] - self.position[i] - Point { x: gap.x * steps.x, y: gap.y * steps.y });
            let (sum, count) = springs.fold((Point::default(), 0.0), |(sum, count), spring| (sum + spring, count + 1.0));
            sum * (settings.stiffness / count)
        });
        let pull = smooth(&pull).map(|pull| limited(pull, settings.min_acceleration, settings.max_acceleration));
        let velocity = from_fn(|i| pull[i] * milliseconds + self.velocity[i] * settings.drag);
        self.velocity = smooth(&velocity).map(|velocity| limited(velocity, settings.min_velocity, settings.max_velocity));
        for (i, position) in self.position.iter_mut().enumerate() {
            *position = *position + self.velocity[i] * (milliseconds * settings.move_factor);
            // A side that isn't loose holds everything except for the opposite one.
            let (column, row) = (i % SIDE, i / SIDE);
            if !self.loose.left && column < SIDE - 1 || !self.loose.right && column > 0 {
                position.x = resting[i].x;
            }
            if !self.loose.top && row < SIDE - 1 || !self.loose.bottom && row > 0 {
                position.y = resting[i].y;
            }
        }
        let total = |points: &Grid<Point>| points.iter().map(|point| point.x.abs() + point.y.abs()).sum::<f64>();
        total(&pull) >= settings.stop_acceleration || total(&self.velocity) >= settings.stop_velocity
    }

    /// Where a point of the window is now, from (0, 0) at the top left to (1, 1) at the bottom right.
    pub fn place(&self, x: f64, y: f64) -> Point {
        let weights = |t: f64| {
            let u = 1.0 - t;
            [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t]
        };
        let (across, down) = (weights(x), weights(y));
        let parts = self.position.iter().enumerate().map(|(i, &point)| point * (across[i % SIDE] * down[i / SIDE]));
        parts.fold(Point::default(), Point::add)
    }

    /// Bends parts of the window. Their coordinates start at its top left. Returns the area that they and the window cover.
    pub fn bend(&self, window: Rect<f64>, quads: &mut [Quad]) -> Rect<f64> {
        let (width, height) = (window.right - window.left, window.bottom - window.top);
        let mut area = Rect::new(0.0, 0.0, width, height);
        if area.is_empty() {
            return area;
        }
        for corner in quads.iter_mut().flat_map(|quad| &mut quad.0) {
            let place = self.place(corner.x / width, corner.y / height);
            (corner.x, corner.y) = (place.x - window.left, place.y - window.top);
            area = Rect::new(area.left.min(corner.x), area.top.min(corner.y), area.right.max(corner.x), area.bottom.max(corner.y));
        }
        area
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use facet_geometry::quads::Vertex;

    const WINDOW: Rect<f64> = Rect { left: 100.0, top: 50.0, right: 700.0, bottom: 450.0 };
    const SETTINGS: Settings = Settings {
        stiffness: 0.15,
        drag: 0.8,
        move_factor: 0.1,
        min_velocity: 0.0,
        max_velocity: 1000.0,
        stop_velocity: 0.5,
        min_acceleration: 0.0,
        max_acceleration: 1000.0,
        stop_acceleration: 0.5,
    };
    fn moved(rect: Rect<f64>, x: f64) -> Rect<f64> { Rect { left: rect.left + x, right: rect.right + x, ..rect } }
    fn close(a: Point, b: Point, distance: f64) -> bool { (a.x - b.x).abs() < distance && (a.y - b.y).abs() < distance }

    #[test]
    fn nothing_pulls() {
        let mut sheet = Sheet::new(WINDOW);
        assert!(!sheet.step(WINDOW, 10.0, &SETTINGS));
        for (x, y) in [(0.0, 0.0), (0.5, 0.5), (0.2, 0.9), (1.0, 1.0)] {
            assert!(close(sheet.place(x, y), Point { x: 100.0 + 600.0 * x, y: 50.0 + 400.0 * y }, 1e-9));
        }
        let corner = Vertex { x: 600.0, y: 400.0, u: 1.0, v: 1.0 };
        let mut quads = [Quad([corner; 4])];
        assert_eq!(sheet.bend(WINDOW, &mut quads).left, 0.0);
        assert!((quads[0].0[2].x - 600.0).abs() < 1e-9 && quads[0].0[2].u == 1.0);
    }

    #[test]
    fn moving_a_window() {
        let mut sheet = Sheet::new(WINDOW);
        sheet.grab(Point { x: 110.0, y: 45.0 }, WINDOW, false);
        assert_eq!(sheet.held.iter().position(|&held| held), Some(0));
        let there = moved(WINDOW, 300.0);
        sheet.follow(there);
        assert!(sheet.step(there, 10.0, &SETTINGS));
        // The corner in the hand goes first, and the opposite one lags behind.
        for _ in 0..10 {
            sheet.step(there, 10.0, &SETTINGS);
        }
        assert!(sheet.position[0].x - 100.0 > sheet.position[15].x - 700.0 + 20.0);
        let steps = (0..2000).take_while(|_| sheet.step(there, 10.0, &SETTINGS)).count();
        assert!(steps > 20 && steps < 1000, "{steps}");
        assert!(sheet.position.iter().zip(resting(there)).all(|(&point, rest)| close(point, rest, 2.0)));
    }

    #[test]
    fn resizing_only_moves_that_side() {
        let mut sheet = Sheet::new(WINDOW);
        sheet.grab(Point { x: 703.0, y: 250.0 }, WINDOW, true);
        let wider = Rect { right: 900.0, ..WINDOW };
        sheet.follow(wider);
        assert!(sheet.step(wider, 10.0, &SETTINGS));
        let rest = resting(wider);
        assert!((0..16).all(|i| sheet.position[i].y == rest[i].y));
        assert!((0..16).all(|i| (sheet.position[i].x == rest[i].x) == (i % SIDE < 3)));
    }

    #[test]
    fn a_window_without_a_size() {
        let nothing = Rect { right: 100.0, ..WINDOW };
        let mut sheet = Sheet::new(nothing);
        sheet.grab(Point { x: 100.0, y: 60.0 }, nothing, false);
        assert!(!sheet.step(nothing, 10.0, &SETTINGS));
        assert_eq!(sheet.bend(nothing, &mut [Quad::default()]), Rect::new(0.0, 0.0, 0.0, 400.0));
    }
}
