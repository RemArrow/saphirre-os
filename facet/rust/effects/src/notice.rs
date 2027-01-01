// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notifications that slide out of the picture, into it, and out of each other's way.
use crate::slideback::same;
use crate::spring::Pulled;
use facet_geometry::{Point, Rect};

/// Something else at the edge of the screen.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub area: Rect<f64>,
    /// Another notification otherwise.
    pub panel: bool,
}

/// How far a notification slides to disappear, or where it comes from: out of the screen, or below the next panel.
pub fn way_out(notice: &Rect<f64>, screen: &Rect<f64>, obstacles: &[Obstacle]) -> Point {
    let middle = |r: &Rect<f64>| (r.left + (r.right - r.left) / 2.0, r.top + (r.bottom - r.top) / 2.0);
    let ((x, y), (screen_x, screen_y)) = (middle(notice), middle(screen));
    let vertical = notice.left < screen_x && screen_x < notice.right;
    let back = if vertical { y < screen_y } else { x < screen_x };

    // With numbers that grow in the direction it goes.
    let along = |r: &Rect<f64>| {
        let (start, end) = if vertical { (r.top, r.bottom) } else { (r.left, r.right) };
        if back { (-end, -start) } else { (start, end) }
    };
    let across = |r: &Rect<f64>| if vertical { (r.left, r.right) } else { (r.top, r.bottom) };
    let ((start, end), (_, border), (side, other)) = (along(notice), along(screen), across(notice));
    let size = end - start;
    // Only as far as the notification is large.
    let reach = border.min(end + size);
    let near = |area: &Rect<f64>| {
        let ((from, to), (first, last)) = (along(area), across(area));
        !area.is_empty() && from < reach && end < to && first < other && side < last && end < reach
    };
    let mut panel = None::<f64>;
    // To the side, it also goes behind other notifications.
    for obstacle in obstacles.iter().filter(|obstacle| (obstacle.panel || vertical) && near(&obstacle.area)) {
        if !obstacle.panel {
            return Point { x: 0.0, y: 0.0 };
        }
        let distance = along(&obstacle.area).0 - end;
        panel = Some(panel.map_or(distance, |nearest| nearest.min(distance)));
    }
    let far = if vertical { border - end >= size } else { border - end >= 0.5 * size };
    let way = panel.unwrap_or(if !far { size } else if vertical { 0.0 } else { 0.5 * size });
    let way = if back { -way } else { way };
    if vertical { Point { x: 0.0, y: way } } else { Point { x: way, y: 0.0 } }
}

/// How slowly everything moves, or 0 if nothing does: springs that are too hard never come to rest, and neither do those without
/// any strength, which an endlessly slow one would have.
pub fn pace(factor: f64) -> f64 { if factor >= 0.25 && factor.is_finite() { factor } else { 0.0 } }

/// Whether one that is somewhere else now slides there. If it also got another size, it only does so if it was moving already,
/// because it would jump then.
pub fn makes_way(old: &Rect<f64>, now: &Rect<f64>, moves: bool) -> bool {
    let place = |area: &Rect<f64>| Point { x: area.left, y: area.top };
    let size = |area: &Rect<f64>| Point { x: area.right - area.left, y: area.bottom - area.top };
    !same(place(now), place(old)) && (moves || same(size(now), size(old)))
}

/// A notification on its way in, out or to another place, or on two of these at once
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Notice {
    is_sliding: bool,
    makes_way: bool,
    /// Where it slides in from and out to, seen from its place
    away: Point,
    opacity: Pulled,
    slide: [Pulled; 2],
    way: [Pulled; 2],
}

/// How it looks at the moment. It's moved by both.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub slide: Point,
    pub way: Point,
    pub opacity: f64,
}

/// An opacity is a lot smaller than pixels are.
const NEARLY: f64 = 0.01;

fn springs(from: Point, to: Point, pace: f64) -> [Pulled; 2] {
    [(from.x, to.x), (from.y, to.y)].map(|(from, to)| {
        let mut spring = Pulled::new(900.0 / pace, 1.0);
        spring.pull(from, to);
        spring
    })
}

/// It's harder than the others, so that this is over just before a notification has slid away.
fn fade(from: f64, to: f64, pace: f64) -> Pulled {
    let mut spring = Pulled::new(2000.0 / pace, 1.0);
    spring.pull(from, to);
    spring
}

fn aim(springs: &mut [Pulled; 2], to: Point) {
    springs[0].aim(to.x);
    springs[1].aim(to.y);
}

fn position(springs: &[Pulled; 2]) -> Point { Point { x: springs[0].position(), y: springs[1].position() } }
fn end(springs: &[Pulled; 2]) -> Point { Point { x: springs[0].anchor(), y: springs[1].anchor() } }

impl Default for Notice {
    fn default() -> Notice {
        let rests = springs(Point::default(), Point::default(), 1.0);
        Notice { is_sliding: false, makes_way: false, away: Point::default(), opacity: fade(1.0, 1.0, 1.0), slide: rests, way: rests }
    }
}

impl Notice {
    pub fn appear(&mut self, away: Point, pace: f64) {
        (self.is_sliding, self.away) = (true, away);
        (self.slide, self.opacity) = (springs(away, Point::default(), pace), fade(0.0, 1.0, pace));
    }

    /// One that slid in goes back the same way.
    pub fn leave(&mut self, away: Point, pace: f64) {
        if self.is_sliding {
            self.opacity.aim(0.0);
            aim(&mut self.slide, self.away);
        } else {
            (self.is_sliding, self.away) = (true, away);
            (self.slide, self.opacity) = (springs(Point::default(), away, pace), fade(1.0, 0.0, pace));
        }
    }

    /// One that is on such a way already only gets another end of it.
    pub fn make_way(&mut self, from: Point, to: Point, pace: f64) {
        if self.makes_way {
            aim(&mut self.way, to);
        } else {
            (self.makes_way, self.way) = (true, springs(from, to, pace));
        }
    }

    /// Each has its own time, because they don't begin together.
    pub fn advance(&mut self, slide: i64, way: i64) {
        if self.is_sliding {
            self.slide.iter_mut().for_each(|spring| spring.advance(slide));
            self.opacity.advance_until(NEARLY, slide);
        }
        if self.makes_way {
            self.way.iter_mut().for_each(|spring| spring.advance(way));
        }
    }

    pub fn is_finished(&self) -> bool {
        let rest = |springs: &[Pulled; 2]| !springs.iter().any(Pulled::is_moving);
        (!self.is_sliding || rest(&self.slide) && !self.opacity.is_off_by(NEARLY)) && (!self.makes_way || rest(&self.way))
    }

    pub fn shown(&self, place: Point) -> Shown {
        Shown {
            slide: if self.is_sliding { position(&self.slide) } else { Point::default() },
            way: if self.makes_way { position(&self.way) - place } else { Point::default() },
            opacity: if self.is_sliding { self.opacity.position() } else { 1.0 },
        }
    }

    /// What has to be painted again: where it is now and where it ends. `area` is what the window covers at its place.
    pub fn damage(&self, area: &Rect<f64>, place: Point, screen: &Rect<f64>) -> Rect<f64> {
        let both = |area: &Rect<f64>, springs: &[Pulled; 2]| {
            let (now, then) = (position(springs), end(springs));
            area.translated(now.x, now.y).united(&area.translated(then.x, then.y))
        };
        if !self.makes_way {
            return if self.is_sliding { both(area, &self.slide).intersected(screen) } else { Rect::default() };
        }
        let area = area.translated(-place.x, -place.y);
        if !self.is_sliding {
            return both(&area, &self.way);
        }
        // It's moved by both at once, and each of them is anywhere between here and its end.
        [position(&self.way), end(&self.way)].iter()
            .fold(Rect::default(), |all: Rect<f64>, way| all.united(&both(&area.translated(way.x, way.y), &self.slide)))
            .intersected(screen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(x: f64, y: f64) -> Point { Point { x, y } }
    const AREA: Rect<f64> = Rect { left: 100.0, top: 10.0, right: 300.0, bottom: 60.0 };
    const SCREEN: Rect<f64> = Rect { left: 0.0, top: 0.0, right: 320.0, bottom: 200.0 };

    fn run(notice: &mut Notice) -> i32 {
        (1..500).find(|_| {
            notice.advance(16, 16);
            notice.is_finished()
        }).unwrap()
    }

    #[test]
    fn it_slides_in_and_back() {
        let mut notice = Notice::default();
        assert_eq!((notice.is_finished(), notice.shown(at(5.0, 5.0))), (true, Shown { slide: at(0.0, 0.0), way: at(0.0, 0.0), opacity: 1.0 }));
        notice.appear(at(50.0, 0.0), 1.0);
        assert_eq!(notice.shown(at(0.0, 0.0)), Shown { slide: at(50.0, 0.0), way: at(0.0, 0.0), opacity: 0.0 });
        assert_eq!(notice.damage(&AREA, at(100.0, 10.0), &SCREEN), Rect::new(100.0, 10.0, 320.0, 60.0));
        notice.advance(100, 0);
        let half = notice.shown(at(0.0, 0.0));
        notice.leave(at(-1.0, -1.0), 1.0);
        assert_eq!(notice.shown(at(0.0, 0.0)), half);
        run(&mut notice);
        assert!((notice.shown(at(0.0, 0.0)).slide.x - 50.0).abs() <= 1.0);
    }

    #[test]
    fn it_makes_way_while_it_slides() {
        let mut notice = Notice::default();
        notice.leave(at(0.0, -60.0), 1.0);
        notice.make_way(at(100.0, 10.0), at(100.0, 70.0), 1.0);
        assert_eq!(notice.shown(at(100.0, 70.0)), Shown { slide: at(0.0, 0.0), way: at(0.0, -60.0), opacity: 1.0 });
        notice.make_way(at(9.0, 9.0), at(100.0, 130.0), 1.0);
        assert_eq!(notice.damage(&AREA, at(100.0, 10.0), &SCREEN), Rect::new(100.0, 0.0, 300.0, 180.0));
        assert!(run(&mut notice) > 5);
    }

    #[test]
    fn all_of_it_gets_painted_again_while_both_move_it() {
        let place = at(100.0, 70.0);
        let area = AREA.translated(0.0, 60.0);
        let mut notice = Notice::default();
        notice.appear(at(0.0, 130.0), 1.0);
        notice.make_way(at(100.0, 130.0), place, 1.0);
        let screen = Rect { bottom: 1000.0, ..SCREEN };
        for _ in 0..100 {
            let damage = notice.damage(&area, place, &screen);
            notice.advance(16, 16);
            let Shown { slide, way, .. } = notice.shown(place);
            let painted = area.translated(slide.x + way.x, slide.y + way.y).intersected(&screen);
            assert!(painted.is_empty() || damage.united(&painted) == damage, "{painted:?} is not in {damage:?}");
        }
    }

    #[test]
    fn who_makes_way() {
        let moved = AREA.translated(0.0, 50.0);
        let larger = Rect { bottom: 300.0, ..moved };
        assert_eq!([(&AREA, false), (&AREA, true), (&moved, false), (&larger, false), (&larger, true)].map(|(now, moves)| makes_way(&AREA, now, moves)),
            [false, false, true, false, true]);
        assert_eq!([0.0, 0.2, 0.25, 3.0, f64::INFINITY, f64::NAN].map(pace), [0.0, 0.0, 0.25, 3.0, 0.0, 0.0]);
    }
}
