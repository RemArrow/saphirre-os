// SPDX-FileCopyrightText: 2014 Sebastian Kügler <sebas@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kscreen-doctor --outputs`, with its colors, which are also there when nobody sees them.
use crate::numbers::{short, two_digits};
use crate::screens::{Config, Output, REDUCED, can};

const GREEN: &str = "\x1b[01;32m";
const RED: &str = "\x1b[01;31m";
const YELLOW: &str = "\x1b[01;33m";
const BLUE: &str = "\x1b[01;34m";
const PLAIN: &str = "\x1b[0;0m";

const SOURCES: [&str; 3] = ["sRGB", "ICC", "EDID"];

pub fn text(config: &Config) -> String { config.outputs.iter().map(output).collect() }

fn row(name: &str, value: &str) -> String { format!("{YELLOW}\t{name}: {PLAIN}{value}\n") }

/// One of several values, if the output can do it at all. Nothing at all comes after a value that nobody knows.
fn choice(name: &str, is_possible: bool, value: u32, names: [&str; 3], otherwise: &str) -> String {
    match names.get(value as usize) {
        _ if !is_possible => row(name, otherwise),
        Some(value) => row(name, value),
        None => format!("{YELLOW}\t{name}: "),
    }
}

fn named(names: &[&'static str], value: u32) -> &'static str { names.get(value as usize).copied().unwrap_or_default() }

/// Of a number that goes up to 10000
fn percent(number: u32) -> String { short((f64::from(number) / 10_000. * 100.).round()) + "%" }

fn or_none(path: &str) -> &str { if path.is_empty() { "none" } else { path } }

fn modes(o: &Output) -> String {
    let preferred = o.preferred_mode().map(|m| m.number);
    let mut all: Vec<_> = if is_plain() { o.sorted_modes() } else { o.modes.iter().collect() };
    if !is_plain() {
        all.sort_by_key(|m| m.number);
    }
    let one = |m: &crate::screens::Mode| {
        let name = format!("{}x{}@{}", m.timing.size.0, m.timing.size.1, two_digits(m.timing.refresh.into()));
        let name = if m.number == o.mode { format!("{GREEN}{name}*{PLAIN}") } else { name };
        format!(" {}:{name}{} ", m.number, if Some(m.number) == preferred { "!" } else { "" })
    };
    all.into_iter().map(one).collect()
}

/// Without a language, 10 comes before 2.
fn is_plain() -> bool {
    let set = ["LC_ALL", "LC_COLLATE", "LANG"].into_iter().find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()));
    saphirre_kde::config::place(&set.unwrap_or_default()) == "C"
}

fn custom(o: &Output) -> String {
    let mut out = format!("{YELLOW}\tCustom modes:{PLAIN}{}\n", if o.custom.is_empty() { " None" } else { "" });
    for (n, t) in o.custom.iter().enumerate() {
        out += &format!("\t\t{n}: {}x{}@{:.2}{}\n", t.size.0, t.size.1, t.refresh, if t.flags & REDUCED != 0 { " (reduced blanking)" } else { "" });
    }
    out
}

/// What only matters while more than the usual brightness is on
fn hdr(o: &Output) -> String {
    let limit = |name: &str, value: u32, own: Option<u32>| {
        let own = own.map(|n| format!("{YELLOW}, overridden with: {PLAIN}{n} nits", n = short(n.into())));
        row(&format!("\t{name}"), &(if value == 0 { "unknown".into() } else { short(value.into()) + " nits" } + &own.unwrap_or_default()))
    };
    let mut out = row("HDR", "enabled") + &row("\tSDR brightness", &format!("{} nits", o.sdr_brightness)) + &row("\tSDR gamut wideness", &percent(o.gamut));
    out += &limit("Peak brightness", o.limits[0], o.overrides[0]);
    out += &limit("Max average brightness", o.limits[1], o.overrides[1]);
    // KDE's divides the second number twice.
    let own = o.overrides[2].map(|n| format!("{YELLOW}, overridden with: {PLAIN}{} nits", short(f64::from(n) / 10_000. / 10_000.)));
    out += &row("\tMin brightness", &format!("{} nits{}", short(f64::from(o.limits[2]) / 10_000.), own.unwrap_or_default()));
    if o.can(can::HDR_PROFILE) {
        out + &row("\tHDR color profile source", named(&SOURCES, o.hdr_profile_source)) + &row("\tHDR ICC profile", or_none(&o.hdr_profile))
    } else {
        out + &row("\tHDR color profile source", "incapable")
    }
}

fn bits(o: &Output) -> String {
    if !o.can(can::BITS) {
        return format!("{YELLOW}\tColor resolution: unknown\n");
    }
    let usual = if o.accuracy == 0 { 10 } else { 16 };
    let now = if o.bits != 0 { format!("{} bits per color", o.bits) } else { format!("automatic ({})", if o.bits_limit == 0 { usual } else { usual.min(o.bits_limit) }) };
    row("Color resolution", &format!("{now}, range: [{}; {}] bits per color", o.bits_range.0, o.bits_range.1))
}

fn output(o: &Output) -> String {
    let state = |color: &str, text: &str| format!("\t{color}{text}{PLAIN}\n");
    let [x, y, width, height] = o.geometry();
    let mut out = format!("{GREEN}Output: {PLAIN}{} {} {}\n", o.id, o.name, o.uuid);
    out += &if !o.can(can::BE_OFF) { state(YELLOW, "disable unsupported") } else if o.enabled { state(GREEN, "enabled") } else { state(RED, "disabled") };
    out += &(state(GREEN, "connected") + &state(GREEN, &format!("priority {}", o.priority)) + &state(YELLOW, o.kind().1));
    out += &format!("\t{YELLOW}replication source:{PLAIN}{}\n\t{BLUE}Modes: {PLAIN}{}\n", o.source, modes(o));
    out += &custom(o);
    out += &row("Geometry", &format!("{x},{y} {width}x{height}"));
    out += &(row("Scale", &short(o.scale)) + &row("Rotation", &(1 << o.turn).to_string()) + &row("Overscan", &o.overscan.to_string()));
    out += &choice("Vrr", o.can(can::VRR), o.vrr, ["Never", "Always", "Automatic"], "incapable");
    out += &choice("RgbRange", o.can(can::RANGE), o.range, ["Automatic", "Full", "Limited"], "unknown");
    out += &if !o.can(can::HDR) { row("HDR", "incapable") } else if o.hdr { hdr(o) } else { row("HDR", "disabled") };
    out += &row("Wide Color Gamut", if !o.can(can::WIDE_COLORS) { "incapable" } else if o.wide_colors { "enabled" } else { "disabled" });
    out += &row("ICC profile", if o.can(can::PROFILE) { or_none(&o.profile) } else { "incapable" });
    if o.can(can::PROFILE | can::BUILT_IN_PROFILE) {
        out += &(row("Color profile source", named(&SOURCES, o.profile_source)) + &row("Color power preference", named(&["prefer efficiency and performance", "prefer accuracy"], o.accuracy)));
    } else {
        out += &row("Color profile source", "incapable");
    }
    out += &row("Brightness control", &if o.can(can::BRIGHTNESS) { format!("supported, set to {} and dimming to {}", percent(o.brightness), percent(o.dimming)) } else { "unsupported".into() });
    if o.can(can::DDC) {
        out += &row("DDC/CI", if o.ddc { "allowed" } else { "disallowed" });
    }
    out += &bits(o);
    out += &row("Allow EDR", if o.can(can::EDR) { named(&["never", "always"], o.edr) } else { "unsupported" });
    out += &row("Sharpness control", &if o.can(can::SHARPNESS) { format!("supported, set to {}", percent(o.sharpness)) } else { "unsupported".into() });
    out += &row("Automatic brightness", if !o.can(can::AUTO_BRIGHTNESS) { "unsupported" } else if o.auto_brightness { "supported, enabled" } else { "supported, disabled" });
    out += &choice("Auto Rotate Policy", o.can(can::ROTATE_ITSELF), o.rotates, ["never", "inTabletMode", "always"], "incapable");
    out + &row("Adaptive backlight modulation", &if o.can(can::SAVE_BACKLIGHT) { format!("supported, set to {}", o.backlight_saving) } else { "unsupported".into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::{CUSTOM, Mode, Timing};

    #[test]
    fn one() {
        let timing = |size, refresh, flags| Timing { size, refresh, flags, signal: None };
        let modes = vec![Mode { number: 1, timing: timing((1920, 1080), 60., 0), is_preferred: true }, Mode { number: 2, timing: timing((800, 600), 59.125, CUSTOM | REDUCED), is_preferred: false }];
        let output = Output {
            name: "DP-1".into(), uuid: "u".into(), can: can::HDR | can::BE_OFF | can::BRIGHTNESS, enabled: true, hdr: true, limits: [400, 0, 5], overrides: [Some(300), None, Some(5)], custom: vec![modes[1].timing.clone()],
            mode: 2, modes, brightness: 5049, scale: 4. / 3., ..Output::new(1)
        };
        let text = text(&Config { outputs: vec![output], size: (0, 0) });
        let mut plain = text.clone();
        [GREEN, RED, YELLOW, BLUE, PLAIN].iter().for_each(|c| plain = plain.replace(c, ""));
        assert!(text.contains(&format!(" 1:1920x1080@60.00!  2:{GREEN}800x600@59.13*{PLAIN} \n")), "{text}");
        for part in [
            "Output: 1 DP-1 u\n\tenabled\n\tconnected\n\tpriority 0\n\tDisplayPort\n\treplication source:0\n", "\tCustom modes:\n\t\t0: 800x600@59.12 (reduced blanking)\n\tGeometry: 0,0 600x450\n\tScale: 1.33333\n",
            "\t\tPeak brightness: 400 nits, overridden with: 300 nits\n\t\tMax average brightness: unknown\n\t\tMin brightness: 0.0005 nits, overridden with: 5e-08 nits\n", "supported, set to 50% and dimming to 100%\n",
        ] {
            assert!(plain.contains(part), "{part} is not in {plain}");
        }
    }
}
