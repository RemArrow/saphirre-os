// SPDX-FileCopyrightText: 2010 Fredrik Höglund <fredrik@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which generation a graphics card belongs to, from its name.
use crate::Class;
use crate::text::{has, integer, is_word, numbers};

type Table = [(Class, &'static [&'static str])];

const RADEON: &Table = &[
    (Class::R100, &["R100", "RV100", "RS100"]),
    (Class::R200, &["RV200", "RS200", "R200", "RV250", "RS300", "RV280"]),
    (Class::R300, &["R300", "R350", "R360", "RV350", "RV370", "RV380"]),
    (Class::R400, &["R420", "R423", "R430", "R480", "R481", "RV410", "RS400", "RC410", "RS480", "RS482", "RS600", "RS690", "RS740"]),
    (Class::R500, &["RV515", "R520", "RV530", "R580", "RV560", "RV570"]),
    (Class::R600, &["R600", "RV610", "RV630", "RV670", "RV620", "RV635", "RS780", "RS880"]),
    (Class::R700, &["R700", "RV770", "RV730", "RV710", "RV740"]),
    // Evergreen is not a chip, but Mesa 7.9 says so.
    (Class::Evergreen, &["EVERGREEN", "CEDAR", "REDWOOD", "JUNIPER", "CYPRESS", "HEMLOCK", "PALM"]),
    (Class::NorthernIslands, &["SUMO", "BARTS", "TURKS", "CAICOS", "CAYMAN"]),
    (Class::SouthernIslands, &["TAHITI", "PITCAIRN", "VERDE", "OLAND", "HAINAN"]),
    (Class::SeaIslands, &["BONAIRE", "KAVERI", "KABINI", "HAWAII", "MULLINS"]),
    (Class::VolcanicIslands, &["TONGA", "TOPAZ", "FIJI", "CARRIZO", "STONEY"]),
    (Class::ArcticIslands, &["POLARIS10", "POLARIS11", "POLARIS12", "VEGAM"]),
    (Class::Vega, &["VEGA10", "VEGA12", "VEGA20", "RAVEN", "RENOIR", "ARCTURUS"]),
    (Class::Navi, &["NAVI10", "NAVI12", "NAVI14"]),
];

// See src/mesa/drivers/dri/intel/intel_context.c in old versions of Mesa.
const INTEL: &Table = &[
    (Class::I8xx, &["845G", "830M", "852GM/855GM", "865G"]),
    (Class::I915, &["915G", "E7221G", "945G", "Q33", "Q35", "G33", "965Q", "946GZ", "IGD"]),
    (Class::I965, &["965G", "G45/G43", "GM45", "Q45/Q43", "G41", "B43", "Ironlake"]),
    (Class::SandyBridge, &["Sandybridge", "SNB GT"]),
    (Class::IvyBridge, &["Ivybridge", "IVB GT"]),
    (Class::Haswell, &["Haswell", "HSW GT"]),
    (Class::BayTrail, &["BYT"]),
    (Class::Cherryview, &["CHV", "BSW"]),
    (Class::Broadwell, &["BDW GT"]),
    (Class::Skylake, &["SKL GT"]),
    (Class::ApolloLake, &["APL"]),
    (Class::KabyLake, &["KBL GT"]),
    (Class::WhiskeyLake, &["WHL GT"]),
    (Class::CometLake, &["CML GT"]),
    (Class::CannonLake, &["CNL GT"]),
    (Class::CoffeeLake, &["CFL GT"]),
    (Class::IceLake, &["ICL GT"]),
    (Class::TigerLake, &["TGL GT"]),
];

// Keep in step with https://docs.mesa3d.org/drivers/panfrost.html
const PANFROST: &Table =
    &[(Class::MaliT7xx, &["T720", "T760"]), (Class::MaliT8xx, &["T820", "T830", "T860", "T880"]), (Class::MaliGxx, &["G31", "G51", "G52", "G57", "G72", "G76"])];

const LIMA: &Table = &[(Class::Mali400, &["400"]), (Class::Mali450, &["450"]), (Class::Mali470, &["470"])];

/// The first generation with a name that occurs in the text.
fn named(text: &[u8], table: &Table) -> Option<Class> { table.iter().find(|(_, names)| names.iter().any(|name| has(text, name))).map(|(class, _)| *class) }

fn is_between(text: &[u8], oldest: Class, newest: Class) -> bool {
    RADEON.iter().any(|(class, names)| (oldest..=newest).contains(class) && names.iter().any(|name| has(text, name)))
}

pub(crate) fn intel(text: &[u8]) -> Class { named(text, INTEL).unwrap_or(Class::UnknownIntel) }

pub(crate) fn panfrost(text: &[u8]) -> Class { named(text, PANFROST).unwrap_or(Class::UnknownPanfrost) }

pub(crate) fn lima(text: &[u8]) -> Class { named(text, LIMA).unwrap_or(Class::UnknownLima) }

/// Whether Mesa's driver for the R600 up to Northern Islands runs this.
pub(crate) fn is_r600(text: &[u8]) -> bool {
    ["R6", "R7", "RV6", "RV7", "RS780", "RS880"].iter().any(|name| has(text, name)) || is_between(text, Class::Evergreen, Class::NorthernIslands)
}

/// Whether Mesa's driver for Southern Islands and newer runs this.
pub(crate) fn is_radeon_si(text: &[u8]) -> bool { is_between(text, Class::SouthernIslands, Class::Navi) }

pub(crate) fn radeon(text: &[u8]) -> Class {
    if let Some(class) = named(text, RADEON) {
        return class;
    }
    if let Some(model) = numbers(text, "HD ", 4..=4).next() {
        return match model.value {
            6250 | 6310 => Class::Evergreen, // Palm
            6000..7000 => Class::NorthernIslands,
            5000..6000 => Class::Evergreen,
            4000..5000 => Class::R700,
            2000..4000 => Class::R600,
            _ => Class::UnknownRadeon,
        };
    }
    if let Some(model) = numbers(text, "X", 3..=4).next() {
        return match model.value {
            1300.. => Class::R500,
            700..1000 | 1200.. => Class::R400,
            300..700 | 1000..1200 => Class::R300,
            _ => Class::UnknownRadeon,
        };
    }
    match numbers(text, "", 4..=4).find(|model| model.fresh && model.ends()).map(|model| model.value) {
        Some(7000..8000) => Class::R100,
        Some(8000..9500) => Class::R200,
        Some(9500..) => Class::R300,
        Some(2100) => Class::R400,
        _ => Class::UnknownRadeon,
    }
}

pub(crate) fn nvidia(text: &[u8]) -> Class {
    // NV and two hexadecimal digits. KWin takes a comma for one too, and then reads everything after the second character.
    let hex = |byte: u8| matches!(byte, b'0'..=b'9' | b',' | b'A'..=b'F');
    let code = |(start, window): (usize, &[u8])| {
        window.starts_with(b"NV")
            && hex(window[2])
            && hex(window[3])
            && (start == 0 || !is_word(text[start - 1]))
            && is_word(window[3]) != text.get(start + 4).is_some_and(|byte| is_word(*byte))
    };
    if text.windows(4).enumerate().any(code) {
        return match integer(&text[2..], 16).unwrap_or(0) & 0xf0 {
            0x00 | 0x10 => Class::Nv10,
            0x20 => Class::Nv20,
            0x30 => Class::Nv30,
            0x40 | 0x60 => Class::Nv40,
            0x50 | 0x80 | 0x90 | 0xa0 => Class::G80,
            _ => Class::UnknownNvidia,
        };
    }
    if has(text, "GeForce2") || has(text, "GeForce 256") {
        return Class::Nv10;
    }
    if has(text, "GeForce3") {
        return Class::Nv20;
    }
    if has(text, "GeForce4") {
        let small = ["MX 420", "MX 440", "MX 460", "MX 4000", "PCX 4300"].iter().any(|name| has(text, name));
        return if small { Class::Nv10 } else { Class::Nv20 };
    }
    // The first model with that many digits, which may have an M for mobile after them.
    let model = |kinds: &[&'static str], digits: usize| {
        let all = kinds.iter().flat_map(|kind| numbers(text, kind, digits..=digits));
        all.filter(|model| model.ends() || model.rest[0] == b'M').min_by_key(|model| model.start).map(|model| model.value)
    };
    if let Some(number) = model(&["GeForce ", "GeForce FX ", "GeForce PCX ", "GeForce Go "], 4) {
        return match number {
            ..6000 => Class::Nv30,
            6000..8000 => Class::Nv40,
            _ => Class::G80,
        };
    }
    match model(&["GeForce ", "GeForce G ", "GeForce GT ", "GeForce GTX ", "GeForce GTS "], 3) {
        Some(100..400) => Class::G80,
        Some(400..600) => Class::Gf100,
        _ => Class::UnknownNvidia,
    }
}

pub(crate) fn adreno(text: &[u8]) -> Class {
    if !has(text, "Adreno") {
        return Class::Unknown;
    }
    // Such as "Adreno (TM) 330"
    match text.split(|byte| *byte == b' ').nth(2).and_then(|number| integer(number, 10)) {
        Some(100..200) => Class::Adreno1xx,
        Some(200..300) => Class::Adreno2xx,
        Some(300..400) => Class::Adreno3xx,
        Some(400..500) => Class::Adreno4xx,
        Some(500..600) => Class::Adreno5xx,
        _ => Class::UnknownAdreno,
    }
}
