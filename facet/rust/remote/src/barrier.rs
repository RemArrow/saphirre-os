// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Lines on the edge of the desktop. Who pushes the mouse pointer across one goes on at another computer.

use facet_geometry::Point;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Barrier {
    pub id: u32,
    pub upright: bool,
    /// Across the line.
    pub position: i32,
    /// Along the line, both ends included.
    pub start: i32,
    pub end: i32,
}

impl Barrier {
    /// None for a slanted line. What starts after its end is never hit.
    pub fn new(id: u32, [x1, y1]: [i32; 2], [x2, y2]: [i32; 2]) -> Option<Barrier> {
        if x1 == x2 {
            return Some(Barrier { id, upright: true, position: x1, start: y1, end: y2 });
        }
        (y1 == y2).then_some(Barrier { id, upright: false, position: y1, start: x1, end: x2 })
    }

    fn touches(&self, point: Point) -> bool {
        let (across, along) = if self.upright { (point.x, point.y) } else { (point.y, point.x) };
        across == self.position.into() && f64::from(self.start) <= along && along <= self.end.into()
    }

    /// Whether the pointer is pushed across. The screen ends here, so it stays on the line while the mouse goes on.
    fn is_crossed(&self, before: Point, now: Point, by: Point) -> bool {
        self.touches(now) && self.touches(before) && if self.upright { by.x != 0.0 } else { by.y != 0.0 }
    }
}

/// The first line that the pointer is pushed across.
pub fn crossed(all: &[Barrier], before: Point, now: Point, by: Point) -> Option<&Barrier> { all.iter().find(|line| line.is_crossed(before, now, by)) }

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64) -> Point { Point { x, y } }

    #[test]
    fn lines() {
        assert_eq!(Barrier::new(1, [5, 0], [5, 9]), Some(Barrier { id: 1, upright: true, position: 5, start: 0, end: 9 }));
        assert_eq!(Barrier::new(2, [0, 7], [9, 7]), Some(Barrier { id: 2, upright: false, position: 7, start: 0, end: 9 }));
        assert_eq!(Barrier::new(3, [0, 7], [9, 8]), None);
        assert!(Barrier::new(4, [3, 3], [3, 3]).unwrap().upright);
    }

    #[test]
    fn pushing() {
        let all = [Barrier::new(1, [5, 0], [5, 9]).unwrap(), Barrier::new(2, [0, 9], [9, 9]).unwrap()];
        let found = |before, now, by| crossed(&all, before, now, by).map(|line| line.id);
        assert_eq!(found(at(5.0, 1.0), at(5.0, 2.0), at(1.0, 1.0)), Some(1));
        // Along the line
        assert_eq!(found(at(5.0, 1.0), at(5.0, 2.0), at(0.0, 1.0)), None);
        // Just arrived
        assert_eq!(found(at(4.0, 1.0), at(5.0, 2.0), at(1.0, 1.0)), None);
        // Both ends belong to it, and the first line wins
        assert_eq!(found(at(5.0, 9.0), at(5.0, 9.0), at(1.0, 1.0)), Some(1));
        assert_eq!(found(at(5.0, 9.0), at(5.0, 9.0), at(0.0, 1.0)), Some(2));
        assert_eq!(found(at(5.0, 9.5), at(5.0, 9.5), at(1.0, 1.0)), None);
        assert_eq!(found(at(5.5, 5.0), at(5.5, 5.0), at(1.0, 1.0)), None);
    }
}
