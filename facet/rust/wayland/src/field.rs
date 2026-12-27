// SPDX-FileCopyrightText: 2020 Bhushan Shah <bshah@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a program says about the field that somebody writes in, and from when on it counts. Letters are Qt's, in UTF-16.
use std::mem;

use crate::rect;
use facet_geometry::Rect;

/// What the text is for, beyond the numbers that every protocol has: up to the password they are all the same.
const PASSWORD: u32 = 8;
const TERMINAL: u32 = 12;
const PIN: u32 = 13;

/// The hints about the text that a program may give. Their numbers are the same everywhere, but text-input-v3 has more.
pub fn hints(bits: u32, third: bool) -> u32 { bits & if third { 0x1fff } else { 0x3ff } }

/// What the text is for, from the number of text-input-v3 or of an older protocol. Those don't know about a PIN, and v3
/// has it in the middle.
pub fn purpose(number: u32, third: bool) -> u32 {
    match number {
        0..=PASSWORD => number,
        9 if third => PIN,
        10..=13 if third => number - 1,
        9..=TERMINAL if !third => number,
        _ => 0,
    }
}

/// The other way round for the input method, which has the older protocol.
pub fn purpose_for_method(purpose: u32) -> u32 {
    match purpose {
        PIN => PASSWORD,
        0..=TERMINAL => purpose,
        _ => 0,
    }
}

/// A place in the text, in bytes of UTF-8. Input methods trust it blindly, so it's never outside.
pub fn within(text: &[u16], at: i32) -> i32 {
    let bytes: usize = char::decode_utf16(text.iter().copied()).map(|letter| letter.map_or(3, char::len_utf8)).sum();
    at.clamp(0, i32::try_from(bytes).unwrap_or(i32::MAX))
}

/// Where the cursor is. `scale` makes the compositor's coordinates out of the program's.
pub fn cursor(x: i32, y: i32, width: i32, height: i32, scale: f64) -> Rect<f64> { Rect::<f64>::from(rect(x, y, width, height)).scaled(scale, scale) }

#[derive(Default, PartialEq, Clone, Copy)]
pub struct Content {
    pub hints: u32,
    pub purpose: u32,
}

/// The text around the cursor, and what is marked in it.
#[derive(Default, PartialEq, Clone)]
pub struct Surrounding {
    pub text: Vec<u16>,
    pub cursor: i32,
    pub anchor: i32,
}

/// What the input method shows in the field before it's certain.
#[derive(Default)]
pub struct Preedit {
    pub text: Vec<u16>,
    pub begin: u32,
    pub end: u32,
}

#[derive(Default)]
pub struct State {
    pub enabled: bool,
    pub content: Content,
    pub cursor: Rect<f64>,
    pub surrounding: Surrounding,
    /// Buttons that a keyboard on the screen could have, sorted, each once.
    pub actions: Vec<u32>,
    pub preedit: Preedit,
}

/// What a commit has changed, in the order in which the input method hears about it.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    None,
    Content,
    Cursor,
    Surrounding,
    Actions,
}

/// One text input of text-input-v3. Everything waits in `soon` until the program commits.
#[derive(Default)]
pub struct Field {
    pub now: State,
    soon: State,
    /// Where the cursor is once the surface looks like that too.
    waiting: Option<Rect<f64>>,
    pub serial: u32,
    step: u32,
}

impl Field {
    /// Starts with nothing, whatever was said before.
    pub fn enable(&mut self) { self.soon = State { enabled: true, ..State::default() }; }

    pub fn disable(&mut self) {
        self.soon = State::default();
        self.now.preedit = Preedit::default();
        self.waiting = None;
    }

    /// What may be said about the field: nothing, unless it was enabled.
    fn open(&mut self) -> Option<&mut State> { self.soon.enabled.then_some(&mut self.soon) }

    pub fn set_content(&mut self, bits: u32, number: u32) {
        if let Some(soon) = self.open() {
            soon.content = Content { hints: hints(bits, true), purpose: purpose(number, true) };
        }
    }

    pub fn set_surrounding(&mut self, text: &[u16], cursor: i32, anchor: i32) {
        if let Some(soon) = self.open() {
            soon.surrounding = Surrounding { text: text.to_vec(), cursor: within(text, cursor), anchor: within(text, anchor) };
        }
    }

    pub fn set_cursor(&mut self, x: i32, y: i32, width: i32, height: i32, scale: f64) {
        if let Some(soon) = self.open() {
            soon.cursor = cursor(x, y, width, height, scale);
        }
    }

    pub fn set_actions(&mut self, actions: impl Iterator<Item = u32>) {
        if let Some(soon) = self.open() {
            soon.actions = actions.collect();
            soon.actions.sort_unstable();
            soon.actions.dedup();
        }
    }

    /// Afterwards `next` says one by one what has changed. Whoever hears about it still finds the rest as it was before.
    /// Returns whether the field was in use before and still is.
    pub fn commit(&mut self) -> bool {
        self.serial = self.serial.wrapping_add(1);
        self.step = 0;
        mem::replace(&mut self.now.enabled, self.soon.enabled) && self.now.enabled
    }

    /// Before version 2 the cursor didn't wait for the surface.
    pub fn next(&mut self, version: u32) -> Change {
        let (now, soon) = (&mut self.now, &self.soon);
        loop {
            self.step += 1;
            let (change, news) = match self.step {
                1 => (Change::Content, renew(&mut now.content, &soon.content)),
                2 if version >= 2 => {
                    self.waiting = Some(soon.cursor);
                    continue;
                }
                2 => (Change::Cursor, renew(&mut now.cursor, &soon.cursor)),
                3 => (Change::Surrounding, renew(&mut now.surrounding, &soon.surrounding)),
                4 => (Change::Actions, renew(&mut now.actions, &soon.actions)),
                _ => return Change::None,
            };
            if news && now.enabled {
                return change;
            }
        }
    }

    /// The surface has a new picture. Returns whether the cursor is somewhere else in it.
    pub fn shown(&mut self) -> bool { self.waiting.take().is_some_and(|cursor| renew(&mut self.now.cursor, &cursor)) && self.now.enabled }

    /// Somebody writes in another field.
    pub fn leave(&mut self) { self.waiting = None; }

    /// What the input method wants to show from the next `done` on.
    pub fn set_preedit(&mut self, text: &[u16], begin: u32, end: u32) { self.soon.preedit = Preedit { text: text.to_vec(), begin, end }; }

    pub fn done(&mut self) { self.now.preedit = mem::take(&mut self.soon.preedit); }

    /// Whether the program has to hear again what is shown, since every `done` would remove it.
    pub fn shows_preedit(&self) -> bool {
        let Preedit { text, begin, end } = &self.now.preedit;
        !text.is_empty() || *begin != 0 || *end != 0
    }
}

fn renew<T: PartialEq + Clone>(now: &mut T, soon: &T) -> bool {
    let news = now != soon;
    if news {
        now.clone_from(soon);
    }
    news
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(letters: &str) -> Vec<u16> { letters.encode_utf16().collect() }

    fn changes(field: &mut Field, version: u32) -> Vec<Change> {
        field.commit();
        std::iter::from_fn(|| Some(field.next(version)).filter(|change| *change != Change::None)).collect()
    }

    #[test]
    fn numbers() {
        assert_eq!((hints(u32::MAX, false), hints(u32::MAX, true)), (0x3ff, 0x1fff));
        assert_eq!([0, 8, 9, 10, 13, 14, u32::MAX].map(|n| purpose(n, true)), [0, 8, PIN, 9, TERMINAL, 0, 0]);
        assert_eq!([0, 8, 9, 12, 13, u32::MAX].map(|n| purpose(n, false)), [0, 8, 9, TERMINAL, 0, 0]);
        assert_eq!([0, 9, TERMINAL, PIN, 14].map(purpose_for_method), [0, 9, TERMINAL, PASSWORD, 0]);
    }

    #[test]
    fn places() {
        let letters = text("aä€😀"); // 1 + 2 + 3 + 4 bytes
        assert_eq!([-5, 0, 7, 10, 11, i32::MAX].map(|at| within(&letters, at)), [0, 0, 7, 10, 10, 10]);
        assert_eq!(within(&[], 3), 0);
        assert_eq!(within(&[0xd800], 9), 3); // half a letter
    }

    #[test]
    fn nothing_without_enable() {
        let mut field = Field::default();
        field.set_content(1, 1);
        field.set_surrounding(&text("a"), 1, 1);
        field.set_cursor(1, 2, 3, 4, 1.0);
        field.set_actions([1].into_iter());
        assert_eq!(changes(&mut field, 1), []);
        assert!(field.now.surrounding.text.is_empty() && field.now.cursor == Rect::default());
        assert_eq!(field.serial, 1);
    }

    #[test]
    fn one_after_the_other() {
        let mut field = Field::default();
        field.enable();
        field.set_content(3, 9);
        field.set_surrounding(&text("abc"), 9, -1);
        field.set_cursor(10, 20, 30, i32::MAX, 0.5);
        field.set_actions([7, 1, 7].into_iter());
        assert!(!field.commit());
        assert_eq!(field.next(1), Change::Content);
        assert!((field.now.content.purpose, field.now.content.hints) == (PIN, 3) && field.now.surrounding.text.is_empty());
        assert_eq!(field.next(1), Change::Cursor);
        // The height goes around instead of stopping the compositor.
        assert_eq!(field.now.cursor, Rect::new(5., 10., 20., f64::from(20i32.wrapping_add(i32::MAX)) / 2.));
        assert_eq!(field.next(1), Change::Surrounding);
        assert_eq!((field.now.surrounding.cursor, field.now.surrounding.anchor), (3, 0));
        assert_eq!([field.next(1), field.next(1), field.next(1)], [Change::Actions, Change::None, Change::None]);
        assert_eq!(field.now.actions, [1, 7]);
        // The same again is no news, but it goes on.
        assert!(field.commit() && field.next(1) == Change::None);
    }

    #[test]
    fn the_cursor_waits_for_the_picture() {
        let mut field = Field::default();
        field.enable();
        field.set_cursor(1, 1, 1, 1, 1.0);
        assert_eq!(changes(&mut field, 2), []);
        assert!(field.now.cursor == Rect::default() && field.shown() && field.now.cursor == Rect::new(1., 1., 2., 2.));
        assert!(!field.shown());
        field.set_cursor(5, 5, 1, 1, 1.0);
        field.commit();
        field.next(2);
        field.leave();
        assert!(!field.shown());
    }

    #[test]
    fn what_the_input_method_shows() {
        let mut field = Field::default();
        field.enable();
        field.commit();
        field.set_preedit(&text("か"), 0, 3);
        assert!(!field.shows_preedit());
        field.done();
        assert!(field.shows_preedit());
        field.done();
        assert!(!field.shows_preedit());
        field.set_preedit(&[], 0, 1);
        field.done();
        assert!(field.shows_preedit());
        field.disable();
        assert!(!field.shows_preedit());
        assert!(!field.commit() && !field.now.enabled);
    }
}
