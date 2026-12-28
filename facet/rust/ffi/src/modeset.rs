// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Out;
use facet_card::modeset::{self, Metadata, Wishes};
use facet_card::offer::{Names, Offer, Plan};
use facet_card::picture::{self, Picture};
use facet_color::Colorimetry;

#[unsafe(no_mangle)]
extern "C" fn facet_modeset_plan(offers: &[Offer; 15], wishes: &mut Wishes) -> Plan { modeset::plan(offers, wishes) }

#[unsafe(no_mangle)]
extern "C" fn facet_modeset_underscan(width: i32, height: i32, overscan: &mut u32) -> u32 { modeset::underscan(width, height, overscan) }

#[unsafe(no_mangle)]
extern "C" fn facet_modeset_metadata(colors: &Colorimetry, average_luminance: f64, min_luminance: f64) -> Metadata {
    modeset::metadata(colors, average_luminance, min_luminance)
}

#[unsafe(no_mangle)]
extern "C" fn facet_picture_plan(offers: &[Offer; 11], picture: &Picture) -> Plan { picture::plan(offers, picture) }

#[unsafe(no_mangle)]
extern "C" fn facet_picture_turned(transform: u32) -> u64 { picture::turned(transform) }

#[unsafe(no_mangle)]
extern "C" fn facet_property_names(bits: bool) -> Names { Names::new(bits) }

#[unsafe(no_mangle)]
extern "C" fn facet_property_learn(names: &mut Names, ours: usize, driver: u64) { names.learn(ours, driver); }

#[unsafe(no_mangle)]
extern "C" fn facet_property_has(names: &Names, ours: u64) -> bool { names.has(ours) }

#[unsafe(no_mangle)]
extern "C" fn facet_property_to_driver(names: &Names, ours: u64) -> u64 { names.to_driver(ours) }

#[unsafe(no_mangle)]
extern "C" fn facet_property_from_driver(names: &Names, driver: u64, ours: &mut Out<u64>) -> bool { names.from_driver(driver).map(|value| ours.write(value)).is_some() }
