// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which keys X programs may hear while a Wayland window has the keyboard, for example for push to talk. People choose how
//! much that is.

/// Qt's number of the first key that is no character.
const FIRST_SPECIAL: u32 = 0x0100_0000;

/// Ctrl, Alt and Meta in Qt's numbers.
const MODIFIERS: u32 = 0x0400_0000 | 0x0800_0000 | 0x1000_0000;

/// Whether a key has nothing to do with writing. Keys that help to write other scripts and accents do.
fn is_special(key: u32) -> bool {
    match key {
        0..FIRST_SPECIAL => false,
        // Multi_key to Hangul_Special: other scripts
        0x0100_1120..=0x0100_113f | 0x0100_117e => false,
        // Dead_Grave to Dead_Currency, Dead_a to Dead_Greek, Dead_Lowline to Dead_Belowverticalline: accents
        0x0100_1250..=0x0100_126f | 0x0100_1280..=0x0100_128c | 0x0100_1290..=0x0100_1292 => false,
        _ => true,
    }
}

/// Whether X programs may hear the key. The modes have the numbers of the setting: nothing, keys that are no characters,
/// also characters together with Ctrl, Alt or Meta, everything.
pub fn may_hear(mode: u32, key: u32, modifiers: u32) -> bool {
    match mode {
        1 => is_special(key),
        2 => modifiers & MODIFIERS != 0 || is_special(key),
        3 => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u32 = 0x41;
    const F1: u32 = 0x0100_0030;
    const DEAD_ACUTE: u32 = 0x0100_1251;
    const CONTROL: u32 = 0x0400_0000;
    const SHIFT: u32 = 0x0200_0000;

    #[test]
    fn modes() {
        let heard = |mode| [(A, 0), (A, SHIFT), (A, CONTROL), (F1, 0), (DEAD_ACUTE, 0)].map(|(key, modifiers)| may_hear(mode, key, modifiers));
        assert_eq!(heard(0), [false; 5]);
        assert_eq!(heard(1), [false, false, false, true, false]);
        assert_eq!(heard(2), [false, false, true, true, false]);
        assert_eq!(heard(3), [true; 5]);
    }

    #[test]
    fn what_is_for_writing() {
        for key in [0x0100_1120, 0x0100_1137, 0x0100_117e, 0x0100_126f, 0x0100_128b, 0x0100_1292] {
            assert!(!is_special(key), "{key:x}");
        }
        for key in [0x0100_0000, 0x0100_1103, 0x0100_1140, 0x0100_1270, 0x0100_128d, 0x0100_1293, 0x01ff_ffff] {
            assert!(is_special(key), "{key:x}");
        }
    }
}
