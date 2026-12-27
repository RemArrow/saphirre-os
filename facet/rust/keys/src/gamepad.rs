// SPDX-FileCopyrightText: 2025 Yelsin Sepulveda <yelsin.sepulveda@kdemail.net>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A game controller as a keyboard and a mouse, for as long as no game uses it. Codes are those of Linux.
use crate::rebinds::Codes;

/// A stick that is closer to its middle rests.
const REST: f64 = 0.25;
const SLOW: f64 = 3.0;
const FAST: f64 = 20.0;

const KEY: u16 = 1;
const AXIS: u16 = 3;
const LEFT_BUTTON: u32 = 0x110;
const RIGHT_BUTTON: u32 = 0x111;

/// The least and the most that an axis says.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Range {
    pub least: i32,
    pub most: i32,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum What {
    #[default]
    Nothing,
    /// These codes, one after the other
    Codes,
    /// A key of Qt's, wherever it is on this keyboard
    Key,
    Button,
    /// Shows or hides the keyboard on the screen.
    Keyboard,
    /// The pointer moves from now on if `pressed`, or else it stops.
    Move,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub what: What,
    pub pressed: bool,
    /// The key or the button
    pub number: u32,
    pub codes: Codes,
}

#[derive(Debug)]
pub struct Gamepad {
    /// Left and right, up and down, for the left stick and then for the right one
    ranges: [Range; 4],
    sticks: [f64; 4],
    /// The left and the right button of the mouse
    clicks: [bool; 2],
}

impl Gamepad {
    pub fn new(ranges: [Range; 4]) -> Self { Gamepad { ranges, sticks: [0.0; 4], clicks: [false; 2] } }

    /// `most` is what the axis can say at most.
    pub fn event(&mut self, kind: u16, code: u16, value: i32, most: i32) -> Answer {
        match kind {
            KEY => button(code, value != 0),
            AXIS => self.axis(code, value, most),
            _ => Answer::default(),
        }
    }

    fn axis(&mut self, code: u16, value: i32, most: i32) -> Answer {
        match code {
            0 | 1 => self.stick(usize::from(code), value),
            3 | 4 => self.stick(usize::from(code) - 1, value),
            // The right trigger, also the one of the Steam controller, is the button for the first finger.
            5 | 0x14 => self.trigger(0, value, most),
            2 | 0x15 => self.trigger(1, value, most),
            0x10 => arrows(value, [105, 106]),
            0x11 => arrows(value, [103, 108]),
            _ => Answer::default(),
        }
    }

    fn trigger(&mut self, which: usize, value: i32, most: i32) -> Answer {
        let pressed = most > 0 && f64::from(value) >= f64::from(most) * 0.9;
        if pressed == self.clicks[which] { return Answer::default(); }
        self.clicks[which] = pressed;
        Answer { what: What::Button, pressed, number: [LEFT_BUTTON, RIGHT_BUTTON][which], ..Answer::default() }
    }

    fn stick(&mut self, which: usize, value: i32) -> Answer {
        let Range { least, most } = self.ranges[which];
        let half = (f64::from(most) - f64::from(least)) / 2.0;
        let way = (f64::from(value) - (f64::from(least) + half)) / half;
        self.sticks[which] = if half > 0.0 && way.abs() >= REST { way } else { 0.0 };
        Answer { what: What::Move, pressed: self.sticks != [0.0; 4], ..Answer::default() }
    }

    /// How far the pointer goes in one step: the stick that is further out counts, and it's slow near the middle.
    pub fn step(&self) -> [f64; 2] {
        let [a, b, c, d] = self.sticks;
        let [x, y] = if a.abs() + b.abs() > c.abs() + d.abs() { [a, b] } else { [c, d] };
        let speed = SLOW + (FAST - SLOW) * x.hypot(y).clamp(-1.0, 1.0).powf(2.5);
        [x * speed, y * speed]
    }
}

fn button(code: u16, pressed: bool) -> Answer {
    let key = |number| Answer { what: What::Key, pressed, number, ..Answer::default() };
    match code {
        0x130 => key(0x0100_0004), // south: enter
        0x131 => key(0x0100_0000), // east: escape
        0x134 => key(0x20), // west: space
        0x133 if pressed => Answer { what: What::Keyboard, pressed, ..Answer::default() },
        // The buttons for the first fingers are control and alt, and start is meta.
        0x136 => codes(&[29], pressed),
        0x137 => codes(&[56], pressed),
        0x13b => codes(&[125], pressed),
        _ => Answer::default(),
    }
}

/// The cross has one axis for two keys. In its middle, it doesn't say which one was let go.
fn arrows(value: i32, keys: [u32; 2]) -> Answer {
    match value {
        -1 => codes(&keys[..1], true),
        1 => codes(&keys[1..], true),
        0 => codes(&keys, false),
        _ => Answer::default(),
    }
}

fn codes(all: &[u32], pressed: bool) -> Answer { Answer { what: What::Codes, pressed, number: 0, codes: all.iter().copied().collect() } }

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Range = Range { least: -32768, most: 32767 };

    fn pad() -> Gamepad { Gamepad::new([WIDE, Range { least: 0, most: 255 }, WIDE, Range::default()]) }
    fn sent(answer: Answer) -> (Vec<u32>, bool) {
        assert_eq!(answer.what, What::Codes);
        (answer.codes.all[..answer.codes.count as usize].to_vec(), answer.pressed)
    }

    #[test]
    fn buttons() {
        let mut pad = pad();
        assert_eq!(pad.event(KEY, 0x130, 1, 0), Answer { what: What::Key, pressed: true, number: 0x0100_0004, ..Answer::default() });
        // Repeated ones are pressed, too.
        assert!(pad.event(KEY, 0x134, 2, 0).pressed);
        assert_eq!(sent(pad.event(KEY, 0x13b, 0, 0)), (vec![125], false));
        assert_eq!(pad.event(KEY, 0x133, 1, 0).what, What::Keyboard);
        assert_eq!(pad.event(KEY, 0x133, 0, 0).what, What::Nothing);
        assert_eq!(pad.event(KEY, 0x13a, 1, 0).what, What::Nothing);
        assert_eq!(pad.event(0, 0x130, 1, 0).what, What::Nothing);
    }

    #[test]
    fn cross() {
        let mut pad = pad();
        assert_eq!(sent(pad.event(AXIS, 0x10, -1, 1)), (vec![105], true));
        assert_eq!(sent(pad.event(AXIS, 0x10, 0, 1)), (vec![105, 106], false));
        assert_eq!(sent(pad.event(AXIS, 0x11, 1, 1)), (vec![108], true));
        assert_eq!(pad.event(AXIS, 0x11, 2, 1).what, What::Nothing);
    }

    #[test]
    fn triggers() {
        let mut pad = pad();
        assert_eq!(pad.event(AXIS, 5, 229, 255).what, What::Nothing);
        assert_eq!(pad.event(AXIS, 5, 230, 255), Answer { what: What::Button, pressed: true, number: LEFT_BUTTON, ..Answer::default() });
        assert_eq!(pad.event(AXIS, 0x14, 255, 255).what, What::Nothing);
        assert_eq!(pad.event(AXIS, 2, 255, 255).number, RIGHT_BUTTON);
        assert!(!pad.event(AXIS, 5, 0, 255).pressed);
        // Nobody knows how far it goes.
        assert_eq!(pad.event(AXIS, 5, 1, 0).what, What::Nothing);
    }

    #[test]
    fn sticks() {
        let mut pad = pad();
        assert_eq!(pad.step(), [0.0; 2]);
        assert!(!pad.event(AXIS, 0, 8000, 0).pressed);
        assert!(pad.event(AXIS, 0, 32767, 0).pressed);
        assert_eq!(pad.step(), [20.0, 0.0]);
        assert!(pad.event(AXIS, 1, 0, 0).pressed);
        assert_eq!(pad.step(), [20.0, -20.0]);
        // One with no range doesn't move, and the one that is further out counts.
        assert!(pad.event(AXIS, 4, 77, 0).pressed);
        pad.event(AXIS, 3, -32768, 0);
        assert_eq!(pad.step(), [20.0, -20.0]);
        pad.event(AXIS, 1, 128, 0);
        pad.event(AXIS, 0, 20000, 0);
        assert_eq!(pad.step(), [-20.0, 0.0]);
        pad.event(AXIS, 0, 0, 0);
        assert!(!pad.event(AXIS, 3, 0, 0).pressed);
    }
}
