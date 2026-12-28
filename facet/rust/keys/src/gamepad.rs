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
    /// These go up before anything else happens.
    pub before: Codes,
}

#[derive(Debug)]
pub struct Gamepad {
    /// Left and right, up and down, for the left stick and then for the right one
    ranges: [Range; 4],
    sticks: [f64; 4],
    /// The left and the right button of the mouse
    clicks: [bool; 2],
    /// Buttons and axes of the cross with what they hold down. Both kinds have the same numbers.
    held: Vec<((u16, u16), Codes)>,
}

impl Gamepad {
    pub fn new(ranges: [Range; 4]) -> Self { Gamepad { ranges, sticks: [0.0; 4], clicks: [false; 2], held: Vec::new() } }

    /// `most` is what the axis can say at most.
    pub fn event(&mut self, kind: u16, code: u16, value: i32, most: i32) -> Answer {
        match kind {
            KEY => self.button(code, value != 0),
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
            0x10 => self.arrows(code, value, [105, 106]),
            0x11 => self.arrows(code, value, [103, 108]),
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

    fn button(&mut self, code: u16, pressed: bool) -> Answer {
        // It lets go of what it has pressed, even if the keyboard has another layout by now.
        if !pressed { return self.release(KEY, code).map_or(Answer::default(), |codes| Answer { what: What::Codes, codes, ..Answer::default() }); }
        if self.held.iter().any(|held| held.0 == (KEY, code)) { return Answer::default(); }
        let key = |number| Answer { what: What::Key, pressed, number, ..Answer::default() };
        match code {
            0x130 => key(0x0100_0004), // south: enter
            0x131 => key(0x0100_0000), // east: escape
            0x134 => key(0x20), // west: space
            0x133 => Answer { what: What::Keyboard, pressed, ..Answer::default() },
            // The buttons for the first fingers are control and alt, and start is meta.
            0x136 => self.press(KEY, code, 29),
            0x137 => self.press(KEY, code, 56),
            0x13b => self.press(KEY, code, 125),
            _ => Answer::default(),
        }
    }

    /// The cross has one axis for two keys, and can go from one to the other without a stop in the middle.
    fn arrows(&mut self, code: u16, value: i32, keys: [u32; 2]) -> Answer {
        if !(-1..=1).contains(&value) { return Answer::default(); }
        let before = self.release(AXIS, code).unwrap_or_default();
        let answer = match value {
            -1 => self.press(AXIS, code, keys[0]),
            1 => self.press(AXIS, code, keys[1]),
            _ => Answer { what: What::Codes, ..Answer::default() },
        };
        Answer { before, ..answer }
    }

    fn press(&mut self, kind: u16, code: u16, key: u32) -> Answer {
        let codes = [key].into_iter().collect();
        self.held.push(((kind, code), codes));
        Answer { what: What::Codes, pressed: true, codes, ..Answer::default() }
    }

    fn release(&mut self, kind: u16, code: u16) -> Option<Codes> {
        let at = self.held.iter().position(|held| held.0 == (kind, code))?;
        Some(self.held.remove(at).1)
    }

    /// Where the key for this button was on the keyboard
    pub fn hold(&mut self, code: u16, codes: Codes) { self.held.push(((KEY, code), codes)); }

    /// The next thing to let go of, for when nobody hears from the controller any more
    pub fn let_go(&mut self) -> Option<Answer> {
        if let Some(which) = self.clicks.iter().position(|pressed| *pressed) { return Some(self.trigger(which, 0, 0)); }
        self.held.pop().map(|(_, codes)| Answer { what: What::Codes, codes, ..Answer::default() })
    }

    /// How far the pointer goes in one step: the stick that is further out counts, and it's slow near the middle.
    pub fn step(&self) -> [f64; 2] {
        let [a, b, c, d] = self.sticks;
        let [x, y] = if a.abs() + b.abs() > c.abs() + d.abs() { [a, b] } else { [c, d] };
        let speed = SLOW + (FAST - SLOW) * x.hypot(y).clamp(-1.0, 1.0).powf(2.5);
        [x * speed, y * speed]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Range = Range { least: -32768, most: 32767 };

    fn pad() -> Gamepad { Gamepad::new([WIDE, Range { least: 0, most: 255 }, WIDE, Range::default()]) }
    fn list(codes: Codes) -> Vec<u32> { codes.all[..codes.count as usize].to_vec() }
    /// What goes up, and then what goes down
    fn sent(answer: Answer) -> [Vec<u32>; 2] {
        assert_eq!(answer.what, What::Codes);
        let (before, codes) = (list(answer.before), list(answer.codes));
        if answer.pressed { [before, codes] } else { [[before, codes].concat(), vec![]] }
    }

    #[test]
    fn buttons() {
        let mut pad = pad();
        assert_eq!(pad.event(KEY, 0x130, 1, 0), Answer { what: What::Key, pressed: true, number: 0x0100_0004, ..Answer::default() });
        // The codes are those from when it was pressed.
        pad.hold(0x130, [42, 28].into_iter().collect());
        assert_eq!(pad.event(KEY, 0x130, 2, 0), Answer::default());
        assert_eq!(sent(pad.event(KEY, 0x130, 0, 0)), [vec![42, 28], vec![]]);
        assert_eq!(pad.event(KEY, 0x130, 0, 0), Answer::default());
        assert_eq!(sent(pad.event(KEY, 0x13b, 1, 0)), [vec![], vec![125]]);
        assert_eq!(pad.event(KEY, 0x13b, 2, 0), Answer::default());
        assert_eq!(sent(pad.event(KEY, 0x13b, 0, 0)), [vec![125], vec![]]);
        assert_eq!(pad.event(KEY, 0x133, 1, 0).what, What::Keyboard);
        assert_eq!(pad.event(KEY, 0x133, 0, 0).what, What::Nothing);
        assert_eq!(pad.event(KEY, 0x13a, 1, 0).what, What::Nothing);
        assert_eq!(pad.event(0, 0x130, 1, 0).what, What::Nothing);
    }

    #[test]
    fn cross() {
        let mut pad = pad();
        assert_eq!(sent(pad.event(AXIS, 0x10, -1, 1)), [vec![], vec![105]]);
        assert_eq!(sent(pad.event(AXIS, 0x11, 1, 1)), [vec![], vec![108]]);
        assert_eq!(pad.event(AXIS, 0x11, 2, 1).what, What::Nothing);
        // The letters Q and W have the numbers of these axes.
        for value in [1, 0] { assert_eq!([0x10, 0x11].map(|code| pad.event(KEY, code, value, 0)), [Answer::default(); 2]); }
        // From one side to the other at once, and nobody lets go of what was never pressed.
        assert_eq!(sent(pad.event(AXIS, 0x10, 1, 1)), [vec![105], vec![106]]);
        assert_eq!(sent(pad.event(AXIS, 0x10, 0, 1)), [vec![106], vec![]]);
        assert_eq!(sent(pad.event(AXIS, 0x10, 0, 1)), [vec![], vec![]]);
        assert_eq!(sent(pad.event(AXIS, 0x11, 0, 1)), [vec![108], vec![]]);
    }

    #[test]
    fn everything_goes_up() {
        let mut pad = pad();
        pad.event(KEY, 0x136, 1, 0);
        pad.event(AXIS, 0x10, 1, 1);
        pad.event(AXIS, 5, 255, 255);
        pad.event(AXIS, 2, 255, 255);
        assert_eq!([pad.let_go(), pad.let_go()].map(|answer| answer.map(|a| (a.what, a.pressed, a.number))), [LEFT_BUTTON, RIGHT_BUTTON].map(|button| Some((What::Button, false, button))));
        assert_eq!([pad.let_go(), pad.let_go()].map(|answer| sent(answer.unwrap())), [[vec![106], vec![]], [vec![29], vec![]]]);
        assert_eq!(pad.let_go(), None);
        assert_eq!(pad.event(KEY, 0x136, 0, 0), Answer::default());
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
