// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2020 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Temperatures, fans and voltages from libsensors. It knows how each board calls and scales them.
use crate::tree::Unit;
use std::ffi::{CStr, c_char, c_int, c_short, c_uint, c_void};
use std::ptr;

mod raw {
    use super::*;

    #[repr(C)]
    pub struct Chip {
        pub prefix: *const c_char,
        pub bus: c_short,
        pub number: c_short,
        pub address: c_int,
        pub path: *const c_char,
    }

    #[repr(C)]
    pub struct Feature {
        pub name: *const c_char,
        pub number: c_int,
        pub kind: c_uint,
        first: c_int,
        padding: c_int,
    }

    #[repr(C)]
    pub struct Part {
        name: *const c_char,
        pub number: c_int,
        kind: c_uint,
        mapping: c_int,
        flags: c_uint,
    }

    #[link(name = "sensors")]
    unsafe extern "C" {
        pub fn sensors_init(config: *mut c_void) -> c_int;
        pub fn sensors_get_detected_chips(like: *const Chip, next: *mut c_int) -> *const Chip;
        pub fn sensors_snprintf_chip_name(text: *mut c_char, size: usize, chip: *const Chip) -> c_int;
        pub fn sensors_get_features(chip: *const Chip, next: *mut c_int) -> *const Feature;
        pub fn sensors_get_subfeature(chip: *const Chip, feature: *const Feature, kind: c_uint) -> *const Part;
        pub fn sensors_get_label(chip: *const Chip, feature: *const Feature) -> *mut c_char;
        pub fn sensors_get_value(chip: *const Chip, part: c_int, value: *mut f64) -> c_int;
    }

    /// The start of the C library's structure. More follows.
    #[repr(C)]
    pub struct Numbers {
        pub point: *const c_char,
        pub group: *const c_char,
    }

    unsafe extern "C" {
        pub fn free(memory: *mut c_void);
        pub fn setlocale(category: c_int, name: *const c_char) -> *const c_char;
        pub fn localeconv() -> *const Numbers;
    }
}

pub struct Chip {
    pub prefix: String,
    pub name: String,
    pub address: i32,
    pub features: Vec<Feature>,
}

/// Its value can be read as long as the program runs.
#[derive(Clone, Copy)]
pub struct Meter {
    chip: *const raw::Chip,
    part: c_int,
}

// SAFETY: libsensors only reads its list of chips after `chips` has made it, and that happens once.
unsafe impl Send for Meter {}

impl Meter {
    pub fn read(&self) -> Option<f64> {
        let mut value = 0.;
        // SAFETY: the chip comes from libsensors and stays until the program ends.
        (unsafe { raw::sensors_get_value(self.chip, self.part, &raw mut value) } == 0).then_some(value)
    }
}

#[derive(Clone)]
pub struct Feature {
    /// Like temp1.
    pub id: String,
    pub label: String,
    pub unit: Unit,
    pub min: f64,
    pub max: f64,
    pub meter: Meter,
}

/// # Safety
/// `s` is null, or a string that stays until this returns.
unsafe fn text(s: *const c_char) -> String { if s.is_null() { String::new() } else { unsafe { CStr::from_ptr(s) }.to_string_lossy().into() } }

/// Which numbers to use for the value, the minimum and the maximum: the first of each that exists.
fn parts(kind: c_uint) -> Option<(Unit, [&'static [c_uint]; 3])> {
    Some(match kind {
        0 => (Unit::Volt, [&[0], &[3, 1], &[4, 2]]),
        1 => (Unit::Rpm, [&[0], &[1], &[2]]),
        2 => (Unit::Celsius, [&[0], &[6, 3], &[7, 4, 1]]),
        3 => (Unit::Watt, [&[3, 0], &[], &[9, 8]]),
        4 => (Unit::WattHour, [&[0], &[], &[]]),
        5 => (Unit::Ampere, [&[0], &[3, 1], &[4, 2]]),
        6 => (Unit::Percent, [&[0], &[], &[]]),
        _ => return None,
    })
}

/// What the user's country puts before the digits after the comma, and between thousands.
pub fn separators() -> (String, String) {
    const NUMERIC: c_int = 1;
    // SAFETY: nothing else in this program looks at the C library's locale, and the texts are copied at once.
    unsafe {
        raw::setlocale(NUMERIC, c"".as_ptr());
        let (point, group) = raw::localeconv().as_ref().map(|n| (text(n.point), text(n.group))).unwrap_or_default();
        // Rust's own numbers don't depend on it, but those of libsensors do.
        raw::setlocale(NUMERIC, c"C".as_ptr());
        (if point.is_empty() { ".".into() } else { point }, group)
    }
}

/// To be called once.
pub fn chips() -> Vec<Chip> {
    let mut all = Vec::new();
    // SAFETY: as described in sensors.h. Everything it returns belongs to it, except the label.
    unsafe {
        if raw::sensors_init(ptr::null_mut()) != 0 {
            return all;
        }
        let mut next = 0;
        while let Some(chip) = raw::sensors_get_detected_chips(ptr::null(), &raw mut next).as_ref() {
            let mut name = [0u8; 256];
            raw::sensors_snprintf_chip_name(name.as_mut_ptr().cast(), name.len(), chip);
            let name = CStr::from_bytes_until_nul(&name).map(|n| n.to_string_lossy().trim().to_owned()).unwrap_or_default();
            let (mut features, mut next) = (Vec::new(), 0);
            while let Some(feature) = raw::sensors_get_features(chip, &raw mut next).as_ref() {
                let Some((unit, [value, min, max])) = parts(feature.kind) else { continue };
                let meter = |kind: &c_uint| Some(Meter { chip, part: raw::sensors_get_subfeature(chip, feature, feature.kind << 8 | kind).as_ref()?.number });
                let limit = |kinds: &[c_uint]| kinds.iter().find_map(|k| meter(k)?.read()).unwrap_or(0.);
                let Some(meter) = value.iter().find_map(meter) else { continue };
                let label = raw::sensors_get_label(chip, feature);
                features.push(Feature { id: text(feature.name), label: text(label), unit, min: limit(min), max: limit(max), meter });
                raw::free(label.cast());
            }
            all.push(Chip { prefix: text(chip.prefix), name, address: chip.address, features });
        }
    }
    all
}
