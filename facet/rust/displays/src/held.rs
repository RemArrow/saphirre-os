// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen of something that people hold in their hands: it follows how they turn it, and the light around them.

/// What counts about a screen here.
#[derive(Clone, Copy, Debug, Default)]
pub struct Screen {
    pub is_internal: bool,
    pub is_enabled: bool,
    /// Not dark to save power.
    pub is_on: bool,
    /// The user wants its brightness to follow the light.
    pub follows_light: bool,
    /// When it turns: 0 is never, 1 without a keyboard, 2 always.
    pub turns: i32,
}

/// Whether the sensor for the way up is needed.
pub fn follows_turns(screens: &[Screen], is_tablet: bool) -> bool {
    let screen = screens.iter().find(|screen| screen.is_internal && screen.is_enabled);
    screen.is_some_and(|screen| screen.is_on && (screen.turns == 2 || (screen.turns == 1 && is_tablet)))
}

/// Whether the sensor for light is needed.
pub fn follows_light(screens: &[Screen]) -> bool { screens.iter().any(|screen| screen.is_enabled && screen.follows_light && screen.is_on) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Lying on a table, it can't tell.
    Stay,
    /// The way the user has set it to.
    Chosen,
    /// By this many quarters, counterclockwise.
    Quarters(u8),
}

/// What the kernel's helper calls the side of the screen that is up, as the numbers that `turn` takes. 0 if nobody knows.
pub fn side(name: &[u16]) -> i32 { ["normal", "bottom-up", "left-up", "right-up"].iter().position(|side| side.encode_utf16().eq(name.iter().copied())).map_or(0, |i| i as i32 + 1) }

/// `side` is what the sensor says: 1 if the top of the screen is up, 2 the bottom, 3 the left and 4 the right side. With 5 and 6
/// the screen itself looks up or down, and with 0 nobody knows. The kernel's helpers already count from the screen, not from
/// the case it is built into.
pub fn turn(follows_turns: bool, side: i32) -> Turn {
    match side {
        _ if !follows_turns => Turn::Chosen,
        0 => Turn::Chosen,
        1 => Turn::Quarters(0),
        2 => Turn::Quarters(2),
        3 => Turn::Quarters(1),
        4 => Turn::Quarters(3),
        _ => Turn::Stay,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLET: Screen = Screen { is_internal: true, is_enabled: true, is_on: true, follows_light: true, turns: 1 };

    #[test]
    fn sensors() {
        let external = Screen { is_internal: false, turns: 2, ..TABLET };
        assert!(follows_turns(&[external, TABLET], true) && !follows_turns(&[external, TABLET], false) && !follows_turns(&[external], true));
        assert!(follows_turns(&[Screen { turns: 2, ..TABLET }], false) && !follows_turns(&[Screen { turns: 0, ..TABLET }], true));
        // Only the first one counts, unless it is switched off.
        let dark = Screen { is_on: false, ..TABLET };
        assert!(!follows_turns(&[dark, TABLET], true) && follows_turns(&[Screen { is_enabled: false, ..TABLET }, TABLET], true));
        assert!(follows_light(&[dark, external]) && !follows_light(&[dark, Screen { is_enabled: false, ..TABLET }, Screen { follows_light: false, ..TABLET }]));
    }

    #[test]
    fn turns() {
        assert_eq!([1, 3, 2, 4].map(|side| turn(true, side)), [0, 1, 2, 3].map(Turn::Quarters));
        assert_eq!([0, 5, 6].map(|side| turn(true, side)), [Turn::Chosen, Turn::Stay, Turn::Stay]);
        assert_eq!([0, 1, 5].map(|side| turn(false, side)), [Turn::Chosen; 3]);
        assert_eq!(["normal", "bottom-up", "left-up", "right-up", "undefined", "", "Normal"].map(|name| side(&name.encode_utf16().collect::<Vec<_>>())), [1, 2, 3, 4, 0, 0, 0]);
    }
}
