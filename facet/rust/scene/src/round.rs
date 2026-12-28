// SPDX-FileCopyrightText: 2024 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What round corners take away from the things inside of them.
use crate::paint::Area;
use facet_geometry::{Rect, View as Region};

/// How round the corners are, clockwise from the top left.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Round(pub [f64; 4]);

impl Round {
    /// As exact as Qt's `qFuzzyIsNull`.
    pub fn is_square(&self) -> bool { self.0.iter().all(|radius| radius.abs() <= 0.000000000001) }

    /// Whether a part of `rect` could be outside of the round shape around `bounds`. Says so too often rather than too seldom.
    pub fn clips(&self, rect: &Rect<f64>, bounds: &Rect<f64>) -> bool {
        let outside = rect.left < bounds.left || rect.top < bounds.top || rect.right > bounds.right || rect.bottom > bounds.bottom;
        // KWin looks for the middle of the circle to the right of and below every corner, also of those where it's on the
        // other side. So next to nothing counts as inside, except what begins right after round corners on one side.
        let far = |radius: f64, x: f64, y: f64| (x - radius).hypot(y - radius) > radius;
        let [top_left, top_right, bottom_right, bottom_left] = self.0;
        outside
            || far(top_left, rect.left - bounds.left, rect.top - bounds.top)
            || far(top_right, rect.right - bounds.right, rect.top - bounds.top)
            || far(bottom_right, rect.right - bounds.right, rect.bottom - bounds.bottom)
            || far(bottom_left, rect.left - bounds.left, rect.bottom - bounds.bottom)
    }

    /// The part of a region inside of `bounds`, without the squares that the round corners are in.
    pub fn clip(&self, region: &Region<f64>, bounds: &Rect<f64>) -> Area<f64> {
        let mut area = Area::new(*region);
        area.clip(*bounds);
        let Rect { left, top, right, bottom } = *bounds;
        let [top_left, top_right, bottom_right, bottom_left] = self.0;
        let squares = [
            (top_left, Rect::new(left, top, left + top_left, top + top_left)),
            (top_right, Rect::new(right - top_right, top, right, top + top_right)),
            (bottom_right, Rect::new(right - bottom_right, bottom - bottom_right, right, bottom)),
            (bottom_left, Rect::new(left, bottom - bottom_left, left + bottom_left, bottom)),
        ];
        for (radius, bounds) in squares {
            if radius > 0. {
                area.remove(Region { bounds, rects: &[] });
            }
        }
        area
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect<f64> = Rect { left: 10., top: 20., right: 110., bottom: 70. };

    #[test]
    fn corners_reach_out() {
        let round = Round([10.; 4]);
        assert!(!round.is_square() && Round::default().is_square() && Round([1e-13, 0., -1e-13, 0.]).is_square());
        assert!(round.clips(&WINDOW, &WINDOW));
        assert!(!Round::default().clips(&WINDOW, &WINDOW));
        // Anything over the edge is cut off, even without round corners.
        assert!(Round::default().clips(&Rect { right: 110.5, ..WINDOW }, &WINDOW));
        // This is far away from all four edges, and still.
        assert!(round.clips(&Rect::new(20., 30., 100., 60.), &WINDOW));
        assert!(!Round([10., 0., 0., 10.]).clips(&Rect { left: 20., ..WINDOW }, &WINDOW));
    }

    #[test]
    fn corners_are_cut_out() {
        let whole = Region { bounds: WINDOW, rects: &[] };
        let area = Round([10., 0., 0., 0.]).clip(&whole, &WINDOW);
        assert_eq!(area.region().rects(), [Rect::new(20., 20., 110., 30.), Rect::new(10., 30., 110., 70.)]);
        assert_eq!(area.region().bounds, WINDOW);
        assert_eq!(Round::default().clip(&whole, &Rect::new(0., 0., 50., 50.)).region().rects(), [Rect::new(10., 20., 50., 50.)]);
        assert!(Round([5.; 4]).clip(&Region { bounds: Rect::default(), rects: &[] }, &WINDOW).region().is_empty());
        // Nothing is left of something in a corner.
        assert!(Round([5.; 4]).clip(&Region { bounds: Rect::new(106., 21., 109., 24.), rects: &[] }, &WINDOW).region().is_empty());
    }
}
