// SPDX-FileCopyrightText: 2021 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What to tell the driver about a picture on a plane.
use crate::offer::{Offer, Plan, Refusal};

pub const ROTATION: u32 = 0;
pub const CRTC: u32 = 1;
pub const HOTSPOT_X: u32 = 2;
pub const HOTSPOT_Y: u32 = 3;
pub const ALPHA: u32 = 4;
pub const BLENDING: u32 = 5;
pub const HEIGHT: u32 = 6;
pub const DAMAGE: u32 = 7;
pub const COLOR_STEPS: u32 = 8;
pub const YUV_ENCODING: u32 = 9;
pub const YUV_RANGE: u32 = 10;
/// All of these have offers. The others aren't properties: the picture itself with its place, and finding out which of
/// the ways in which the plane can change colours fits. The latter may fail.
pub const BUFFER: u32 = 11;
pub const MATCH_COLORS: u32 = 12;

const PREMULTIPLIED: u64 = 1;
const NOT_TURNED: u64 = 1;
const FULL_RANGE: u64 = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Picture {
    pub crtc: u32,
    /// Numbers as in OutputTransform.
    pub transform: u32,
    pub hotspot_x: f64,
    pub hotspot_y: f64,
    pub height: i32,
    /// The plane doesn't have to change colours.
    pub plain: bool,
    pub full_range: bool,
    pub nvidia: bool,
    /// 0 for RGB, or BT.601, BT.709 or BT.2020.
    pub yuv: u32,
}

/// The kernel's bits for a transform. The kernel turns the other way around, and mirrors before that.
pub fn turned(transform: u32) -> u64 {
    const MIRRORED: u64 = 1 << 5;
    match transform {
        1 => 1 << 3,
        2 => 1 << 2,
        3 => 1 << 1,
        4 => 1 << 2 | MIRRORED,
        5 => 1 << 1 | MIRRORED,
        6 => NOT_TURNED | MIRRORED,
        7 => 1 << 3 | MIRRORED,
        _ => NOT_TURNED,
    }
}

pub fn plan(offers: &[Offer; 11], picture: &Picture) -> Plan {
    let offer = |property: u32| &offers[property as usize];
    let mut plan = Plan::default();
    let turned = turned(picture.transform);
    if offer(ROTATION).there && offer(ROTATION).has(turned) {
        plan.name(ROTATION, turned);
    } else if offer(ROTATION).there || turned != NOT_TURNED {
        return plan.refused(Refusal::Rotation);
    }
    plan.say(CRTC, picture.crtc.into());
    plan.say(BUFFER, 0);
    if offer(HOTSPOT_X).there && offer(HOTSPOT_Y).there {
        plan.say(HOTSPOT_X, picture.hotspot_x.round() as i64 as u64);
        plan.say(HOTSPOT_Y, picture.hotspot_y.round() as i64 as u64);
    }
    if offer(ALPHA).there {
        plan.say(ALPHA, offer(ALPHA).max);
    }
    if offer(BLENDING).there && offer(BLENDING).has(PREMULTIPLIED) {
        plan.name(BLENDING, PREMULTIPLIED);
    }
    if offer(HEIGHT).there && !offer(HEIGHT).fixed {
        plan.say(HEIGHT, i64::from(picture.height) as u64);
    }
    if offer(DAMAGE).there {
        plan.say(DAMAGE, 0);
    }
    if !picture.plain {
        plan.say(MATCH_COLORS, 0);
    } else if offer(COLOR_STEPS).there {
        plan.say(COLOR_STEPS, 0);
    }
    let (encoding, range) = (offer(YUV_ENCODING), offer(YUV_RANGE));
    if offer(COLOR_STEPS).there {
        // The steps do what the two properties for YUV are for.
        return plan;
    }
    if picture.yuv == 0 {
        if !picture.full_range {
            return plan.refused(Refusal::LimitedRgb);
        }
        // NVIDIA's own driver takes RGB for limited if nobody says anything, and then everything looks washed out. See
        // https://github.com/NVIDIA/open-gpu-kernel-modules/discussions/1105
        if picture.nvidia && range.there {
            plan.name(YUV_RANGE, FULL_RANGE);
        }
        return plan;
    }
    let wanted = (u64::from(picture.yuv - 1), u64::from(picture.full_range));
    if !encoding.there || !range.there || !encoding.has(wanted.0) || !range.has(wanted.1) {
        return plan.refused(Refusal::Yuv);
    }
    plan.name(YUV_ENCODING, wanted.0);
    plan.name(YUV_RANGE, wanted.1);
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Offer = Offer { there: true, fixed: false, bits: false, names: 0xff, min: 0, max: 0xffff };
    const PICTURE: Picture = Picture { crtc: 40, transform: 0, hotspot_x: 0.0, hotspot_y: 0.0, height: 0, plain: true, full_range: true, nvidia: false, yuv: 0 };

    fn told(offers: &[Offer; 11], picture: Picture) -> (Vec<(u32, u64)>, Refusal) {
        let plan = plan(offers, &picture);
        (plan.steps().iter().map(|step| (step.property, step.value)).collect(), plan.refusal())
    }
    fn offers(there: &[u32]) -> [Offer; 11] {
        let mut all = [Offer::default(); 11];
        there.iter().for_each(|property| all[*property as usize] = ALL);
        all
    }

    #[test]
    fn a_plane_that_can_do_nothing() {
        let none = offers(&[]);
        assert_eq!(told(&none, PICTURE), (vec![(CRTC, 40), (BUFFER, 0)], Refusal::None));
        assert_eq!(told(&none, Picture { transform: 1, ..PICTURE }).1, Refusal::Rotation);
        assert_eq!(told(&none, Picture { full_range: false, ..PICTURE }).1, Refusal::LimitedRgb);
        assert_eq!(told(&none, Picture { yuv: 1, ..PICTURE }).1, Refusal::Yuv);
    }

    #[test]
    fn everything_at_once_fits() {
        let mut all = [ALL; 11];
        all[COLOR_STEPS as usize].there = false;
        all[ROTATION as usize].bits = true;
        let (steps, refusal) = told(&all, Picture { plain: false, yuv: 3, hotspot_x: -1.5, ..PICTURE });
        assert_eq!((steps.len(), refusal), (12, Refusal::None));
        assert_eq!(steps[3], (HOTSPOT_X, -2i64 as u64));
        assert_eq!(steps[10..], [(YUV_ENCODING, 2), (YUV_RANGE, 1)]);
    }

    #[test]
    fn color_steps_replace_the_rest() {
        let (steps, refusal) = told(&offers(&[COLOR_STEPS]), Picture { yuv: 1, full_range: false, ..PICTURE });
        assert_eq!((steps.last(), refusal), (Some(&(COLOR_STEPS, 0)), Refusal::None));
    }

    #[test]
    fn turning_twice_the_other_way() {
        assert_eq!([0, 1, 2, 3].map(turned), [1, 8, 4, 2]);
        assert_eq!([6, 7, 4, 5].map(turned), [33, 40, 36, 34]);
        let some = Offer { bits: true, names: 0b100101, ..ALL };
        assert!(some.has(turned(6)) && some.has(turned(4)) && !some.has(turned(1)));
    }

    #[test]
    fn nvidia_is_told_about_rgb() {
        let picture = Picture { nvidia: true, ..PICTURE };
        assert_eq!(told(&offers(&[YUV_RANGE]), picture).0.last(), Some(&(YUV_RANGE, 1)));
        assert_eq!(told(&offers(&[YUV_RANGE]), PICTURE).0.last(), Some(&(BUFFER, 0)));
    }
}
