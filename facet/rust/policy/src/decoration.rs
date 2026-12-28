// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the settings say about the frames of windows. Texts are in UTF-16 as Qt has them.

use std::ffi::CStr;

/// The letters of the buttons, in the order of `KDecoration3::DecorationButtonType`. Two of them have none.
const LETTERS: &[u8] = b"MNSIAXH BF _E";
/// Widths, as in `KDecoration3::BorderSize`
pub const BORDERS: [&CStr; 9] = [c"None", c"NoSides", c"Tiny", c"Normal", c"Large", c"VeryLarge", c"Huge", c"VeryHuge", c"Oversized"];
const NORMAL: usize = 3;

/// The buttons on one side of the title bar. Letters that mean nothing are left out.
pub fn buttons(text: &[u16]) -> Vec<i32> {
    let one = |letter: &u16| LETTERS.iter().position(|known| *known != b' ' && u16::from(*known) == *letter);
    text.iter().filter_map(one).map(|number| number as i32).collect()
}

/// The letter of a button, if it has one
pub fn letter(button: i32) -> Option<u16> { usize::try_from(button).ok().and_then(|number| LETTERS.get(number)).filter(|letter| **letter != b' ').map(|letter| u16::from(*letter)) }

/// The width of borders with this name. A name nobody knows is a normal one.
pub fn borders(name: &[u16]) -> i32 { BORDERS.iter().position(|known| known.to_bytes().iter().map(|letter| u16::from(*letter)).eq(name.iter().copied())).unwrap_or(NORMAL) as i32 }

/// What draws the frames
#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    pub off: bool,
    pub plugin: &'a [u16],
    pub theme: &'a [u16],
}

/// What is new about them. After everything but `Nothing`, all windows need a new frame.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Nothing,
    Off,
    On,
    Plugin,
    Theme,
}

/// The plugin is asked even while there are no frames: it's loaded then, for later.
pub fn change(was: &Look, now: &Look) -> Change {
    match (was.off, now.off) {
        (false, true) => Change::Off,
        (true, false) => Change::On,
        _ if was.plugin != now.plugin => Change::Plugin,
        _ if was.theme != now.theme => Change::Theme,
        _ => Change::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u16> { text.encode_utf16().collect() }

    #[test]
    fn letters_are_buttons() {
        assert_eq!(buttons(&utf16("MSE")), [0, 2, 12]);
        assert_eq!(buttons(&utf16("HIAX")), [6, 3, 4, 5]);
        assert_eq!(buttons(&utf16("_N_BFm X\u{0}L")), [11, 1, 11, 8, 9, 5]);
        assert!(buttons(&[]).is_empty());
    }

    #[test]
    fn widths_have_names() {
        assert_eq!(["None", "NoSides", "Oversized", "normal", ""].map(|name| borders(&utf16(name))), [0, 1, 8, 3, 3]);
    }

    #[test]
    fn when_frames_are_new() {
        let (breeze, other) = (utf16("breeze"), utf16("other"));
        let now = Look { off: false, plugin: &breeze, theme: &[] };
        assert_eq!(change(&now, &now), Change::Nothing);
        assert_eq!(change(&now, &Look { theme: &other, ..now }), Change::Theme);
        assert_eq!(change(&now, &Look { theme: &other, plugin: &other, ..now }), Change::Plugin);
        assert_eq!(change(&now, &Look { off: true, plugin: &other, ..now }), Change::Off);
        assert_eq!(change(&Look { off: true, plugin: &[], ..now }, &now), Change::On);
        assert_eq!(change(&Look { off: true, plugin: &[], ..now }, &Look { off: true, ..now }), Change::Plugin);
    }
}
