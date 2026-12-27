// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which devices a program gets.

// What a device can do, with libei's numbers
pub const POINTER: u32 = 1;
pub const POSITION: u32 = 2;
pub const KEYBOARD: u32 = 4;
pub const TOUCH: u32 = 8;
pub const SCROLL: u32 = 16;
pub const BUTTON: u32 = 32;
pub const TEXT: u32 = 64;

/// One of the devices that a program can have.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    /// Ends with a zero byte.
    pub name: [u8; 16],
    /// It's there if the program wants to do any of this.
    pub wanted: u32,
    /// Everything that it can do, in the order in which libei hears of it. The rest is zero.
    pub can: [u32; 4],
    /// Whether it knows where the screens are.
    pub screens: bool,
    pub keymap: bool,
}

/// In the order in which they appear and go away.
pub static KINDS: [Kind; 4] = [
    Kind { name: *b"absolute device\0", wanted: POSITION | TOUCH, can: [POSITION, SCROLL, BUTTON, TOUCH], screens: true, keymap: false },
    Kind { name: *b"pointer\0\0\0\0\0\0\0\0\0", wanted: POINTER, can: [POINTER, SCROLL, BUTTON, 0], screens: false, keymap: false },
    Kind { name: *b"keyboard\0\0\0\0\0\0\0\0", wanted: KEYBOARD, can: [KEYBOARD, 0, 0, 0], screens: false, keymap: true },
    Kind { name: *b"text\0\0\0\0\0\0\0\0\0\0\0\0", wanted: TEXT, can: [TEXT, 0, 0, 0], screens: false, keymap: false },
];

/// What a program may do that the user has allowed `portal` for: 1 is the keyboard, 2 the pointer and 4 touching. Typing text
/// without keys comes with the keyboard, but nobody can capture it.
pub fn allowed(portal: u32, text: bool) -> u32 {
    let mut all = 0;
    if portal & 1 != 0 {
        all |= if text { KEYBOARD | TEXT } else { KEYBOARD };
    }
    if portal & 2 != 0 {
        all |= POINTER | POSITION | BUTTON | SCROLL;
    }
    if portal & 4 != 0 {
        all |= TOUCH;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_user_allowed() {
        assert_eq!(allowed(0, true), 0);
        assert_eq!(allowed(1, true), 4 | 64);
        assert_eq!(allowed(1, false), 4);
        assert_eq!(allowed(2, true), 1 | 2 | 16 | 32);
        assert_eq!(allowed(4, true), 8);
        assert_eq!(allowed(!7, true), 0);
        assert_eq!(allowed(!0, true), 127);
    }

    #[test]
    fn names_end() {
        for kind in &KINDS {
            assert_eq!(kind.name.last(), Some(&0));
            assert!(kind.can.contains(&(kind.wanted & kind.wanted.wrapping_neg())));
        }
    }
}
