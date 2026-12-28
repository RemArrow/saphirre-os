// SPDX-FileCopyrightText: 2010 Rohan Prabhu <rohan@rohanprabhu.com>
// SPDX-FileCopyrightText: 2011, 2012 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a script may ask for, and what becomes of wishes that make no sense. Scripts are files that people download: a
//! number can be anything, and what a script talks about can have gone long ago.

/// A script wants to hear when the pointer or a finger comes to an edge of the screen.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct EdgeWish {
    /// There is something to call.
    pub callable: bool,
    pub touch: bool,
    /// The script has this edge already.
    pub known: bool,
    pub effect: bool,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeAnswer {
    Refused,
    /// Refused, and the script hears why.
    NotCallable,
    /// One more thing to call for an edge that the script has already.
    Another,
    /// The edge has to be reserved for the script first.
    First,
}

/// When the pointer comes, everything is called that the script has for the edge. For fingers there is only one thing.
pub fn edge(wish: &EdgeWish) -> EdgeAnswer {
    match *wish {
        // An effect doesn't hear what else is wrong.
        EdgeWish { touch: true, known: true, effect: true, .. } => EdgeAnswer::Refused,
        EdgeWish { callable: false, .. } => EdgeAnswer::NotCallable,
        EdgeWish { touch: true, known: true, .. } => EdgeAnswer::Refused,
        EdgeWish { known: true, .. } => EdgeAnswer::Another,
        _ => EdgeAnswer::First,
    }
}

/// What a `ScreenEdgeHandler` of a QML script has reserved
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Nothing,
    Pointer,
    Touch,
}

const NO_EDGE: i32 = 9;

/// Edges that no screen has can be reserved. Nobody ever comes there. A script can also write a number for the mode that
/// stands for nothing.
pub fn hold(enabled: bool, edge: i32, mode: i32) -> Hold {
    match mode {
        0 if enabled && edge != NO_EDGE => Hold::Pointer,
        1 if enabled && edge != NO_EDGE => Hold::Touch,
        _ => Hold::Nothing,
    }
}

/// More than anybody can look at. A menu can contain itself, and then it never ends.
const DEEPEST_MENU: u32 = 50;
const MOST_ENTRIES: u32 = 10_000;

/// How much has been read of the menus of a script
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MenuReading {
    pub entries: u32,
    /// Something was too deep or too much, and the rest isn't read.
    pub is_over: bool,
}

impl MenuReading {
    /// Whether one more entry is read, below so many menus.
    pub fn goes_on(&mut self, depth: u32) -> bool {
        self.is_over |= depth > DEEPEST_MENU || self.entries >= MOST_ENTRIES;
        self.entries = self.entries.saturating_add(1);
        !self.is_over
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges() {
        let ask = |callable, touch, known, effect| edge(&EdgeWish { callable, touch, known, effect });
        for effect in [false, true] {
            assert_eq!(ask(true, false, false, effect), EdgeAnswer::First);
            assert_eq!(ask(true, false, true, effect), EdgeAnswer::Another);
            assert_eq!(ask(false, false, true, effect), EdgeAnswer::NotCallable);
            assert_eq!(ask(true, true, false, effect), EdgeAnswer::First);
            assert_eq!(ask(true, true, true, effect), EdgeAnswer::Refused);
            assert_eq!(ask(false, true, false, effect), EdgeAnswer::NotCallable);
        }
        assert_eq!((ask(false, true, true, false), ask(false, true, true, true)), (EdgeAnswer::NotCallable, EdgeAnswer::Refused));
    }

    #[test]
    fn handlers_hold_one_edge() {
        assert_eq!([hold(true, 0, 0), hold(true, 7, 1), hold(true, -3, 0)], [Hold::Pointer, Hold::Touch, Hold::Pointer]);
        assert_eq!([hold(false, 0, 0), hold(true, NO_EDGE, 1), hold(true, 0, 2), hold(true, 0, -1)], [Hold::Nothing; 4]);
    }

    #[test]
    fn menus_end() {
        let mut reading = MenuReading::default();
        assert_eq!((0..20_000).filter(|_| reading.goes_on(DEEPEST_MENU)).count(), MOST_ENTRIES as usize);
        assert!(reading.is_over);

        // What is too deep contains itself, and nothing after it is worth reading.
        let mut reading = MenuReading::default();
        assert!(reading.goes_on(1) && !reading.goes_on(DEEPEST_MENU + 1) && !reading.goes_on(1) && reading.is_over);
        assert!(!MenuReading { entries: u32::MAX, is_over: false }.goes_on(0));
    }
}
