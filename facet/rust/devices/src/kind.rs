// SPDX-FileCopyrightText: 2014, 2016 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a device counts as.

/// What libinput and udev say about a device.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Traits {
    /// One bit for each of libinput's capabilities.
    pub capabilities: u32,
    /// udev calls it a touchpad.
    pub touchpad: bool,
    /// Whether there are such switches, or -1 if libinput doesn't know.
    pub lid: i32,
    pub tablet_mode: i32,
    /// One bit for each key up to the letter M, by the kernel's numbers.
    pub keys: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kinds {
    pub keyboard: bool,
    /// It has all the letters and digits. Many devices that nobody would call a keyboard do.
    pub alphanumeric: bool,
    pub pointer: bool,
    pub touchpad: bool,
    pub touch: bool,
    pub tablet_tool: bool,
    pub tablet_pad: bool,
    pub gestures: bool,
    pub switches: bool,
    pub lid: bool,
    pub tablet_mode: bool,
}

/// The digits, then the three rows of letters.
const ALPHANUMERIC: u64 = keys(2, 11) | keys(16, 25) | keys(30, 38) | keys(44, 50);

const fn keys(first: u32, last: u32) -> u64 { (1 << (last + 1)) - (1 << first) }

impl Traits {
    pub fn kinds(&self) -> Kinds {
        let can = |capability: u32| self.capabilities & 1 << capability != 0;
        let (keyboard, pointer, touch, tablet_tool, tablet_pad, switches) = (can(0), can(1), can(2), can(3), can(4), can(6));
        Kinds {
            keyboard,
            alphanumeric: keyboard && self.keys & ALPHANUMERIC == ALPHANUMERIC,
            pointer,
            // Not a touchpad that is part of a keyboard, for example: switching it off would take the keyboard along
            touchpad: pointer && self.touchpad && !(keyboard || touch || tablet_pad || tablet_tool),
            touch,
            tablet_tool,
            tablet_pad,
            gestures: can(5),
            switches,
            lid: switches && self.lid != 0,
            tablet_mode: switches && self.tablet_mode != 0,
        }
    }
}

/// The parts of the settings file that are for all devices of a kind.
pub const GROUPS: usize = 3;

impl Kinds {
    /// Which of these parts is for this device, out of those that are there: for keyboards, for touchpads or for pointers.
    pub fn group(&self, there: [bool; GROUPS]) -> Option<usize> {
        // A touchpad is a pointer too
        let fits = [self.alphanumeric, self.touchpad, self.pointer];
        (0..GROUPS).find(|&group| fits[group] && there[group])
    }
}

/// Whether a key or button that several devices of the seat have really changed: only the first press and the last release
/// count. `held` is on how many of them it's down now.
pub fn press_counts(pressed: bool, held: u32) -> bool { held == u32::from(pressed) }

/// The tools for tablets, from libinput's numbers to ours, which have fingers in between.
pub fn tool(number: u32) -> u32 {
    match number {
        1..=5 => number - 1,
        6..=8 => number,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYBOARD: u32 = 1;
    const POINTER: u32 = 2;
    const TOUCH: u32 = 4;

    #[test]
    fn alphanumeric() {
        assert_eq!(ALPHANUMERIC.count_ones(), 10 + 10 + 9 + 7);
        let keyboard = Traits { capabilities: KEYBOARD, keys: ALPHANUMERIC | 1 << 1, ..Traits::default() };
        assert!(keyboard.kinds().alphanumeric);
        for key in [2, 11, 16, 25, 30, 38, 44, 50] {
            assert!(!Traits { keys: ALPHANUMERIC & !(1 << key), ..keyboard }.kinds().alphanumeric);
        }
        assert!(!Traits { capabilities: POINTER, ..keyboard }.kinds().alphanumeric);
    }

    #[test]
    fn touchpads() {
        let touchpad = Traits { capabilities: POINTER, touchpad: true, ..Traits::default() };
        assert!(touchpad.kinds().touchpad);
        assert!(!Traits { touchpad: false, ..touchpad }.kinds().touchpad);
        assert!(!Traits { capabilities: 0, ..touchpad }.kinds().touchpad);
        for other in [KEYBOARD, TOUCH, 8, 16] {
            assert!(!Traits { capabilities: POINTER | other, ..touchpad }.kinds().touchpad);
        }
        assert!(Traits { capabilities: POINTER | 32 | 64, ..touchpad }.kinds().touchpad);
    }

    #[test]
    fn switches() {
        // libinput answers with -1 for devices without switches
        let nothing = Traits { lid: -1, tablet_mode: -1, ..Traits::default() };
        assert_eq!(nothing.kinds(), Kinds::default());
        let lid = Traits { capabilities: 64, lid: 1, ..Traits::default() }.kinds();
        assert!(lid.switches && lid.lid && !lid.tablet_mode);
    }

    #[test]
    fn groups() {
        let touchpad = Kinds { pointer: true, touchpad: true, ..Kinds::default() };
        assert_eq!(touchpad.group([true; 3]), Some(1));
        assert_eq!(touchpad.group([true, false, true]), Some(2));
        assert_eq!(touchpad.group([true, false, false]), None);
        assert_eq!(Kinds { alphanumeric: true, ..touchpad }.group([true; 3]), Some(0));
        assert_eq!(Kinds { keyboard: true, ..Kinds::default() }.group([true; 3]), None);
    }

    #[test]
    fn presses() {
        assert!(press_counts(true, 1) && press_counts(false, 0));
        assert!(!press_counts(true, 2) && !press_counts(true, 0) && !press_counts(false, 1));
    }

    #[test]
    fn tools() { assert_eq!([0, 1, 2, 5, 6, 8, 9].map(tool), [0, 0, 1, 4, 6, 8, 0]) }
}
