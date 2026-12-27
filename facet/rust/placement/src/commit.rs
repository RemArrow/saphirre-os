// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a window is after its program has drawn it in a new size.
use crate::Gravity;
use crate::snap::Edge;
use facet_geometry::Rect;

impl Gravity {
    /// Moves a window so that the edges that nobody pulls are where they are in `bounds`. Without such edges, the centers meet.
    pub fn apply(self, window: &Rect<f64>, bounds: &Rect<f64>) -> Rect<f64> {
        let axis = |start: f64, end: f64, from: f64, to: f64, pulled| match pulled {
            Some(Edge::Start) => (start + (to - end), to),
            Some(Edge::End) => (from, end + (from - start)),
            None => {
                let new = from + (to - from) / 2.0 - (end - start) / 2.0;
                (new, end + (new - start))
            }
        };
        let [sideways, vertical] = self.edges();
        let (left, right) = axis(window.left, window.right, bounds.left, bounds.right, sideways);
        let (top, bottom) = axis(window.top, window.bottom, bounds.top, bounds.bottom, vertical);
        Rect { left, top, right, bottom }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Commit {
    /// Where the window is, in its new size.
    pub frame: Rect<f64>,
    /// Where it was before.
    pub before: Rect<f64>,
    /// Where we wanted it, if this answers a wish of ours.
    pub wanted: Rect<f64>,
    pub answers: bool,
    pub fullscreen: bool,
    pub moving: bool,
    /// The window itself has a new size or place in its picture.
    pub resized: bool,
    pub wanted_gravity: Gravity,
    pub own_gravity: Gravity,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// The window is there.
    Stay,
    /// It hangs on the pointer.
    Follow,
    /// It must not get lost behind the edge of the screen.
    Confine,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Committed {
    pub frame: Rect<f64>,
    pub then: Then,
}

impl Commit {
    pub fn place(&self) -> Committed {
        let Commit { frame, wanted, .. } = *self;
        match () {
            _ if self.fullscreen && self.answers => {
                let (x, y) = (wanted.left - frame.left, wanted.top - frame.top);
                Committed { frame: Rect { left: wanted.left, top: wanted.top, right: frame.right + x, bottom: frame.bottom + y }, then: Then::Stay }
            }
            _ if self.fullscreen => Committed { frame, then: Then::Stay },
            _ if self.moving => Committed { frame, then: Then::Follow },
            _ if self.answers => Committed { frame: self.wanted_gravity.apply(&frame, &wanted), then: Then::Confine },
            _ if self.resized => Committed { frame: self.own_gravity.apply(&frame, &self.before), then: Then::Confine },
            _ => Committed { frame, then: Then::Stay },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect<f64> = Rect { left: 10.0, top: 20.0, right: 110.0, bottom: 70.0 };
    const BOUNDS: Rect<f64> = Rect { left: 0.0, top: 0.0, right: 200.0, bottom: 100.0 };

    #[test]
    fn edges_that_stay() {
        let place = |gravity: Gravity| {
            let new = gravity.apply(&WINDOW, &BOUNDS);
            assert_eq!((new.right - new.left, new.bottom - new.top), (100.0, 50.0));
            (new.left, new.top)
        };
        assert_eq!(place(Gravity::Center), (50.0, 25.0));
        assert_eq!(place(Gravity::TopLeft), (100.0, 50.0));
        assert_eq!(place(Gravity::BottomRight), (0.0, 0.0));
        assert_eq!(place(Gravity::Left), (100.0, 25.0));
        assert_eq!(place(Gravity::Bottom), (50.0, 0.0));
    }

    #[test]
    fn commits() {
        let quiet = Commit {
            frame: WINDOW, before: BOUNDS, wanted: BOUNDS, answers: false, fullscreen: false, moving: false, resized: false,
            wanted_gravity: Gravity::BottomRight, own_gravity: Gravity::Center,
        };
        let place = |commit: Commit| {
            let done = commit.place();
            (done.frame.left, done.frame.top, done.then)
        };
        assert_eq!(place(quiet), (10.0, 20.0, Then::Stay));
        assert_eq!(place(Commit { resized: true, ..quiet }), (50.0, 25.0, Then::Confine));
        assert_eq!(place(Commit { resized: true, answers: true, ..quiet }), (0.0, 0.0, Then::Confine));
        assert_eq!(place(Commit { moving: true, answers: true, ..quiet }), (10.0, 20.0, Then::Follow));
        assert_eq!(place(Commit { fullscreen: true, moving: true, answers: true, ..quiet }), (0.0, 0.0, Then::Stay));
        assert_eq!(place(Commit { fullscreen: true, moving: true, ..quiet }), (10.0, 20.0, Then::Stay));
    }
}
