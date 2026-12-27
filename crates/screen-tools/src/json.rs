// SPDX-FileCopyrightText: 2014 Daniel Vrátil <dvratil@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kscreen-doctor --json`. The bytes are those of Qt's `QJsonDocument`, which writes an empty list on two lines.
use crate::numbers::exact;
use crate::screens::{Config, Mode, Output, can};
use std::collections::BTreeMap;

enum Json {
    Yes(bool),
    Number(f64),
    Text(String),
    List(Vec<Self>),
    Object(BTreeMap<&'static str, Self>),
}

impl From<bool> for Json {
    fn from(yes: bool) -> Self { Self::Yes(yes) }
}
impl From<i32> for Json {
    fn from(number: i32) -> Self { Self::Number(number.into()) }
}
impl From<u32> for Json {
    /// KDE's makes them signed.
    fn from(number: u32) -> Self { number.cast_signed().into() }
}
impl From<f64> for Json {
    fn from(number: f64) -> Self { Self::Number(number) }
}
impl From<&str> for Json {
    fn from(text: &str) -> Self { Self::Text(text.into()) }
}

fn object<const N: usize>(all: [(&'static str, Json); N]) -> Json { Json::Object(all.into()) }

fn size((width, height): (i32, i32)) -> Json { object([("width", width.into()), ("height", height.into())]) }

impl Json {
    fn write(&self, out: &mut String, depth: usize) {
        let edge = |depth: usize| " ".repeat(4 * depth);
        match self {
            Self::Yes(yes) => *out += if *yes { "true" } else { "false" },
            Self::Number(number) => *out += &exact(*number),
            Self::Text(text) => write_text(out, text),
            Self::List(all) => {
                *out += "[\n";
                for (n, one) in all.iter().enumerate() {
                    *out += &edge(depth + 1);
                    one.write(out, depth + 1);
                    *out += if n + 1 < all.len() { ",\n" } else { "\n" };
                }
                *out += &(edge(depth) + "]");
            }
            Self::Object(all) => {
                *out += "{\n";
                for (n, (name, one)) in all.iter().enumerate() {
                    *out += &format!("{}\"{name}\": ", edge(depth + 1));
                    one.write(out, depth + 1);
                    *out += if n + 1 < all.len() { ",\n" } else { "\n" };
                }
                *out += &(edge(depth) + "}");
            }
        }
    }
}

fn write_text(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\u{8}' => *out += "\\b",
            '\u{c}' => *out += "\\f",
            '\n' => *out += "\\n",
            '\r' => *out += "\\r",
            '\t' => *out += "\\t",
            c if c < ' ' => *out += &format!("\\u{:04x}", u32::from(c)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn mode(mode: &Mode) -> Json {
    object([("id", (&*mode.number.to_string()).into()), ("name", (&*mode.name()).into()), ("refreshRate", f64::from(mode.timing.refresh).into()), ("size", size(mode.timing.size))])
}

fn output(o: &Output) -> Json {
    let number = |n: u32| Json::from(&*n.to_string());
    let mut all = BTreeMap::from([
        ("id", o.id.into()), ("name", (&*o.name).into()), ("type", o.kind().0.into()), ("icon", "".into()), ("pos", object([("x", o.position.0.into()), ("y", o.position.1.into())])),
        ("scale", o.scale.into()), ("size", size(o.pixels())), ("rotation", (1 << o.turn).into()), ("currentModeId", o.mode().map_or("".into(), |m| number(m.number))),
        ("preferredModes", Json::List(o.modes.iter().filter(|m| m.is_preferred).map(|m| number(m.number)).collect())), ("connected", true.into()), ("followPreferredMode", false.into()),
        ("priority", o.priority.into()), ("clones", Json::List(Vec::new())), ("sizeMM", size(o.size)), ("replicationSource", o.source.into()),
        ("modes", Json::List(o.sorted_modes().into_iter().map(mode).collect())),
    ]);
    let more: [(u32, &'static str, Json); 13] = [
        (can::BE_OFF, "enabled", o.enabled.into()), (can::OVERSCAN, "overscan", o.overscan.into()), (can::VRR, "vrrPolicy", o.vrr.into()), (can::RANGE, "rgbRange", o.range.into()),
        (can::HDR, "hdr", o.hdr.into()), (can::HDR, "sdr-brightness", o.sdr_brightness.into()), (can::WIDE_COLORS, "wcg", o.wide_colors.into()), (can::ROTATE_ITSELF, "autoRotatePolicy", o.rotates.into()),
        (can::PROFILE, "iccProfilePath", (&*o.profile).into()), (can::BRIGHTNESS, "brightness", (f64::from(o.brightness) / 10_000.).into()), (can::DDC, "ddcCiAllowed", o.ddc.into()),
        (can::BITS, "maxBpc", o.bits.into()), (can::EDR, "edrPolicy", o.edr.into()),
    ];
    all.extend(more.into_iter().filter(|(what, ..)| o.can(*what)).map(|(_, name, value)| (name, value)));
    Json::Object(all)
}

/// Whether the computer can be a tablet, and whether it is one now, are the last two.
pub fn text(config: &Config, tablet: [bool; 2]) -> String {
    let screen = object([
        ("id", 0.into()), ("currentSize", size(config.size)), ("maxSize", size((64_000, 64_000))), ("minSize", size((0, 0))), ("maxActiveOutputsCount", i32::try_from(config.outputs.len()).unwrap_or(i32::MAX).into()),
    ]);
    let all = object([("outputs", Json::List(config.outputs.iter().map(output).collect())), ("screen", screen), ("tabletModeAvailable", tablet[0].into()), ("tabletModeEngaged", tablet[1].into())]);
    let mut out = String::new();
    all.write(&mut out, 0);
    out + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_qt_writes_it() {
        let mut out = String::new();
        object([("b", Json::List(Vec::new())), ("a", 59.951_000_213_623_05.into()), ("c", Json::List(vec!["\"\u{1}\n\u{7f}ü/".into(), true.into(), 60.0.into()]))]).write(&mut out, 0);
        assert_eq!(out, "{\n    \"a\": 59.95100021362305,\n    \"b\": [\n    ],\n    \"c\": [\n        \"\\\"\\u0001\\n\u{7f}ü/\",\n        true,\n        60\n    ]\n}");
    }

    #[test]
    fn nothing_plugged_in() {
        let text = text(&Config { outputs: Vec::new(), size: (-1, -1) }, [true, false]);
        assert!(text.starts_with("{\n    \"outputs\": [\n    ],\n    \"screen\": {\n        \"currentSize\": {\n            \"height\": -1,\n"), "{text}");
        assert!(text.ends_with("    \"tabletModeAvailable\": true,\n    \"tabletModeEngaged\": false\n}\n"), "{text}");
    }
}
