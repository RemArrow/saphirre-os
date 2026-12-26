// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::drag::{max, min};
use facet_geometry::{Point, Rect};

/// One dimension of a rectangle. Moving it puts one end exactly where it should be, and the other one goes along.
/// Moving both by the same distance instead would leave gaps that are too small to see but not 0.
#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub(crate) from: f64,
    pub(crate) to: f64,
}

impl Span {
    pub(crate) fn length(self) -> f64 { self.to - self.from }
    pub(crate) fn center(self) -> f64 { self.from + self.length() / 2.0 }
    pub(crate) fn starting_at(self, from: f64) -> Span { Span { from, to: self.to + (from - self.from) } }
    fn ending_at(self, to: f64) -> Span { Span { from: self.from + (to - self.to), to } }

    fn kept_inside(self, area: Span) -> Span {
        let kept = if self.to > area.to && self.length() <= area.length() { self.ending_at(area.to) } else { self };
        if kept.from < area.from { kept.starting_at(area.from) } else { kept }
    }

    fn kept_reachable(self, screen: Span) -> Span {
        let visible = self.length().min(screen.length() / 4.0);
        if self.from > screen.to {
            self.starting_at(screen.to - visible)
        } else if self.to < screen.from {
            self.ending_at(screen.from + visible)
        } else {
            self
        }
    }

    fn carried_over(self, old: Span, new: Span) -> Span {
        let away = if old.length() == 0.0 { 0.0 } else { (self.center() - old.center()) * new.length() / old.length() };
        self.starting_at(away + new.center() - self.length() / 2.0)
    }
}

pub(crate) fn spans(rect: &Rect<f64>) -> [Span; 2] { [Span { from: rect.left, to: rect.right }, Span { from: rect.top, to: rect.bottom }] }
pub(crate) fn rect([across, down]: [Span; 2]) -> Rect<f64> { Rect::new(across.from, down.from, across.to, down.to) }

/// Moves a window into an area. If it is too large, the top left is what stays visible.
pub fn keep_inside(window: &Rect<f64>, area: &Rect<f64>) -> Rect<f64> {
    let ([x, y], area) = (spans(window), spans(area));
    rect([x.kept_inside(area[0]), y.kept_inside(area[1])])
}

/// The area that a window of this size may use if it is enough to see 100 pixels of it.
pub fn partly_visible(area: &Rect<f64>, width: f64, height: f64) -> Rect<f64> {
    // Added up from left to right, as KWin does, so that not even the last digit differs
    Rect::new(
        min(area.left - width + 100.0, area.left),
        min(area.top - height + 100.0, area.top),
        max(area.right + width - 100.0, area.right),
        max(area.bottom + height - 100.0, area.bottom),
    )
}

/// Brings back a window that is entirely off the screen, by as much as a quarter of the screen. Others stay where they are.
pub fn keep_reachable(window: &Rect<f64>, screen: &Rect<f64>) -> Rect<f64> {
    let ([x, y], screen) = (spans(window), spans(screen));
    rect([x.kept_reachable(screen[0]), y.kept_reachable(screen[1])])
}

/// Moves a window to another area, where it is as far from the center in proportion. If it was near the middle of the
/// right edge, for example, it still is.
pub fn carry_over(window: &Rect<f64>, old: &Rect<f64>, new: &Rect<f64>) -> Rect<f64> {
    let ([x, y], old, new) = (spans(window), spans(old), spans(new));
    rect([x.carried_over(old[0], new[0]), y.carried_over(old[1], new[1])])
}

/// Where a window goes while the on-screen keyboard is there: right above it, and only as high as there is room.
pub fn above_keyboard(window: &Rect<f64>, keyboard: &Rect<f64>, area: &Rect<f64>) -> Rect<f64> {
    let [x, y] = spans(window);
    let low = Span { from: y.from, to: y.from + min(y.length(), keyboard.top - area.top) };
    rect([x, low.starting_at(max(keyboard.top - low.length(), area.top))]).intersected(area)
}

/// The closest place on a screen. The last pixel of a screen starts one before its edge.
pub fn confine(place: Point, screen: &Rect<f64>) -> Point {
    Point { x: place.x.min(screen.right - 1.0).max(screen.left), y: place.y.min(screen.bottom - 1.0).max(screen.top) }
}

/// Whether there is a corner of the screen this close, going only across and down.
pub fn near_corner(place: Point, screen: &Rect<f64>, distance: f64) -> bool {
    let to_edge = |place: f64, start: f64, end: f64| (place - start).abs().min((place - end).abs());
    to_edge(place.x, screen.left, screen.right) + to_edge(place.y, screen.top, screen.bottom) <= distance
}

/// Holds the pointer at the edge of a screen until someone pushes hard enough to get to the next one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Barrier {
    /// How far the pointer would be past the edge.
    pushed: Point,
    /// Barriers of different kinds don't add up. The numbers mean nothing here.
    kind: i32,
}

impl Barrier {
    pub fn release(&mut self) { self.pushed = Point::default(); }

    /// Where the pointer ends up if it is `held` at the edge on its way to `target`. A barrier of `strength` pixels takes
    /// ten seconds to forget everything.
    pub fn push(&mut self, target: Point, held: Point, kind: i32, strength: f64, seconds: f64) -> Point {
        if self.kind != kind {
            *self = Barrier { pushed: Point::default(), kind };
        }
        let shortened = |way: Point, by: f64| {
            let length = way.length();
            if length <= by { Point::default() } else { way * (1.0 - by / length) }
        };
        self.pushed = shortened(self.pushed + target - held, strength / 10.0 * seconds.max(0.0));
        if self.pushed.length() <= strength {
            return held;
        }
        let past = shortened(self.pushed, strength);
        self.release();
        held + past
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect<f64> = Rect { left: 0.0, top: 0.0, right: 1000.0, bottom: 800.0 };
    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect<f64> { Rect::new(x, y, x + width, y + height) }
    fn center(rect: &Rect<f64>) -> Point { point(spans(rect)[0].center(), spans(rect)[1].center()) }
    fn point(x: f64, y: f64) -> Point { Point { x, y } }

    #[test]
    fn staying_inside() {
        assert_eq!(keep_inside(&rect(900.0, -20.0, 300.0, 200.0), &SCREEN), rect(700.0, 0.0, 300.0, 200.0));
        assert_eq!(keep_inside(&rect(10.0, 10.0, 300.0, 200.0), &SCREEN), rect(10.0, 10.0, 300.0, 200.0));
        assert_eq!(keep_inside(&rect(-50.0, 700.0, 1200.0, 200.0), &SCREEN), rect(0.0, 600.0, 1200.0, 200.0));
        let partly = partly_visible(&SCREEN, 300.0, 50.0);
        assert_eq!(partly, Rect::new(-200.0, 0.0, 1200.0, 800.0));
        assert_eq!(keep_inside(&rect(950.0, 10.0, 300.0, 50.0), &partly), rect(900.0, 10.0, 300.0, 50.0));
    }

    #[test]
    fn coming_back() {
        assert_eq!(keep_reachable(&rect(1200.0, 100.0, 300.0, 200.0), &SCREEN), rect(750.0, 100.0, 300.0, 200.0));
        assert_eq!(keep_reachable(&rect(990.0, -900.0, 300.0, 100.0), &SCREEN), rect(990.0, 0.0, 300.0, 100.0));
    }

    #[test]
    fn another_screen() {
        // In the middle of the right edge.
        let there = carry_over(&rect(800.0, 300.0, 200.0, 200.0), &SCREEN, &rect(1000.0, 0.0, 2000.0, 1600.0));
        assert_eq!(center(&there), point(2800.0, 800.0));
        assert_eq!((there.right - there.left, there.bottom - there.top), (200.0, 200.0));
        assert_eq!(center(&carry_over(&SCREEN, &Rect::default(), &SCREEN)), point(500.0, 400.0));
    }

    #[test]
    fn making_room_for_the_keyboard() {
        let keyboard = rect(0.0, 500.0, 1000.0, 300.0);
        assert_eq!(above_keyboard(&rect(100.0, 550.0, 300.0, 200.0), &keyboard, &SCREEN), rect(100.0, 300.0, 300.0, 200.0));
        assert_eq!(above_keyboard(&rect(100.0, 100.0, 300.0, 700.0), &keyboard, &SCREEN), rect(100.0, 0.0, 300.0, 500.0));
        // A keyboard at the top leaves no room at all.
        assert!(above_keyboard(&rect(100.0, 100.0, 300.0, 700.0), &rect(0.0, 0.0, 1000.0, 300.0), &SCREEN).is_empty());
    }

    #[test]
    fn pushing_through_a_barrier() {
        let held = confine(point(1030.0, 400.0), &SCREEN);
        assert_eq!(held, point(999.0, 400.0));
        let mut barrier = Barrier::default();
        assert_eq!(barrier.push(point(1029.0, 400.0), held, 1, 100.0, 0.0), held);
        assert_eq!(barrier.push(point(1059.0, 400.0), held, 1, 100.0, 0.0), held);
        // Together that's 110, so 10 are left.
        let through = barrier.push(point(1019.0, 400.0), held, 1, 100.0, 0.0);
        assert!((through.x - 1009.0).abs() < 1e-9 && through.y == 400.0);
        assert_eq!(barrier.pushed, Point::default());
        // It forgets what has been too long ago, and what was at another kind of barrier.
        barrier.push(point(1089.0, 400.0), held, 1, 100.0, 0.0);
        barrier.push(held, held, 1, 100.0, 5.0);
        assert!((barrier.pushed.x - 40.0).abs() < 1e-9);
        // Devices don't always agree on the time.
        barrier.push(held, held, 1, 100.0, -5.0);
        assert!((barrier.pushed.x - 40.0).abs() < 1e-9);
        barrier.push(held, held, 2, 100.0, 0.0);
        assert_eq!(barrier.pushed, Point::default());
    }

    #[test]
    fn corners() {
        assert!(near_corner(point(995.0, 8.0), &SCREEN, 15.0));
        assert!(!near_corner(point(990.0, 8.0), &SCREEN, 15.0));
        assert_eq!(confine(point(5.0, 5.0), &Rect::default()), Point::default());
    }
}
