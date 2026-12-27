// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_geometry::Point;

/// Three fingers that land on a touchscreen together belong to the compositor, and the window below them gets nothing.
#[derive(Clone, Debug, Default)]
pub struct Swipe {
    fingers: Vec<(i32, Point)>,
    /// When the last one landed, in microseconds.
    landed: i64,
    taken: bool,
    /// Until all fingers are gone, this can't become a swipe, or the one it was is over.
    over: bool,
}

/// The screen that a finger is on, in millimeters and in logical pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub real_width: i32,
    pub real_height: i32,
    pub width: i32,
    pub height: i32,
}

impl Screen {
    fn millimeters(&self, way: Point) -> Point {
        let scale = |real: i32, size: i32| f64::from(real as f32 / size as f32);
        Point { x: scale(self.real_width, self.width) * way.x, y: scale(self.real_height, self.height) * way.y }
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The finger is none of our business.
    Pass,
    /// It is, but it does nothing.
    Take,
    Start,
    Move,
    End,
    Cancel,
}

/// Fingers that land later than this, in microseconds, or further from all others than this, in millimeters, don't
/// belong together.
const TOGETHER: i64 = 250_000;
const NEAR: f64 = 50.0;

impl Swipe {
    pub fn taken(&self) -> bool { self.taken }

    pub fn fingers(&self) -> usize { self.fingers.len() }

    /// The place of a finger, which is new if nobody knows it yet.
    fn finger(&mut self, id: i32) -> &mut Point {
        let i = self.fingers.iter().position(|finger| finger.0 == id).unwrap_or_else(|| {
            self.fingers.push((id, Point::default()));
            self.fingers.len() - 1
        });
        &mut self.fingers[i].1
    }

    pub fn down(&mut self, id: i32, at: Point, time: i64, screen: Screen) -> Step {
        if self.taken {
            self.over = true;
            return Step::Cancel;
        }
        if !self.fingers.is_empty() {
            // Some screens don't say how large they are
            let known = screen.real_width >= 0 && screen.real_height >= 0;
            let screen = if known { screen } else { Screen { real_width: 190, real_height: 100, ..screen } };
            let near = |&(_, other): &(i32, Point)| {
                let way = screen.millimeters(at - other);
                way.x.abs() + way.y.abs() < NEAR
            };
            let late = time - self.landed > TOGETHER;
            if !late {
                self.landed = time;
            }
            if late || !self.fingers.iter().any(near) {
                self.over = true;
                return Step::Pass;
            }
        }
        self.landed = time;
        *self.finger(id) = at;
        self.taken = self.fingers.len() >= 3 && !self.over;
        if self.taken { Step::Start } else { Step::Pass }
    }

    /// How far all fingers together have moved, if it is a [`Step::Move`].
    pub fn motion(&mut self, id: i32, at: Point, screen: Screen) -> (Step, Point) {
        if !self.taken || self.over {
            return (if self.taken { Step::Take } else { Step::Pass }, Point::default());
        }
        let from = std::mem::replace(self.finger(id), at);
        let way = screen.millimeters(at - from);
        let count = self.fingers.len() as f64;
        (Step::Move, Point { x: way.x * 5.0 / count, y: way.y * 5.0 / count })
    }

    pub fn up(&mut self, id: i32) -> Step {
        self.fingers.retain(|finger| finger.0 != id);
        let step = match (self.taken, self.over) {
            (false, _) => Step::Pass,
            (true, true) => Step::Take,
            (true, false) => Step::End,
        };
        self.over |= self.taken;
        self.taken &= !self.fingers.is_empty();
        self.over &= !self.fingers.is_empty();
        step
    }

    /// Forgets everything, and says whether there was a swipe.
    pub fn cancel(&mut self) -> bool { std::mem::take(self).taken }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Screen = Screen { real_width: 300, real_height: 200, width: 1200, height: 800 };
    fn at(x: f64, y: f64) -> Point { Point { x, y } }
    fn landed(times: [i64; 3], places: [Point; 3], screen: Screen) -> (Swipe, [Step; 3]) {
        let mut swipe = Swipe::default();
        let steps = [0, 1, 2].map(|i| swipe.down(i as i32, places[i], times[i], screen));
        (swipe, steps)
    }
    const NEAR: [Point; 3] = [Point { x: 100.0, y: 100.0 }, Point { x: 200.0, y: 100.0 }, Point { x: 300.0, y: 100.0 }];

    #[test]
    fn three_together() {
        let (mut swipe, steps) = landed([0, 200_000, 400_000], NEAR, SCREEN);
        assert_eq!(steps, [Step::Pass, Step::Pass, Step::Start]);
        // 24 pixels are 6 millimeters. Each finger counts for a third of that, five times
        assert_eq!(swipe.motion(1, at(224.0, 100.0), SCREEN), (Step::Move, at(10.0, 0.0)));
        assert_eq!(swipe.up(0), Step::End);
        assert_eq!(swipe.motion(1, at(0.0, 0.0), SCREEN).0, Step::Take);
        assert_eq!([swipe.up(1), swipe.up(2)], [Step::Take; 2]);
        assert!(!swipe.taken());
        assert_eq!(swipe.up(2), Step::Pass);
    }

    #[test]
    fn too_late_or_too_far() {
        let (mut swipe, steps) = landed([0, 1, 250_002], NEAR, SCREEN);
        assert_eq!(steps, [Step::Pass; 3]);
        // Another finger can't save it
        assert_eq!(swipe.down(3, NEAR[2], 250_003, SCREEN), Step::Pass);
        assert_eq!(swipe.motion(1, at(0.0, 0.0), SCREEN).0, Step::Pass);
        assert_eq!([0, 1, 3].map(|id| swipe.up(id)), [Step::Pass; 3]);
        assert_eq!(landed([0, 1, 2], [NEAR[0], NEAR[1], at(500.0, 100.0)], SCREEN).1, [Step::Pass; 3]);
        // Screens without a size count as 190 mm wide, and those of 0 mm are never far
        let far = [NEAR[0], NEAR[1], at(600.0, 100.0)];
        assert_eq!(landed([0, 1, 2], far, Screen { real_width: -1, ..SCREEN }).1[2], Step::Pass);
        assert_eq!(landed([0, 1, 2], far, Screen { real_width: 0, ..SCREEN }).1[2], Step::Start);
        // Nothing is near on a screen without pixels
        assert_eq!(landed([0, 1, 2], NEAR, Screen { real_width: 0, width: 0, ..SCREEN }).1[2], Step::Pass);
    }

    #[test]
    fn a_fourth_finger() {
        let (mut swipe, _) = landed([0, 1, 2], NEAR, SCREEN);
        assert_eq!(swipe.down(3, NEAR[0], 3, SCREEN), Step::Cancel);
        assert_eq!(swipe.down(4, NEAR[0], 3, SCREEN), Step::Cancel);
        assert_eq!(swipe.up(3), Step::Take);
        assert_eq!(swipe.fingers(), 3);
        assert!(swipe.cancel());
        assert!(!swipe.cancel());
    }
}
