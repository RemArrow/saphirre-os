// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a screen can do, how bright it is, and which colours it gets.
use facet_color::{Kind, TransferFunction};

/// What is known about a screen and what it hangs on.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts {
    /// The driver can make the picture smaller.
    pub overscan: bool,
    pub vrr: bool,
    pub tearing: bool,
    pub rgb_range: bool,
    /// The screen and the driver know BT.2020.
    pub wide_color: bool,
    /// The user wants that, even with a driver that is known to do it wrong.
    pub insists: bool,
    /// The screen knows the perceptual quantizer, and the driver can tell it about that.
    pub hdr: bool,
    pub internal: bool,
    /// There is a sensor for how it is held.
    pub can_turn: bool,
    /// There is a sensor for how bright the room is.
    pub can_adapt: bool,
    /// HDR is on.
    pub hdr_on: bool,
    /// Its brightness can be set, and maybe only with DDC/CI.
    pub backlight: bool,
    pub ddc: bool,
    pub ddc_found: bool,
    pub software_brightness: bool,
    /// It says which colours it has.
    pub own_colors: bool,
    pub max_bits: bool,
    pub sharpness: bool,
    pub backlight_saving: bool,
    pub driver: Driver,
}

/// The version is that of the kernel for Intel, and that of the driver for NVIDIA.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Driver {
    pub maker: Maker,
    pub version: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Maker {
    #[default]
    Other,
    Intel,
    Nvidia,
}

// The bits of BackendOutput::Capability
const POWER: u32 = 1;
const OVERSCAN: u32 = 1 << 1;
const VRR: u32 = 1 << 2;
const RGB_RANGE: u32 = 1 << 3;
const HDR: u32 = 1 << 4;
const WIDE_COLOR: u32 = 1 << 5;
const TURNS: u32 = 1 << 6;
const PROFILE: u32 = 1 << 7;
const TEARING: u32 = 1 << 8;
const BRIGHTNESS: u32 = 1 << 9;
const OWN_COLORS: u32 = 1 << 10;
const DDC: u32 = 1 << 11;
const MAX_BITS: u32 = 1 << 12;
const EXTENDED_RANGE: u32 = 1 << 13;
const SHARPNESS: u32 = 1 << 14;
const CUSTOM_MODES: u32 = 1 << 15;
const AUTOMATIC_BRIGHTNESS: u32 = 1 << 16;
const HDR_PROFILE: u32 = 1 << 17;
const BACKLIGHT_SAVING: u32 = 1 << 18;
const CAN_BE_OFF: u32 = 1 << 19;

pub fn capabilities(facts: &Facts) -> u32 {
    let new_enough = match facts.driver.maker {
        Maker::Other => true,
        Maker::Intel => facts.insists || facts.driver.version >= [6, 11, 0],
        Maker::Nvidia => facts.insists || facts.driver.version >= [565, 57, 1],
    };
    let wide_color = facts.wide_color && new_enough;
    let hdr = facts.hdr && wide_color;
    let brightness = facts.hdr_on || facts.backlight || facts.software_brightness;
    // Changing the brightness too often with DDC/CI can cause problems on some screens.
    let delicate = !facts.hdr_on && facts.backlight && facts.ddc;
    let all = [
        (true, POWER | PROFILE | HDR_PROFILE | CUSTOM_MODES | CAN_BE_OFF),
        (facts.overscan, OVERSCAN),
        (facts.vrr, VRR),
        (facts.rgb_range, RGB_RANGE),
        (hdr, HDR),
        (wide_color, WIDE_COLOR),
        (facts.internal && facts.can_turn, TURNS),
        (facts.tearing, TEARING),
        (brightness, BRIGHTNESS),
        (facts.own_colors, OWN_COLORS),
        (facts.ddc_found, DDC),
        (facts.max_bits, MAX_BITS),
        (facts.backlight && facts.internal && !hdr, EXTENDED_RANGE),
        (facts.sharpness, SHARPNESS),
        (brightness && facts.can_adapt && !delicate, AUTOMATIC_BRIGHTNESS),
        (facts.backlight_saving, BACKLIGHT_SAVING),
    ];
    all.iter().filter(|(there, _)| *there).fold(0, |bits, (_, bit)| bits | bit)
}

/// How a picture gets to the screen, with the numbers of PresentationMode.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presentation {
    Vsync,
    Adaptive,
    Tearing,
    AdaptiveTearing,
}

/// What to try, one after the other, until something works. `others` means that there is more to show than the primary
/// plane.
pub fn attempts(wanted: Presentation, others: bool) -> impl Iterator<Item = Presentation> {
    use Presentation::*;
    let first = match wanted {
        // The kernel refuses to tear if anything but the primary plane changes, so the pointer has to leave its own first.
        AdaptiveTearing if others => Adaptive,
        Tearing if others => Vsync,
        _ => wanted,
    };
    // Tearing can fail for many reasons, VRR shouldn't.
    let second = (wanted == AdaptiveTearing).then_some(Adaptive);
    let last = (wanted != Vsync).then_some(Vsync);
    [Some(first), second, last].into_iter().flatten()
}

/// How much light a laptop's screen gives at the lowest brightness, compared to the highest one. It's a rough estimate from
/// a Framework 13. The less accurate it is, the more the screen flickers while its backlight changes.
const DARKEST: f64 = 0.04;

/// How much brighter than white something can get when the backlight goes up for it.
pub fn headroom(brightness: f64) -> f64 {
    let possible = (1.0 + DARKEST) / (DARKEST + brightness);
    // HDR videos shouldn't take the whole battery, or hurt the eyes.
    // TODO make it a setting, and/or dependent on the power management state?
    if 3.0 < possible { 3.0 } else { possible }
}

/// Where the backlight has to be, so that white looks the same with that headroom.
pub fn backlight(brightness: f64, headroom: f64) -> f64 { (DARKEST + brightness) * headroom - DARKEST }

/// A number that may be missing.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Maybe {
    pub there: bool,
    pub value: f64,
}

impl Maybe {
    fn or(self, other: f64) -> f64 { if self.there { self.value } else { other } }
}

/// Where the colours of a screen come from.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Srgb,
    Profile,
    Screen,
}

/// What the user wants, and what a profile and the screen say about how bright it is.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Wanted {
    pub hdr: bool,
    pub wide_color: bool,
    pub backlight: bool,
    pub ddc: bool,
    pub software_brightness: bool,
    /// There is a profile.
    pub profile: bool,
    pub source: Source,
    pub brightness: f64,
    pub dimming: f64,
    pub headroom: f64,
    pub possible_headroom: f64,
    /// How bright white should be with HDR.
    pub reference: f64,
    pub min: Maybe,
    pub average: Maybe,
    pub max: Maybe,
    pub profile_black: Maybe,
    pub profile_average: Maybe,
    pub profile_max: Maybe,
    pub screen_average: Maybe,
    pub screen_max: Maybe,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Bt709,
    /// The colours that the screen can show.
    Native,
    Bt2020,
}

/// What the colours for a screen mean. The colours that it can show are those of its source.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub source: Source,
    pub container: Container,
    pub curve: TransferFunction,
    pub reference: f64,
    pub min: f64,
    pub average: f64,
    pub max: f64,
}

pub fn look(wanted: &Wanted) -> Look {
    let mut factor = if !wanted.backlight && wanted.software_brightness || wanted.hdr { wanted.brightness } else { 1.0 };
    if !wanted.backlight || wanted.ddc || wanted.hdr {
        factor *= wanted.dimming;
    }
    let source = match wanted.source {
        // There is no HDR without anything about the colours.
        Source::Srgb if wanted.hdr => Source::Screen,
        Source::Profile if !wanted.profile => if wanted.hdr { Source::Screen } else { Source::Srgb },
        // There's no profile for just more colours.
        Source::Profile if wanted.wide_color && !wanted.hdr => Source::Screen,
        source => source,
    };
    let (mut min, mut average, mut max) = (0.01, 200.0, 200.0);
    let mut white = max;
    let mut kind = Kind::Gamma22;
    match source {
        Source::Srgb => {}
        Source::Profile => {
            average = wanted.profile_average.or(average);
            max = if wanted.hdr { wanted.profile_max.or(average) } else { average };
            min = wanted.profile_black.or(0.0) * average;
            white = average;
        }
        Source::Screen if wanted.hdr => {
            kind = Kind::PerceptualQuantizer;
            // Not all screens show their darkest light for the minimum that they tell. So it's that of the curve, unless
            // the user says something else.
            min = wanted.min.or(kind.default_min());
            average = wanted.average.or(wanted.screen_average.or(wanted.reference));
            max = wanted.max.or(wanted.screen_max.or(800.0));
            white = wanted.reference;
        }
        // TODO get luminance values from EDID?
        Source::Screen => {}
    }
    let curve = match kind {
        Kind::Gamma22 if wanted.hdr => TransferFunction { kind, min, max },
        Kind::Gamma22 => TransferFunction { kind, min: min * wanted.headroom, max: max * wanted.headroom },
        _ => TransferFunction::new(kind),
    };
    Look {
        source,
        container: match source {
            Source::Srgb => Container::Bt709,
            _ if wanted.wide_color => Container::Bt2020,
            Source::Profile if wanted.hdr => Container::Bt709,
            _ => Container::Native,
        },
        curve,
        reference: 5.0 + (white - 5.0) * factor,
        min,
        average: average * wanted.possible_headroom,
        max: max * wanted.possible_headroom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Presentation::*;

    const NOTHING: u32 = POWER | PROFILE | HDR_PROFILE | CUSTOM_MODES | CAN_BE_OFF;

    #[test]
    fn a_screen_without_anything() {
        assert_eq!(capabilities(&Facts::default()), NOTHING);
        assert_eq!(NOTHING, 0b1010_1000_0000_1000_0001);
    }

    #[test]
    fn hdr_needs_wide_color() {
        let old = Driver { maker: Maker::Intel, version: [6, 10, 9] };
        let facts = Facts { hdr: true, wide_color: true, driver: old, ..Facts::default() };
        assert_eq!(capabilities(&facts), NOTHING);
        assert_eq!(capabilities(&Facts { insists: true, ..facts }), NOTHING | HDR | WIDE_COLOR);
        assert_eq!(capabilities(&Facts { driver: Driver { version: [6, 11, 0], ..old }, ..facts }), NOTHING | HDR | WIDE_COLOR);
        assert_eq!(capabilities(&Facts { driver: Driver { maker: Maker::Nvidia, version: [565, 57, 0] }, ..facts }), NOTHING);
        assert_eq!(capabilities(&Facts { wide_color: false, ..facts }), NOTHING);
    }

    #[test]
    fn no_automatic_brightness_with_ddc() {
        let facts = Facts { backlight: true, can_adapt: true, ..Facts::default() };
        assert_eq!(capabilities(&facts), NOTHING | BRIGHTNESS | AUTOMATIC_BRIGHTNESS);
        assert_eq!(capabilities(&Facts { ddc: true, ..facts }), NOTHING | BRIGHTNESS);
        assert_eq!(capabilities(&Facts { ddc: true, hdr_on: true, ..facts }), NOTHING | BRIGHTNESS | AUTOMATIC_BRIGHTNESS);
    }

    #[test]
    fn tearing_goes_first() {
        let tried = |wanted, others| attempts(wanted, others).collect::<Vec<_>>();
        assert_eq!(tried(Vsync, true), [Vsync]);
        assert_eq!(tried(Adaptive, false), [Adaptive, Vsync]);
        assert_eq!(tried(Tearing, false), [Tearing, Vsync]);
        assert_eq!(tried(AdaptiveTearing, false), [AdaptiveTearing, Adaptive, Vsync]);
        assert_eq!(tried(AdaptiveTearing, true), [Adaptive, Adaptive, Vsync]);
    }

    #[test]
    fn room_for_highlights() {
        assert_eq!(headroom(1.0), 1.0);
        assert_eq!(headroom(0.1), 3.0);
        assert_eq!(backlight(0.5, 1.0), 0.5);
    }

    #[test]
    fn where_colors_come_from() {
        let with = |source, profile, hdr, wide_color| {
            let look = look(&Wanted { source, profile, hdr, wide_color, reference: 200.0, ..Wanted::default() });
            (look.source, look.container)
        };
        assert_eq!(with(Source::Srgb, false, false, true), (Source::Srgb, Container::Bt709));
        assert_eq!(with(Source::Srgb, false, true, true), (Source::Screen, Container::Bt2020));
        assert_eq!(with(Source::Profile, false, false, false), (Source::Srgb, Container::Bt709));
        assert_eq!(with(Source::Profile, true, false, true), (Source::Screen, Container::Bt2020));
        assert_eq!(with(Source::Profile, true, true, false), (Source::Profile, Container::Bt709));
        assert_eq!(with(Source::Screen, false, false, false), (Source::Screen, Container::Native));
    }

    #[test]
    fn brightness_in_software() {
        let wanted = Wanted { software_brightness: true, brightness: 0.5, dimming: 0.5, headroom: 1.0, possible_headroom: 1.0, ..Wanted::default() };
        assert_eq!(look(&wanted).reference, 5.0 + 195.0 * 0.25);
        assert_eq!(look(&Wanted { backlight: true, ..wanted }).reference, 200.0);
        assert_eq!(look(&Wanted { backlight: true, ddc: true, ..wanted }).reference, 5.0 + 195.0 * 0.5);
    }
}
