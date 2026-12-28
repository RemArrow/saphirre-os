// SPDX-FileCopyrightText: 2022 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! The keys that a program has in mind, written the way of freedesktop.org: CTRL+ALT+a. They are only a proposal.
use saphirre_kde::key_names::Steps;
use std::ffi::{CString, c_char, c_int};

const SHIFT: u32 = 0x0200_0000;
const NUM: u32 = 0x2000_0000;
/// CAPS is the lock for capital letters, which the compositor doesn't look at. Such keys would never do anything.
const HELD: [(&str, u32); 5] = [("SHIFT", SHIFT), ("CTRL", 0x0400_0000), ("ALT", 0x0800_0000), ("NUM", NUM), ("LOGO", 0x1000_0000)];

/// Symbols of X11 and keys of Qt that follow one another: the first of each, and how many there are. The compositor has a
/// table like this for the other direction, in facet/rust/keys.
const KEYS: [(u32, u32, u32); 98] = [
    (0xfe03, 0x100_1103, 1), (0xfe20, 0x100_0002, 1), (0xfe50, 0x100_1250, 32), (0xfe80, 0x100_1280, 13), (0xfe90, 0x100_1290, 4), (0xff08, 0x100_0003, 1),
    (0xff09, 0x100_0001, 1), (0xff0b, 0x100_0007, 1), (0xff0d, 0x100_0004, 1), (0xff13, 0x100_0008, 1), (0xff14, 0x100_0026, 1), (0xff15, 0x100_000a, 1),
    (0xff1b, 0x100_0000, 1), (0xff20, 0x100_1120, 32), (0xff50, 0x100_0010, 1), (0xff51, 0x100_0012, 6), (0xff57, 0x100_0011, 1), (0xff61, 0x100_0009, 1),
    (0xff63, 0x100_0006, 1), (0xff65, 0x100_0123, 2), (0xff67, 0x100_0055, 1), (0xff68, 0x100_0122, 1), (0xff69, 0x102_0001, 1), (0xff6a, 0x100_0058, 1),
    (0xff7e, 0x100_117e, 1), (0xff7f, 0x100_0025, 1), (0xff89, 0x100_0001, 1), (0xff8d, 0x100_0005, 1), (0xff95, 0x100_0010, 1), (0xff96, 0x100_0012, 6),
    (0xff9c, 0x100_0011, 1), (0xff9d, 0x100_000b, 1), (0xff9e, 0x100_0006, 2), (0xffbe, 0x100_0030, 35), (0xffe1, 0x100_0020, 1), (0xffe2, 0x100_0020, 2),
    (0xffe4, 0x100_0021, 1), (0xffe5, 0x100_0024, 1), (0xffe6, 0x100_0020, 1), (0xffe7, 0x100_0022, 1), (0xffe8, 0x100_0022, 2), (0xffea, 0x100_0023, 1),
    (0xffeb, 0x100_0022, 1), (0xffec, 0x100_0022, 1), (0xffed, 0x100_0022, 1), (0xffee, 0x100_0022, 1), (0xffff, 0x100_0007, 1),
    (0x1000_ff74, 0x100_0002, 1), (0x1005_ff10, 0x100_003a, 2), (0x1005_ff60, 0x100_000a, 1), (0x1008_11bd, 0x110_0004, 2), (0x1008_fe21, 0x100_00cd, 1),
    (0x1008_ff02, 0x100_00b2, 5), (0x1008_ff10, 0x100_0093, 1), (0x1008_ff11, 0x100_0070, 3), (0x1008_ff14, 0x100_0080, 4), (0x1008_ff18, 0x100_0090, 1),
    (0x1008_ff19, 0x100_00a0, 1), (0x1008_ff1b, 0x100_0092, 1), (0x1008_ff1c, 0x100_0084, 1), (0x1008_ff1d, 0x100_00cb, 1), (0x1008_ff1e, 0x100_00bc, 1),
    (0x1008_ff1f, 0x100_00cc, 1), (0x1008_ff20, 0x100_00e4, 1), (0x1008_ff21, 0x100_010b, 1), (0x1008_ff22, 0x100_010d, 1), (0x1008_ff26, 0x100_0061, 4),
    (0x1008_ff2a, 0x100_00b7, 5), (0x1008_ff2f, 0x102_0004, 1), (0x1008_ff30, 0x100_0091, 1), (0x1008_ff31, 0x100_0085, 1), (0x1008_ff32, 0x100_00a1, 1),
    (0x1008_ff33, 0x100_00a1, 1), (0x1008_ff35, 0x100_00bd, 3), (0x1008_ff38, 0x100_0094, 1), (0x1008_ff39, 0x100_00c0, 7), (0x1008_ff40, 0x100_00a2, 16),
    (0x1008_ff50, 0x100_00c7, 5), (0x1008_ff55, 0x100_000b, 1), (0x1008_ff56, 0x100_00ce, 14), (0x1008_ff65, 0x100_00dc, 3), (0x1008_ff68, 0x100_0120, 1),
    (0x1008_ff69, 0x100_00df, 2), (0x1008_ff6b, 0x100_0121, 1), (0x1008_ff6c, 0x100_00e1, 3), (0x1008_ff72, 0x100_00e5, 6), (0x1008_ff7b, 0x100_00eb, 8),
    (0x1008_ff87, 0x100_00f3, 1), (0x1008_ff89, 0x100_00f4, 19), (0x1008_ff9f, 0x100_0107, 1), (0x1008_ffa0, 0x101_0000, 1), (0x1008_ffa1, 0x100_0109, 2),
    (0x1008_ffa3, 0x100_0114, 4), (0x1008_ffa7, 0x100_010c, 1), (0x1008_ffa8, 0x100_0108, 1), (0x1008_ffa9, 0x100_0110, 1), (0x1008_ffb0, 0x100_0111, 3),
    (0x1008_ffb3, 0x100_011f, 1),
];

#[link(name = "xkbcommon")]
unsafe extern "C" {
    fn xkb_keysym_from_name(name: *const c_char, flags: c_int) -> u32;
    fn xkb_keysym_to_utf32(symbol: u32) -> u32;
}

/// The symbol with this name, in capital letters or not, and the character that it stands for
fn symbol(name: &str) -> Option<(u32, Option<char>)> {
    const ANY_CASE: c_int = 1;
    let name = CString::new(name).ok()?;
    // SAFETY: the name ends with a zero, and nobody keeps it.
    let symbol = unsafe { xkb_keysym_from_name(name.as_ptr(), ANY_CASE) };
    // SAFETY: takes any number.
    (symbol != 0).then(|| (symbol, char::from_u32(unsafe { xkb_keysym_to_utf32(symbol) }).filter(|c| !c.is_control())))
}

fn key(name: &str) -> Option<u32> {
    let (symbol, c) = symbol(name)?;
    let special = KEYS.iter().find_map(|(first, key, count)| symbol.checked_sub(*first).filter(|n| n < count).map(|n| key + n));
    let upper = |c: char| c.to_uppercase().next().unwrap_or(c);
    // Letters of Latin-1 stay there.
    special.or_else(|| c.map(|c| if symbol < 0x100 && (c.to_uppercase().count() > 1 || upper(c) > '\u{ff}') { c } else { upper(c) }.into()))
}

/// Whether somebody needs this key all the time, for a text for example
fn is_for_writing(key: u32) -> bool { matches!(key, 0..=0x100_0007 | 0x100_0010..=0x100_0017 | 0x100_0020..=0x100_0026 | 0x100_1103 | 0x100_1120 | 0x100_1250..=0x100_1293) }

/// No keys if this can't be read, or if it would take a key away that everybody needs. People can still choose that.
pub fn read(text: &str) -> Steps {
    let mut words: Vec<_> = text.split('+').collect();
    let last = words.pop().unwrap_or_default();
    // What comes after the name is for later versions.
    let name = last.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default();
    let held = words.iter().try_fold(0, |all, word| Some(all | HELD.iter().find(|(name, _)| name == word)?.1));
    match (held, key(name)) {
        (Some(held), Some(key)) if held & !(SHIFT | NUM) != 0 || !is_for_writing(key) => [(held | key).cast_signed(), 0, 0, 0],
        _ => [0; 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F1: u32 = 0x100_0030;

    #[test]
    fn proposals() {
        let one = |text| read(text)[0].cast_unsigned();
        assert_eq!([one("CTRL+a"), one("CTRL+A"), one("SHIFT+LOGO+space")], [0x0400_0041, 0x0400_0041, 0x1200_0020]);
        assert_eq!([one("F1"), one("SHIFT+f35"), one("xf86audiomicmute"), one("ALT+Return;later")], [F1, SHIFT | (F1 + 34), 0x100_0113, 0x0900_0004]);
        assert_eq!([one("CTRL+NUM+KP_1"), one("CTRL+adiaeresis"), one("CTRL+ssharp"), one("CTRL+Cyrillic_a")], [0x2400_0031, 0x0400_00c4, 0x0400_00df, 0x0400_0410]);
        assert_eq!([one("CTRL+ydiaeresis"), one("CTRL+mu"), one("CTRL+Super_L"), one("CTRL+dead_acute")], [0x0400_00ff, 0x0400_00b5, 0x0500_0022, 0x0500_1251]);
    }

    #[test]
    fn nothing_from_odd_ones() {
        for text in ["", "+", "a+", "CTRL+", "CTRL++", "+a", "ctrl+a", "CAPS+CTRL+a", "CTRL+nothing", "CTRL+;a", "CTRL a", "CTRL+a\0b\0+", "CTRL+NoSymbol"] {
            assert_eq!(read(text), [0; 4], "{text:?}");
        }
    }

    #[test]
    fn keys_for_writing() {
        for text in ["a", "SHIFT+a", "NUM+KP_1", "space", "Return", "BackSpace", "Left", "SHIFT+Home", "Escape", "Control_L", "ssharp", "ISO_Level3_Shift", "dead_acute", "Multi_key"] {
            assert_eq!(read(text), [0; 4], "{text}");
        }
    }
}
