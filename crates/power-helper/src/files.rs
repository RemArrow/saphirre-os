// SPDX-FileCopyrightText: 2010-2011 Lukas Tinkl <ltinkl@redhat.com>
// SPDX-FileCopyrightText: 2016 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2020 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2023 Fabian Arndt <fabian.arndt@root-core.net>
// SPDX-FileCopyrightText: 2025 Bhushan Shah <bshah@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND (GPL-2.0-only OR GPL-3.0-only) AND GPL-3.0-or-later

//! What each action does with the files in which Linux shows the hardware.
use saphirre_kde::qt::{Map, Value};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// How long Linux may think about it.
const PATIENCE: Duration = Duration::from_secs(5);
const SCREENS: &str = "class/backlight";
const LAMPS: &str = "class/leds";
const POWER: &str = "class/power_supply";
/// A fixed limit that some of Lenovo's laptops have instead.
const CONSERVATION: &str = "bus/platform/drivers/ideapad_acpi/VPC2004:00/conservation_mode";
const LIMITS: [&str; 2] = ["charge_control_start_threshold", "charge_control_end_threshold"];
const START: &str = LIMITS[0];
const STOP: &str = LIMITS[1];

pub enum Failure {
    /// There is no such action.
    Unknown,
    /// With words for the log of whoever asked.
    Because(Option<&'static str>),
}

pub type Answer = Result<Map, Failure>;

fn because<T>(why: &'static str) -> Result<T, Failure> { Err(Failure::Because(Some(why))) }

fn one(name: &str, value: Value) -> Answer { Ok(Map::from([(name.into(), value)])) }

fn first_line(file: &Path) -> Option<String> { Some(fs::read_to_string(file).ok()?.lines().next().unwrap_or_default().trim().into()) }

fn number(file: &Path) -> Option<i32> { first_line(file)?.parse().ok() }

fn try_put(file: &Path, what: &str) -> io::Result<()> { File::options().write(true).truncate(true).open(file)?.write_all(what.as_bytes()) }

fn put(file: &Path, what: &str) -> bool {
    let result = try_put(file, what);
    if let Err(e) = &result {
        eprintln!("can't write {what} to {}: {e}", file.display());
    }
    result.is_ok()
}

/// By name.
fn folders(place: &Path) -> Vec<PathBuf> {
    let mut all: Vec<_> = fs::read_dir(place).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    all.sort();
    all
}

/// What makes the screen bright: the best kind there is, with the highest number each one takes.
fn lights(sys: &Path) -> Vec<(PathBuf, i32)> {
    let is_screen = |lamp: &PathBuf| {
        let name = lamp.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        name.contains("lcd") || name.contains("wled")
    };
    let mut found: Vec<_> = folders(&sys.join(LAMPS)).into_iter().filter(is_screen).collect();
    if found.is_empty() {
        // The last one first: of two from the firmware, the second is the one that works.
        let screens: Vec<_> = folders(&sys.join(SCREENS)).into_iter().rev().filter_map(|s| Some((first_line(&s.join("type"))?, s))).collect();
        let of = |kind: &str| screens.iter().filter(|(k, _)| k == kind).map(|(_, s)| s.clone()).collect::<Vec<_>>();
        let raw = of("raw");
        let in_use = raw.iter().filter(|s| first_line(&s.join("device/enabled")).is_some_and(|e| e == "enabled")).cloned().collect();
        found = [of("firmware"), of("platform"), in_use, raw].into_iter().find(|f| !f.is_empty()).unwrap_or_default();
    }
    found.into_iter().map(|light| (number(&light.join("max_brightness")).unwrap_or(-1), light)).map(|(most, light)| (light, most)).collect()
}

fn set_brightness(lights: &[(PathBuf, i32)], arguments: &Map) -> Answer {
    // KDE takes 0 if it doesn't say how bright. That would be a black screen.
    let (Some((_, most)), Some(Value::Number(wanted))) = (lights.first(), arguments.get("brightness")) else { return Err(Failure::Because(None)) };
    let share = |of: i32| i64::from(*wanted) * i64::from(of) / i64::from((*most).max(1));
    // With several, one may belong to a screen that isn't there.
    let done = lights.iter().filter(|(light, of)| put(&light.join("brightness"), &share(*of).min(i32::MAX.into()).to_string())).count();
    if done == 0 { because("No screen took the brightness") } else { Ok(Map::new()) }
}

/// Batteries with a limit.
fn batteries(sys: &Path) -> Vec<PathBuf> {
    let has_limit = |b: &PathBuf| first_line(&b.join("type")).is_some_and(|t| t == "Battery") && LIMITS.iter().any(|l| b.join(l).exists());
    folders(&sys.join(POWER)).into_iter().filter(has_limit).collect()
}

/// Only one that can be changed is worth showing.
fn limit(battery: &Path, which: &str) -> Option<i32> {
    let mut text = String::new();
    File::options().read(true).write(true).open(battery.join(which)).ok()?.read_to_string(&mut text).ok()?;
    text.trim().parse().ok().filter(|l| (0..=100).contains(l))
}

fn limits(sys: &Path) -> Answer {
    // If several differ, the lowest.
    let lowest = batteries(sys).into_iter().filter_map(|b| Some((limit(&b, STOP)?, b))).min_by_key(|(stop, _)| *stop);
    let Some((stop, battery)) = lowest else { return because("Charge thresholds are not supported by the kernel for this hardware") };
    let start = limit(&battery, START).unwrap_or(-1);
    Ok(Map::from([("chargeStartThreshold".into(), Value::Number(start)), ("chargeStopThreshold".into(), Value::Number(stop))]))
}

/// Many laptops refuse a lower limit that is above the upper one they have, and the other way round. Which one has to be
/// first depends on what was set before, so what was refused gets a second try. What is left was refused twice.
fn write_limits(mut wanted: Vec<(&'static str, i32)>, mut put: impl FnMut(&str, i32) -> bool) -> Option<&'static str> {
    for _ in 0..2 {
        wanted.retain(|(which, percent)| !put(which, *percent));
    }
    wanted.first().map(|(which, _)| *which)
}

fn set_limits(sys: &Path, arguments: &Map) -> Answer {
    let percent = |name: &str| match arguments.get(name) {
        Some(Value::Number(n)) if *n != -1 => Some(*n),
        _ => None,
    };
    let (start, stop) = (percent("chargeStartThreshold"), percent("chargeStopThreshold"));
    let kind = match arguments.get("chargeType") {
        Some(Value::Text(kind)) if !kind.is_empty() => Some(&**kind),
        _ => None,
    };
    let batteries = batteries(sys);
    if kind.is_none_or(|k| k == "Custom") {
        if start.or(stop).is_none() {
            return because("Thresholds required, but not provided");
        }
        if [start, stop].iter().flatten().any(|p| !(0..=100).contains(p)) || start.zip(stop).is_some_and(|(a, b)| a > b) {
            return because("Invalid thresholds provided");
        }
        let wanted: Vec<_> = LIMITS.into_iter().zip([start, stop]).filter_map(|(which, p)| Some((which, p?))).collect();
        let refused: Vec<_> = batteries.iter().flat_map(|b| write_limits(wanted.clone(), |which, p| try_put(&b.join(which), &p.to_string()).is_ok())).collect();
        if refused.contains(&START) {
            return because("Failed to write start charge threshold");
        }
        if !refused.is_empty() {
            return because("Failed to write stop charge threshold");
        }
    }
    // KDE's says that it has worked.
    if batteries.is_empty() {
        return because("Charge thresholds are not supported by the kernel for this hardware");
    }
    let full = |p: Option<i32>| matches!(p, Some(0 | 100));
    let word = kind.unwrap_or(if full(start) && full(stop) { "Standard" } else { "Custom" });
    // Not every laptop has a choice of these.
    let done = batteries.iter().map(|b| b.join("charge_types")).filter(|f| f.exists()).all(|f| put(&f, word));
    if done || kind.is_none() { Ok(Map::new()) } else { because("Failed to write start charge type") }
}

fn conservation(sys: &Path) -> Answer {
    match fs::read_to_string(sys.join(CONSERVATION)).as_deref().map(str::trim) {
        Ok(state @ ("0" | "1")) => one("batteryConservationModeEnabled", Value::Yes(state == "1")),
        Ok(_) => because("Battery conservation mode is in an invalid state"),
        Err(_) => because("Battery conservation mode is not supported"),
    }
}

fn set_conservation(sys: &Path, arguments: &Map) -> Answer {
    let on = match arguments.get("batteryConservationModeEnabled") {
        Some(Value::Yes(on)) => *on,
        Some(Value::Number(n)) => *n != 0,
        _ => return Err(Failure::Because(None)),
    };
    if put(&sys.join(CONSERVATION), if on { "1" } else { "0" }) { Ok(Map::new()) } else { because("Failed to open battery conservation mode file") }
}

/// Tell Linux how many wake-ups we know of. If there is another one before it sleeps, it stays awake.
fn count_wakeups(sys: &Path) -> Answer {
    let Some(modes) = first_line(&sys.join("power/mem_sleep")) else { return because("Failed to get current sleep mode, skipping wakeup source helper") };
    // KDE found that deep sleep gets into trouble with it.
    if !modes.split(' ').any(|m| m == "[s2idle]") {
        return Ok(Map::new());
    }
    let file = sys.join("power/wakeup_count");
    // Linux only answers once nothing is waking it up. When nobody waits any more, the number must not get written.
    let (sender, count) = mpsc::channel();
    let from = file.clone();
    thread::spawn(move || sender.send(first_line(&from)));
    let Some(count) = count.recv_timeout(PATIENCE).ok().flatten() else { return because("Failed to open wakeup_count, suspend maybe already in progress") };
    if put(&file, &count) { Ok(Map::new()) } else { because("Failed to write wakeup_count, wakeup_count may have changed in between") }
}

/// `helper` without `org.kde.powerdevil.` in front.
pub fn perform(sys: &Path, helper: &str, action: &str, arguments: &Map) -> Answer {
    let light = || lights(sys).into_iter().next().ok_or(Failure::Because(None));
    let some = |name: &str, number: Option<i32>| number.map_or(Err(Failure::Because(None)), |n| one(name, Value::Number(n)));
    match (helper, action) {
        ("backlighthelper", "brightness") => some(action, number(&light()?.0.join(action)).filter(|now| *now >= 0)),
        ("backlighthelper", "brightnessmax") => some(action, Some(light()?.1).filter(|most| *most > 0)),
        ("backlighthelper", "syspath") => one(action, Value::Text(light()?.0.to_string_lossy().into())),
        ("backlighthelper", "setbrightness") => set_brightness(&lights(sys), arguments),
        ("chargethresholdhelper", "getthreshold") => limits(sys),
        ("chargethresholdhelper", "setthreshold") => set_limits(sys, arguments),
        ("chargethresholdhelper", "getconservationmode") => conservation(sys),
        ("chargethresholdhelper", "setconservationmode") => set_conservation(sys, arguments),
        ("discretegpuhelper", "hasdualgpu") => one(action, Value::Yes(sys.join("kernel/debug/vgaswitcheroo/switch").exists())),
        ("wakeupsourcehelper", "setwakeupcount") => count_wakeups(sys),
        _ => Err(Failure::Unknown),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the driver for ThinkPads does it.
    fn laptop(from: [i32; 2], to: [i32; 2]) -> ([i32; 2], Option<&'static str>) {
        let [mut start, mut stop] = from;
        let left = write_limits(vec![(START, to[0]), (STOP, to[1])], |which, p| {
            let fine = if which == START { p <= 99 && p <= stop } else { (1..=100).contains(&p) && p >= start };
            if fine {
                *(if which == START { &mut start } else { &mut stop }) = p;
            }
            fine
        });
        ([start, stop], left)
    }

    #[test]
    fn what_cannot_work_says_so() {
        let sys = std::env::temp_dir().join(format!("sys-{}", std::process::id()));
        fs::create_dir_all(sys.join(POWER)).unwrap();
        fs::create_dir_all(sys.join("power")).unwrap();
        let wanted = Map::from([("chargeStopThreshold".into(), Value::Number(80))]);
        assert!(set_limits(&sys, &wanted).is_err(), "there is no battery");
        // Nobody ever writes into this, so it never can be read.
        fs::write(sys.join("power/mem_sleep"), "[s2idle] deep\n").unwrap();
        assert!(std::process::Command::new("mkfifo").arg(sys.join("power/wakeup_count")).status().unwrap().success());
        let start = std::time::Instant::now();
        assert!(count_wakeups(&sys).is_err() && start.elapsed() < 2 * PATIENCE);
        fs::remove_dir_all(sys).unwrap();
    }

    #[test]
    fn limits_in_any_order() {
        for (from, to) in [([0, 100], [40, 60]), ([40, 60], [75, 80]), ([75, 80], [40, 60]), ([75, 80], [0, 100]), ([40, 60], [40, 60]), ([50, 50], [51, 51])] {
            assert_eq!(laptop(from, to), (to, None), "{from:?}");
        }
        assert_eq!(laptop([40, 60], [100, 100]), ([40, 100], Some(START)));
    }
}
