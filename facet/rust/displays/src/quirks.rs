// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Monitors that don't do what they say.

/// Their brightness can't be changed through the cable, although they claim it. The manufacturer has a code of three letters.
const BROKEN_BRIGHTNESS: [(&[u8], &[u8]); 2] = [(b"SAM", b"Odyssey G5"), (b"SAM", b"LS24D60xU")];

pub fn has_broken_brightness(manufacturer: &[u8], name: &[u8]) -> bool { BROKEN_BRIGHTNESS.contains(&(manufacturer, name)) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_these() {
        assert!(has_broken_brightness(b"SAM", b"Odyssey G5"));
        assert!(!has_broken_brightness(b"SAM", b"Odyssey G"));
        assert!(!has_broken_brightness(b"DEL", b"Odyssey G5"));
        assert!(!has_broken_brightness(b"", b""));
    }
}
