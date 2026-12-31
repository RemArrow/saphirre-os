// SPDX-FileCopyrightText: 2026 Sebastian Sauer <dipesh@gmx.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL

//! Clicks of a pointer that somebody only moves: it rests, and then the chosen button gets pressed.
use facet_geometry::Point;

const LEFT: u32 = 0x110;
const RIGHT: u32 = 0x111;
const MIDDLE: u32 = 0x112;

/// What resting does, with the numbers that settings and other programs use. Other numbers do nothing, but the time runs.
mod choice {
    pub const NOTHING: i32 = 0;
    pub const CLICK: i32 = 10;
    pub const DOUBLE_CLICK: i32 = 11;
    pub const DRAG: i32 = 12;
    pub const MIDDLE_CLICK: i32 = 13;
    pub const RIGHT_CLICK: i32 = 14;
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Dwell {
    pub choice: i32,
    /// The button is held until the pointer rests again.
    pub is_dragging: bool,
    /// Where the pointer has to move away from before it can rest
    pub has_start: bool,
    pub start: Point,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Press {
    pub button: u32,
    /// Milliseconds from now
    pub time: i32,
    pub is_down: bool,
}

/// The first `len` of them happen.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Presses {
    pub presses: [Press; 4],
    pub len: u32,
}

impl Dwell {
    /// Whether it begins to rest here. A hand that trembles by less than `threshold` doesn't count as moving.
    pub fn moves(&mut self, to: Point, threshold: i32) -> bool {
        if self.choice == choice::NOTHING {
            return false;
        }
        let threshold = f64::from(threshold);
        let is_far = |now: f64, start: f64| now >= start + threshold || now <= start - threshold;
        let begins = self.has_start && (is_far(to.x, self.start.x) || is_far(to.y, self.start.y));
        if begins || !self.has_start {
            (self.start, self.has_start) = (to, true);
        }
        begins
    }

    /// What gets pressed when it has rested for long enough
    pub fn presses(&self) -> Presses {
        let mut all = Presses::default();
        let mut press = |button, time, is_down| {
            all.presses[all.len as usize] = Press { button, time, is_down };
            all.len += 1;
        };
        let mut click = |button, time| {
            press(button, time, true);
            press(button, time, false);
        };
        match self.choice {
            choice::CLICK => click(LEFT, 0),
            choice::DOUBLE_CLICK => {
                // Programs take two clicks at the same time for one.
                click(LEFT, -1);
                click(LEFT, 0);
            }
            choice::DRAG => press(LEFT, 0, !self.is_dragging),
            choice::MIDDLE_CLICK => click(MIDDLE, 0),
            choice::RIGHT_CLICK => click(RIGHT, 0),
            _ => {}
        }
        all
    }

    /// Afterwards. The usual choice comes back unless somebody locked this one or still drags.
    pub fn pressed(&mut self, is_locked: bool) -> bool {
        self.is_dragging ^= self.choice == choice::DRAG;
        self.has_start = false;
        !is_locked && !self.is_dragging
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dwell(choice: i32) -> Dwell { Dwell { choice, is_dragging: false, has_start: false, start: Point { x: 0.0, y: 0.0 } } }

    #[test]
    fn rests_after_it_moved() {
        let mut dwell = dwell(choice::CLICK);
        let moves = [(5.0, 5.0), (9.0, 5.0), (10.0, 5.0), (12.0, 9.0), (12.0, 0.0)];
        assert_eq!(moves.map(|(x, y)| dwell.moves(Point { x, y }, 5)), [false, false, true, false, true]);
        dwell.pressed(true);
        assert!(!dwell.moves(Point { x: 100.0, y: 100.0 }, 5) && dwell.moves(Point { x: 100.0, y: 105.0 }, 5));
        dwell.choice = choice::NOTHING;
        assert!(!dwell.moves(Point { x: 0.0, y: 0.0 }, 5) && dwell.start.x == 100.0);
    }

    #[test]
    fn presses_what_was_chosen() {
        let press = |button, time, is_down| Press { button, time, is_down };
        let all = |choice| dwell(choice).presses();
        assert_eq!((all(choice::CLICK).len, &all(choice::CLICK).presses[..2]), (2, &[press(LEFT, 0, true), press(LEFT, 0, false)][..]));
        assert_eq!(all(choice::DOUBLE_CLICK).presses, [press(LEFT, -1, true), press(LEFT, -1, false), press(LEFT, 0, true), press(LEFT, 0, false)]);
        assert_eq!((all(choice::MIDDLE_CLICK).presses[0].button, all(choice::RIGHT_CLICK).presses[1].button), (MIDDLE, RIGHT));
        assert_eq!([choice::NOTHING, 9, 15, -1, i32::MIN].map(|choice| all(choice).len), [0; 5]);
    }

    #[test]
    fn drags_until_the_next_rest() {
        let mut dwell = dwell(choice::DRAG);
        assert!(dwell.presses().presses[0].is_down && !dwell.pressed(false) && dwell.is_dragging);
        assert!(!dwell.presses().presses[0].is_down && dwell.pressed(false) && !dwell.is_dragging);
        assert!(!dwell.pressed(true) && !dwell.pressed(true));
    }
}
