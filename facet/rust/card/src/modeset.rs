// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What to tell the driver when a screen gets another mode, or anything else that isn't about single pictures.
use crate::offer::{Offer, Plan, Refusal};
use facet_color::Colorimetry;

pub const CRTC: u32 = 0;
pub const RGB_RANGE: u32 = 1;
pub const LINK_STATUS: u32 = 2;
pub const OVERSCAN: u32 = 3;
pub const UNDERSCAN: u32 = 4;
pub const UNDERSCAN_VERTICAL: u32 = 5;
pub const UNDERSCAN_HORIZONTAL: u32 = 6;
pub const MAX_BITS: u32 = 7;
pub const HDR_METADATA: u32 = 8;
pub const BACKLIGHT_SAVING: u32 = 9;
pub const COLORSPACE: u32 = 10;
pub const SCALING: u32 = 11;
pub const SHARPNESS: u32 = 12;
pub const ACTIVE: u32 = 13;
pub const MODE: u32 = 14;
/// All of these have offers. This last one isn't a property: whatever changes colours before the planes are put together
/// gets switched off.
pub const PLAIN_COLORS: u32 = 15;

const LINK_IS_GOOD: u64 = 0;
const DEFAULT_COLORS: u64 = 0;
const BT2020_RGB: u64 = 3;
const NO_SCALING: u64 = 0;
const FULL_ASPECT: u64 = 3;

/// What the screen should be like.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Wishes {
    pub crtc: u32,
    /// Automatic, full or limited, with the same numbers as in the driver's names.
    pub rgb_range: u32,
    pub overscan: u32,
    pub max_bits: u32,
    pub width: i32,
    pub height: i32,
    pub hdr: bool,
    pub wide_color: bool,
    /// Correct colours are more important than power.
    pub accurate: bool,
    pub internal: bool,
    /// The mode is not one of the screen, and the user didn't ask for it by its numbers.
    pub made_up: bool,
    /// From 0 to 4.
    pub backlight_saving: u32,
    /// Below 0 if there is none.
    pub forced_scaling: i32,
    pub sharpness: f64,
}

/// Like that of C++, which says something for limits that are the wrong way around too.
fn clamp<T: PartialOrd>(value: T, low: T, high: T) -> T {
    if value < low {
        low
    } else if high < value {
        high
    } else {
        value
    }
}

/// How wide the border is on the left and right, for a height that may get smaller for it.
pub fn underscan(width: i32, height: i32, overscan: &mut u32) -> u32 {
    let ratio = width as f32 / height as f32;
    let border = (*overscan as f32 * ratio) as u32;
    if border <= 128 {
        return border;
    }
    // Overscan only goes from 0 to 100, so the values from 101 to 128 are cut off.
    *overscan = (128.0 / ratio) as u32;
    128
}

/// The overscan in `wishes` becomes the one that the driver gets.
pub fn plan(offers: &[Offer; 15], wishes: &mut Wishes) -> Plan {
    let offer = |property: u32| &offers[property as usize];
    let mut plan = Plan::default();
    plan.say(CRTC, wishes.crtc.into());
    if offer(RGB_RANGE).there {
        plan.name(RGB_RANGE, wishes.rgb_range.into());
    }
    if offer(LINK_STATUS).there {
        plan.name(LINK_STATUS, LINK_IS_GOOD);
    }
    if offer(OVERSCAN).there {
        plan.say(OVERSCAN, wishes.overscan.into());
    } else if offer(UNDERSCAN).there {
        let border = underscan(wishes.width, wishes.height, &mut wishes.overscan);
        plan.name(UNDERSCAN, u64::from(wishes.overscan != 0));
        plan.say(UNDERSCAN_VERTICAL, wishes.overscan.into());
        plan.say(UNDERSCAN_HORIZONTAL, border.into());
    }
    let bits = offer(MAX_BITS);
    if bits.there {
        plan.say(MAX_BITS, clamp(wishes.max_bits, bits.min as u32, bits.max as u32).into());
    }
    if offer(HDR_METADATA).there {
        plan.say(HDR_METADATA, wishes.hdr.into());
    } else if wishes.hdr {
        return plan.refused(Refusal::Hdr);
    }
    // Saving power with the backlight makes colours less accurate. The driver's names start with one more, for programs
    // that set the level without the compositor.
    let saving = if wishes.accurate { 0 } else { wishes.backlight_saving };
    if offer(BACKLIGHT_SAVING).there && offer(BACKLIGHT_SAVING).has(u64::from(saving) + 1) {
        plan.name(BACKLIGHT_SAVING, u64::from(saving) + 1);
    }
    let colors = offer(COLORSPACE);
    if wishes.wide_color {
        if !colors.there || !colors.has(BT2020_RGB) {
            return plan.refused(Refusal::WideColor);
        }
        plan.name(COLORSPACE, BT2020_RGB);
    } else if colors.there {
        plan.name(COLORSPACE, DEFAULT_COLORS);
    }
    let scaling = offer(SCALING);
    if scaling.there {
        let wanted = match u64::try_from(wishes.forced_scaling) {
            Ok(forced) => forced,
            Err(_) if wishes.internal && wishes.made_up => FULL_ASPECT,
            Err(_) => NO_SCALING,
        };
        if let Some(mode) = [wanted, NO_SCALING].into_iter().find(|mode| scaling.has(*mode)) {
            plan.name(SCALING, mode);
        }
    }
    plan.say(ACTIVE, 1);
    plan.say(MODE, 0);
    plan.say(PLAIN_COLORS, 0);
    let sharpness = offer(SHARPNESS);
    if sharpness.there {
        let max = sharpness.max as i32;
        plan.say(SHARPNESS, clamp((wishes.sharpness * f64::from(max)).round() as i32, 0, max) as u64);
    }
    plan
}

/// What a screen is told about pictures with a high dynamic range, as the kernel wants it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metadata {
    /// 2 for the perceptual quantizer.
    curve: u8,
    kind: u8,
    /// Red, green, blue and white, in steps of 0.00002.
    colors: [[u16; 2]; 4],
    max_luminance: u16,
    /// In steps of 0.0001 nits.
    min_luminance: u16,
    max_content: u16,
    max_average: u16,
}

pub fn metadata(colors: &Colorimetry, average_luminance: f64, min_luminance: f64) -> Metadata {
    let short = |value: f64| value.round() as i64 as u16;
    let color = |color: facet_color::Xyz| {
        let at = color.to_xy_y();
        [at.x, at.y].map(|value| short(f64::from(value as f32) / 0.00002))
    };
    let average = short(average_luminance);
    Metadata {
        curve: 2,
        kind: 0,
        colors: [colors.red, colors.green, colors.blue, colors.white].map(color),
        max_luminance: average,
        min_luminance: short(min_luminance * 10000.0),
        max_content: average,
        max_average: average,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offer::Step;

    const ALL: Offer = Offer { there: true, fixed: false, bits: false, names: 0xff, min: 6, max: 12 };
    const WISHES: Wishes = Wishes {
        crtc: 40,
        rgb_range: 0,
        overscan: 0,
        max_bits: 10,
        width: 1920,
        height: 1080,
        hdr: false,
        wide_color: false,
        accurate: false,
        internal: false,
        made_up: false,
        backlight_saving: 0,
        forced_scaling: -1,
        sharpness: 0.0,
    };

    fn value(plan: &Plan, property: u32) -> Option<u64> { plan.steps().iter().find(|step| step.property == property).map(|step| step.value) }

    #[test]
    fn a_driver_without_anything() {
        let plan = plan(&[Offer::default(); 15], &mut WISHES.clone());
        let say = |property, value| Step { property, named: false, value };
        assert_eq!(plan.steps(), [say(CRTC, 40), say(ACTIVE, 1), say(MODE, 0), say(PLAIN_COLORS, 0)]);
        assert_eq!(plan.refusal(), Refusal::None);
    }

    #[test]
    fn everything_at_once_fits() {
        let mut offers = [ALL; 15];
        offers[OVERSCAN as usize].there = false;
        let mut wishes = Wishes { hdr: true, wide_color: true, sharpness: 0.5, ..WISHES };
        assert_eq!(plan(&offers, &mut wishes).steps().len(), 15);
        assert_eq!(value(&plan(&offers, &mut wishes), SHARPNESS), Some(6));
        assert_eq!(value(&plan(&offers, &mut wishes), COLORSPACE), Some(BT2020_RGB));
    }

    #[test]
    fn refusals() {
        let mut offers = [ALL; 15];
        offers[COLORSPACE as usize].names = 1;
        let refused = plan(&offers, &mut Wishes { wide_color: true, ..WISHES });
        assert_eq!(refused.refusal(), Refusal::WideColor);
        assert_eq!(value(&refused, ACTIVE), None);
        offers[HDR_METADATA as usize].there = false;
        assert_eq!(plan(&offers, &mut Wishes { hdr: true, ..WISHES }).refusal(), Refusal::Hdr);
    }

    #[test]
    fn borders_stay_within_128() {
        let mut overscan = 50;
        assert_eq!((underscan(1920, 1080, &mut overscan), overscan), (88, 50));
        overscan = 100;
        assert_eq!((underscan(1920, 1080, &mut overscan), overscan), (128, 72));
    }

    #[test]
    fn saving_power_with_the_backlight() {
        let six = Offer { names: 0b11_1111, ..ALL }; // there are no more names
        let level = |saving, accurate| value(&plan(&[six; 15], &mut Wishes { backlight_saving: saving, accurate, ..WISHES }), BACKLIGHT_SAVING);
        assert_eq!(level(4, false), Some(5));
        assert_eq!(level(4, true), Some(1));
        assert_eq!(level(5, false), None);
    }

    #[test]
    fn scaling() {
        let mode = |names, wishes: Wishes| value(&plan(&[Offer { names, ..ALL }; 15], &mut wishes.clone()), SCALING);
        let made_up = Wishes { internal: true, made_up: true, ..WISHES };
        assert_eq!(mode(0b1111, WISHES), Some(NO_SCALING));
        assert_eq!(mode(0b1111, made_up), Some(FULL_ASPECT));
        assert_eq!(mode(0b0111, made_up), Some(NO_SCALING));
        assert_eq!(mode(0b1111, Wishes { forced_scaling: 2, ..made_up }), Some(2));
        assert_eq!(mode(0b1000, WISHES), None);
    }

    #[test]
    fn what_a_screen_is_told_about_hdr() {
        let told = metadata(&Colorimetry::bt709(), 400.4, 0.05);
        assert_eq!(told.colors[3], [15635, 16450]);
        assert_eq!((told.max_luminance, told.min_luminance, told.max_content, told.max_average), (400, 500, 400, 400));
        assert_eq!(size_of::<Metadata>(), 26);
    }
}
