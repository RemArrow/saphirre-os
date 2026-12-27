// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Typing a character when nobody said which key to press for it.

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typing {
    Nothing,
    /// Like any other key.
    Plain,
    /// With the modifiers that the character needs, only for this moment. What else is held stays, so that Control and C work.
    WithModifiers,
    /// No key has this character. A keymap that has it is there for one press. Other programs don't like a new keymap while
    /// keys are down, so all are let go right after it.
    OwnKeymap,
}

/// Shift, Control, Meta, Alt and Super, each left and right. Caps Lock and Shift Lock are in between.
fn is_modifier(symbol: u32) -> bool { matches!(symbol, 0xffe1..=0xffe4 | 0xffe7..=0xffec) }

pub fn typing(symbol: u32, pressed: bool, has_key: bool) -> Typing {
    match (has_key, pressed) {
        (true, _) if is_modifier(symbol) => Typing::Plain,
        (true, _) => Typing::WithModifiers,
        (false, true) => Typing::OwnKeymap,
        (false, false) => Typing::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_last() {
        // Shift_L, Shift_R, Control_L, Control_R, Meta_L, Meta_R, Alt_L, Alt_R, Super_L, Super_R
        assert_eq!((0..=0x1ffff).filter(|&symbol| is_modifier(symbol)).collect::<Vec<_>>(), [0xffe1, 0xffe2, 0xffe3, 0xffe4, 0xffe7, 0xffe8, 0xffe9, 0xffea, 0xffeb, 0xffec]);
        assert_eq!(typing(0xffe1, true, true), Typing::Plain);
        assert_eq!(typing(0xffe1, false, true), Typing::Plain);
        assert_eq!(typing(0xffe1, true, false), Typing::OwnKeymap);
    }

    #[test]
    fn characters() {
        assert_eq!(typing('F' as u32, true, true), Typing::WithModifiers);
        assert_eq!(typing('F' as u32, false, true), Typing::WithModifiers);
        assert_eq!(typing(0x100_20ac, true, false), Typing::OwnKeymap);
        assert_eq!(typing(0x100_20ac, false, false), Typing::Nothing);
    }
}
