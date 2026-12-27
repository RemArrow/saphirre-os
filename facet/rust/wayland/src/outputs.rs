// SPDX-FileCopyrightText: 2008 Helio Chissini de Castro <helio@kde.org>
// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2021 Méven Car <meven.car@enioka.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a program may change about the screens, and how it hears what they can do.

/// The scale that comes out of a wish. Fractional scales only have steps of 1/120, and with the same steps everywhere most
/// of what the protocol's numbers lose doesn't matter.
pub fn scale(wish: f64) -> Option<f64> {
    let scale = (wish * 120.0).round() / 120.0;
    (scale > 0.0).then_some(scale)
}

/// Settings that are one of a few numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setting {
    /// In percent
    Overscan,
    AdaptiveSync,
    RgbRange,
    AutoRotation,
    ColorPowerTradeoff,
    Edr,
    /// How much the panel may save by making the picture darker
    PowerSaving,
}

impl Setting {
    pub fn from_number(number: u32) -> Option<Setting> {
        use Setting::*;
        [Overscan, AdaptiveSync, RgbRange, AutoRotation, ColorPowerTradeoff, Edr, PowerSaving].get(number as usize).copied()
    }

    pub fn allows(self, value: u32) -> bool {
        value
            <= match self {
                Setting::Overscan => 100,
                Setting::AdaptiveSync | Setting::RgbRange | Setting::AutoRotation => 2,
                Setting::ColorPowerTradeoff | Setting::Edr => 1,
                Setting::PowerSaving => 4,
            }
    }
}

/// Where the colors of a screen are described: sRGB, a profile, or the screen itself, which is also the answer to unknown
/// numbers.
pub fn color_source(number: u32) -> u32 { number.min(2) }

/// How a screen is turned, in Wayland's order. Unknown numbers mean not at all.
pub fn transform(number: i32) -> u32 { u32::try_from(number).ok().filter(|number| *number < 8).unwrap_or(0) }

/// Somebody knows better than the screen how bright it gets. -1 stands for leaving it to the screen; nothing else is that
/// dark.
pub fn brightness_is_wrong(wish: i32) -> bool { wish != -1 && wish < 50 }

/// The compositor counts more abilities than the protocol, which leaves out two in between.
pub fn abilities(flags: u32) -> u32 { (flags >> 1 & 0x7f) | (flags >> 2 & 0x3ff80) }

/// Why a configuration is refused as a whole.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Fault {
    #[default]
    None,
    AllDisabled,
    MirrorsItself,
    EmptyMode,
    ModeWithoutRefresh,
    TooNegative,
    Negative,
    TooLarge,
}

/// What is wrong with a mode that a program made up.
pub fn mode_fault(width: i32, height: i32, refresh: u32) -> Fault {
    if width <= 0 || height <= 0 {
        Fault::EmptyMode
    } else if refresh == 0 {
        Fault::ModeWithoutRefresh
    } else {
        Fault::None
    }
}

/// A screen the way it would be, as far as somebody could be wrong about it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wish {
    pub enabled: bool,
    pub mirrors_itself: bool,
    /// Of the first of its new modes that isn't right
    pub mode: Fault,
    /// Where it was put, if somebody moved it
    pub position: Option<(i32, i32)>,
}

const FAR: i32 = 1_000_000;

/// KScreen moves disabled screens to negative positions, to remember where they were next to the others. So those are
/// only refused far away.
fn position_fault(enabled: bool, (x, y): (i32, i32)) -> Fault {
    let below = |limit| x < limit || y < limit;
    if !enabled && below(-FAR) {
        Fault::TooNegative
    } else if enabled && below(0) {
        Fault::Negative
    } else if x > FAR || y > FAR {
        Fault::TooLarge
    } else {
        Fault::None
    }
}

/// The first fault, and which screen it's about.
pub fn check(wishes: &[Wish]) -> (Fault, usize) {
    if !wishes.iter().any(|wish| wish.enabled) {
        return (Fault::AllDisabled, 0);
    }
    let faults = |wish: &Wish| {
        let mirror = if wish.mirrors_itself { Fault::MirrorsItself } else { Fault::None };
        let position = wish.position.map_or(Fault::None, |position| position_fault(wish.enabled, position));
        [mirror, wish.mode, position].into_iter().find(|fault| *fault != Fault::None)
    };
    wishes.iter().enumerate().find_map(|(i, wish)| faults(wish).map(|fault| (fault, i))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales() {
        assert_eq!(scale(1.25), Some(1.25));
        assert_eq!(scale(1.2578125), Some(151.0 / 120.0));
        assert_eq!(scale(1.0 / 256.0), None); // rounds to nothing
        assert_eq!((scale(0.0), scale(-1.0)), (None, None));
    }

    #[test]
    fn numbers() {
        assert!(Setting::Overscan.allows(100) && !Setting::Overscan.allows(101));
        assert!(Setting::AutoRotation.allows(2) && !Setting::AutoRotation.allows(3));
        assert!(!Setting::Edr.allows(2) && !Setting::PowerSaving.allows(5) && !Setting::PowerSaving.allows(u32::MAX));
        assert_eq!((Setting::from_number(6), Setting::from_number(7)), (Some(Setting::PowerSaving), None));
        assert_eq!([0, 1, 2, 3, u32::MAX].map(color_source), [0, 1, 2, 2, 2]);
        assert_eq!([0, 7, 8, -1, i32::MIN].map(transform), [0, 7, 0, 0, 0]);
        assert_eq!([-1, 50, 49, 0, -2].map(brightness_is_wrong), [false, false, true, true, true]);
    }

    #[test]
    fn what_a_screen_can_do() {
        assert_eq!(abilities(1 | 1 << 8), 0); // turning it off and tearing are nobody's business
        assert_eq!((abilities(1 << 1), abilities(1 << 7), abilities(1 << 9), abilities(1 << 19)), (1, 1 << 6, 1 << 7, 1 << 17));
        assert_eq!(abilities(u32::MAX), 0x3ffff);
    }

    #[test]
    fn faults_in_order() {
        let fine = Wish { enabled: true, position: Some((0, FAR)), ..Wish::default() };
        assert_eq!(check(&[fine]), (Fault::None, 0));
        assert_eq!(check(&[]), (Fault::AllDisabled, 0));
        assert_eq!(check(&[Wish { enabled: false, mirrors_itself: true, ..fine }]), (Fault::AllDisabled, 0));
        let bad = Wish { mirrors_itself: true, mode: Fault::EmptyMode, position: Some((-1, 0)), ..fine };
        assert_eq!(check(&[fine, bad]), (Fault::MirrorsItself, 1));
        assert_eq!(check(&[Wish { mirrors_itself: false, ..bad }, bad]), (Fault::EmptyMode, 0));
        assert_eq!(check(&[Wish { mirrors_itself: false, mode: Fault::None, ..bad }]), (Fault::Negative, 0));
    }

    #[test]
    fn positions() {
        assert_eq!(position_fault(false, (-FAR, 5)), Fault::None);
        assert_eq!(position_fault(false, (5, -FAR - 1)), Fault::TooNegative);
        assert_eq!(position_fault(true, (FAR + 1, -1)), Fault::Negative);
        assert_eq!(position_fault(false, (FAR + 1, -1)), Fault::TooLarge);
    }

    #[test]
    fn made_up_modes() {
        assert_eq!(mode_fault(0, 5, 0), Fault::EmptyMode);
        assert_eq!(mode_fault(-1, 5, 60000), Fault::EmptyMode);
        assert_eq!((mode_fault(1, 1, 0), mode_fault(1, 1, 1)), (Fault::ModeWithoutRefresh, Fault::None));
    }
}
