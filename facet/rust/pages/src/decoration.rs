// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2019 Valerio Pilo <vpilo@coldshock.net>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The page for the frames of windows. What the letters and names in the settings mean is in [`facet_policy::decoration`].

use crate::Choice;
use facet_policy::decoration::{BORDERS, buttons, letter};
use std::ffi::CStr;

/// The buttons that can be in a title bar, in the order in which the page offers them. The numbers are those of
/// `KDecoration3::DecorationButtonType`.
pub const BUTTONS: [Choice; 11] = [
    Choice::new(0, c"Window menu"),
    Choice::new(1, c"Application menu"),
    Choice::new(2, c"On all desktops"),
    Choice::new(3, c"Minimize"),
    Choice::new(4, c"Maximize"),
    Choice::new(5, c"Close"),
    Choice::new(6, c"Context help"),
    Choice::new(8, c"Keep below other windows"),
    Choice::new(9, c"Keep above other windows"),
    Choice::new(12, c"Hide from screenshots and screen recordings"),
    Choice::new(11, c"Spacer"),
];

/// How wide borders can be, from the narrowest on
pub const WIDTHS: [Choice; 9] = [
    Choice::new(0, c"No window borders"),
    Choice::new(1, c"No side window borders"),
    Choice::new(2, c"Tiny window borders"),
    Choice::new(3, c"Normal window borders"),
    Choice::new(4, c"Large window borders"),
    Choice::new(5, c"Very large window borders"),
    Choice::new(6, c"Huge window borders"),
    Choice::new(7, c"Very huge window borders"),
    Choice::new(8, c"Oversized window borders"),
];

/// What the settings call a width. The page has no other ones, but whoever asks for one gets the usual.
pub fn width_name(width: i32) -> &'static CStr { usize::try_from(width).ok().and_then(|width| BORDERS.get(width).copied()).unwrap_or(c"Normal") }

/// What the settings say about buttons on one side, if they said `before` until now. Letters that mean nothing yet are kept:
/// they are buttons that a newer version knows.
pub fn written(kinds: &[i32], before: &[u16]) -> Vec<u16> {
    if buttons(before) == kinds {
        return before.to_vec();
    }
    let unknown = before.iter().copied().filter(|one| buttons(&[*one]).is_empty());
    kinds.iter().filter_map(|kind| letter(*kind)).chain(unknown).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use facet_policy::decoration::borders;

    fn utf16(text: &str) -> Vec<u16> { text.encode_utf16().collect() }

    #[test]
    fn every_button_has_a_letter_and_every_width_a_name() {
        for button in BUTTONS {
            let text = written(&[button.value], &[]);
            assert_eq!((text.len(), buttons(&text)), (1, vec![button.value]), "{:?}", button.name.text);
        }
        for width in WIDTHS {
            assert_eq!(borders(&utf16(width_name(width.value).to_str().unwrap())), width.value);
        }
        assert_eq!([-1, 9, i32::MIN].map(width_name), [c"Normal"; 3]);
    }

    #[test]
    fn letters_that_mean_nothing_stay() {
        assert_eq!(written(&[0, 2], &utf16("MLS")), utf16("MLS"));
        assert_eq!(written(&[2, 0], &utf16("MLS")), utf16("SML"));
        assert_eq!(written(&[0, 2, 5], &utf16("MLS?")), utf16("MSXL?"));
        assert_eq!(written(&[], &utf16("MS")), utf16(""));
        // There is no letter for these.
        assert_eq!(written(&[7, 5, 10, -1, 99], &[]), utf16("X"));
    }
}
