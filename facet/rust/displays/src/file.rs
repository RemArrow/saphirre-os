// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kwinoutputconfig.json`: a list with two things, all displays and all setups. In a setup, a display is a number.
//! Whatever makes no sense is left out, so that a broken file can't leave anybody without a picture.
use crate::curve;
use crate::json::{Object, Value};
use crate::modes::{Modeline, REDUCED_BLANKING, Timings};
use crate::store::{Known, Maybe, Name, Settings, Setup, Spot, Store, Values};

/// The words for KWin's numbers, in their order
const TRANSFORMS: &[&str] = &["Normal", "Rotated90", "Rotated180", "Rotated270", "Flipped", "Flipped90", "Flipped180", "Flipped270"];
const RGB_RANGES: &[&str] = &["Automatic", "Full", "Limited"];
const ADAPTIVE_SYNC: &[&str] = &["Never", "Always", "Automatic"];
const AUTO_ROTATION: &[&str] = &["Never", "InTabletMode", "Always"];
const COLOR_SOURCES: &[&str] = &["sRGB", "ICC", "EDID"];
const COLOR_POWER: &[&str] = &["PreferEfficiency", "PreferAccuracy"];
const EXTENDED_RANGE: &[&str] = &["never", "always"];

/// Nobody has so many displays that they reach that far.
const FURTHEST: i32 = 1_000_000;
/// Darker screens don't exist.
const DARKEST: f64 = 50.0;

/// What the file can't tell by itself
pub struct Outside<'a> {
    /// Makes timings for a width, a height and a refresh rate, maybe with less blanking.
    pub timings: &'a dyn Fn(i32, i32, u32, bool) -> Timings,
    /// Hears what is wrong with the file.
    pub complain: &'a dyn Fn(&str),
}

fn read_custom(from: &Value, outside: &Outside) -> Option<Modeline> {
    let from = from.object()?;
    Modeline::read(from).or_else(|| {
        let old = Modeline::read_old(from)?;
        Modeline::exact((outside.timings)(old.width, old.height, old.refresh, old.flags & REDUCED_BLANKING != 0), old.flags)
    })
}

fn read_display(from: &Object, outside: &Outside) -> Known {
    let get = |name| from.get(name);
    let text = |name| get(name).map(|v| v.text().cloned().unwrap_or_default());
    let number = |name| get(name).and_then(Value::number);
    let flag = |name| Maybe::from(get(name).and_then(Value::bool));
    let count = |name, from: i64, to: i64| Maybe::from(get(name).and_then(Value::integer).filter(|n| (from..=to).contains(n)).map(|n| n as u32));
    let word = |name, words: &[&str]| get(name).and_then(Value::text).and_then(|t| words.iter().position(|w| t == *w)).map(|n| n as u32);
    let share = |name| number(name).map(|n| n.clamp(0.0, 1.0)).into();
    let light = |name| number(name).filter(|n| *n >= DARKEST).into();

    let mode = get("mode").and_then(Value::object).map(|m| (Modeline::read(m), Modeline::read_old(m)));
    let (mode, old_mode) = match mode {
        Some((None, old)) => (None, old),
        Some((mode, _)) => (mode, None),
        None => (None, None),
    };
    let transform = word("transform", TRANSFORMS).into();
    let (profile, high_dynamic_range, wide_gamut) = (text("iccProfilePath"), flag("highDynamicRange"), flag("wideColorGamut"));
    // Older versions didn't say where the colours come from.
    let color_source = if get("colorProfileSource").is_some() { word("colorProfileSource", COLOR_SOURCES) } else {
        let is_plain = high_dynamic_range.get() != Some(true) && wide_gamut.get() != Some(true);
        Some(u32::from(is_plain && profile.as_ref().is_some_and(|p| !p.is_empty())))
    };
    Known {
        name: Name { edid: text("edidIdentifier").unwrap_or_default(), hash: text("edidHash").unwrap_or_default(), path: text("mstPath").unwrap_or_default(), connector: text("connectorName").unwrap_or_default() },
        old_mode,
        settings: Settings {
            values: Values {
                mode: mode.into(),
                scale: number("scale").filter(|s| *s > 0.0 && *s <= 5.0).into(),
                transform,
                manual_transform: transform,
                overscan: count("overscan", 0, 100),
                rgb_range: word("rgbRange", RGB_RANGES).into(),
                adaptive_sync: word("vrrPolicy", ADAPTIVE_SYNC).into(),
                high_dynamic_range,
                reference_luminance: get("sdrBrightness").filter(|v| v.number().is_some()).map(|v| v.int().unwrap_or(200) as u32).into(),
                wide_gamut,
                auto_rotation: word("autoRotation", AUTO_ROTATION).into(),
                color_source: color_source.into(),
                hdr_color_source: word("hdrColorProfileSource", COLOR_SOURCES).into(),
                max_peak_brightness: light("maxPeakBrightnessOverride"),
                max_average_brightness: light("maxAverageBrightnessOverride"),
                min_brightness: number("minBrightnessOverride").into(),
                gamut_wideness: number("sdrGamutWideness").into(),
                brightness: share("brightness"),
                software_brightness: flag("allowSdrSoftwareBrightness"),
                color_power: word("colorPowerTradeoff", COLOR_POWER).into(),
                detected_ddc: flag("detectedDdcCi"),
                allow_ddc: flag("allowDdcCi"),
                max_bits: count("maxBitsPerColor", 6, 16),
                extended_range: word("edrPolicy", EXTENDED_RANGE).into(),
                sharpness: share("sharpness"),
                automatic_brightness: flag("automaticBrightness"),
                backlight_saving: count("abmLevel", 0, 4),
            },
            uuid: text("uuid").filter(|u| !u.is_empty()),
            profile,
            hdr_profile: text("hdrIccProfilePath"),
            custom_modes: get("customModes").and_then(Value::list).map(|all| all.iter().filter_map(|m| read_custom(m, outside)).collect()),
            curve: get("autoBrightnessCurve").and_then(Value::list).and_then(curve::read),
        },
    }
}

/// Nothing if something is wrong with it, or if its display has a place already. Then it's best to forget the whole setup.
fn read_spot(from: &Value, setup: &Setup, displays: &[Option<Known>], outside: &Outside) -> Option<(usize, Spot)> {
    let from = from.object()?;
    let is_enabled = from.get("enabled")?.bool()?;
    let number = usize::try_from(from.get("outputIndex")?.int()?).ok()?;
    let known = displays.get(number)?.as_ref().filter(|_| setup.spot(number).is_none())?;
    let place = from.object("position")?;
    let [x, y] = ["x", "y"].map(|name| place.get(name).filter(|v| v.number().is_some()).map(|v| v.int().unwrap_or(0)));
    let position = (x?, y?);
    if [position.0, position.1].iter().any(|p| !(-FURTHEST..=FURTHEST).contains(p)) {
        (outside.complain)(&format!("Found output with invalid position {}, {}", position.0, position.1));
        return None;
    }
    let priority = from.get("priority").map_or(i32::MAX, |p| p.int().unwrap_or(-1));
    let source = from.get("replicationSource").map(|s| s.text().cloned().unwrap_or_default());
    // Nothing shows itself.
    let source = source.filter(|s| known.settings.uuid.as_ref() != Some(s)).unwrap_or_default();
    (priority >= 0 || !is_enabled).then_some((number, Spot { position, is_enabled, priority, source }))
}

fn read_setup(from: &Value, displays: &[Option<Known>], outside: &Outside) -> Option<Setup> {
    let from = from.object()?;
    let mut setup = Setup { is_lid_closed: from.get("lidClosed").and_then(Value::bool).unwrap_or(false), spots: Vec::new() };
    for one in from.get("outputs")?.list()? {
        let spot = read_spot(one, &setup, displays, outside)?;
        setup.spots.push(spot);
    }
    setup.spots.iter().any(|(_, s)| s.is_enabled).then_some(setup)
}

impl Store {
    /// Nothing if it isn't JSON. A file with something else in it is as good as an empty one.
    pub fn read(bytes: &[u8], outside: &Outside) -> Option<Self> {
        let all = Value::read(bytes)?;
        let part = |name: &str| all.list()?.iter().filter_map(Value::object).find(|o| o.get("name").and_then(Value::text).is_some_and(|n| n == name) && o.get("data").is_some_and(|d| d.list().is_some()))?.get("data")?.list();
        let (Some(displays), Some(setups)) = (part("outputs"), part("setups")) else { return Some(Self::default()) };
        // The numbers have to stay right, so there is a gap for each one that is no use.
        let mut known: Vec<Option<Known>> = Vec::new();
        for one in displays {
            let nothing = Object::default();
            let new = read_display(one.object().unwrap_or(&nothing), outside);
            let is_twice = known.iter().flatten().any(|k| k.name == new.name);
            if new.name == Name::default() {
                (outside.complain)("BackendOutput in config is missing identifiers");
            } else if is_twice {
                (outside.complain)("Duplicate output found in config");
            }
            known.push((new.name != Name::default() && !is_twice).then_some(new));
        }
        let mut store = Self::default();
        for setup in setups.iter().filter_map(|s| read_setup(s, &known, outside)) {
            let is_same = |other: &Setup| setup.is_lid_closed == other.is_lid_closed && setup.spots.len() == other.spots.len() && setup.spots.iter().all(|(n, _)| other.spot(*n).is_some());
            if !store.setups.iter().any(is_same) {
                store.setups.push(setup);
            }
        }
        // Now the gaps go. Nobody is in one of them.
        for (number, _) in store.setups.iter_mut().flat_map(|s| &mut s.spots) {
            *number -= known[..*number].iter().filter(|k| k.is_none()).count();
        }
        store.known = known.into_iter().flatten().collect();
        // If two have the same name for others, the first ones get a new one as soon as they are connected.
        for i in 0..store.known.len() {
            let uuid = &store.known[i].settings.uuid;
            if store.known[i + 1..].iter().any(|k| k.settings.uuid == *uuid) {
                store.known[i].settings.uuid = None;
            }
        }
        Some(store)
    }

    pub fn write(&self) -> String {
        if let Some(working) = &self.working {
            return working.write();
        }
        let displays: Vec<_> = self.known.iter().map(|k| write_display(k).into()).collect();
        let setups: Vec<_> = self.setups.iter().map(|s| write_setup(s).into()).collect();
        let part = |name: &str, data: Vec<Value>| {
            let mut part = Object::default();
            part.set("name", name);
            part.set("data", data);
            Value::from(part)
        };
        Value::from(vec![part("outputs", displays), part("setups", setups)]).write()
    }
}

fn write_display(known: &Known) -> Object {
    let Known { name, old_mode, settings } = known;
    let Settings { values, uuid, profile, hdr_profile, custom_modes, curve } = settings;
    let mut all = Object::default();
    for (key, text) in [("edidIdentifier", &name.edid), ("edidHash", &name.hash), ("connectorName", &name.connector), ("mstPath", &name.path)] {
        all.set_if(key, Some(text).filter(|t| !t.is_empty()));
    }
    // An old one stays until the display is connected again. Otherwise it would be lost.
    all.set_if("mode", values.mode.get().map(|m| m.write()).or_else(|| old_mode.map(|m| m.write_old())));
    let words = [
        ("transform", TRANSFORMS, values.manual_transform),
        ("rgbRange", RGB_RANGES, values.rgb_range),
        ("vrrPolicy", ADAPTIVE_SYNC, values.adaptive_sync),
        ("autoRotation", AUTO_ROTATION, values.auto_rotation),
        ("colorProfileSource", COLOR_SOURCES, values.color_source),
        ("hdrColorProfileSource", COLOR_SOURCES, values.hdr_color_source),
        ("colorPowerTradeoff", COLOR_POWER, values.color_power),
        ("edrPolicy", EXTENDED_RANGE, values.extended_range),
    ];
    for (key, words, value) in words {
        all.set_if(key, value.get().and_then(|n| words.get(n as usize)).copied());
    }
    let numbers = [
        ("scale", values.scale),
        ("maxPeakBrightnessOverride", values.max_peak_brightness),
        ("maxAverageBrightnessOverride", values.max_average_brightness),
        ("minBrightnessOverride", values.min_brightness),
        ("sdrGamutWideness", values.gamut_wideness),
        ("brightness", values.brightness),
        ("sharpness", values.sharpness),
    ];
    numbers.into_iter().for_each(|(key, value)| all.set_if(key, value.get()));
    let counts = [("overscan", values.overscan), ("sdrBrightness", values.reference_luminance), ("maxBitsPerColor", values.max_bits), ("abmLevel", values.backlight_saving)];
    counts.into_iter().for_each(|(key, value)| all.set_if(key, value.get().map(|n| n as i32)));
    let flags = [
        ("highDynamicRange", values.high_dynamic_range),
        ("wideColorGamut", values.wide_gamut),
        ("allowSdrSoftwareBrightness", values.software_brightness),
        ("detectedDdcCi", values.detected_ddc),
        ("allowDdcCi", values.allow_ddc),
        ("automaticBrightness", values.automatic_brightness),
    ];
    flags.into_iter().for_each(|(key, value)| all.set_if(key, value.get()));
    all.set_if("iccProfilePath", profile.as_ref());
    all.set_if("hdrIccProfilePath", hdr_profile.as_ref());
    all.set_if("uuid", uuid.as_ref());
    all.set_if("customModes", custom_modes.as_ref().filter(|m| !m.is_empty()).map(|m| m.iter().map(Modeline::write).collect::<Vec<_>>()));
    all.set_if("autoBrightnessCurve", curve.as_ref().map(|c| curve::write(c)));
    all
}

fn write_setup(setup: &Setup) -> Object {
    let spot = |(number, spot): &(usize, Spot)| {
        let (mut all, mut place) = (Object::default(), Object::default());
        place.set("x", spot.position.0);
        place.set("y", spot.position.1);
        all.set("enabled", spot.is_enabled);
        all.set("outputIndex", *number as i32);
        all.set("priority", spot.priority);
        all.set("position", place);
        all.set("replicationSource", &spot.source);
        Value::from(all)
    };
    let mut all = Object::default();
    all.set("lidClosed", setup.is_lid_closed);
    all.set("outputs", setup.spots.iter().map(spot).collect::<Vec<_>>());
    all
}
