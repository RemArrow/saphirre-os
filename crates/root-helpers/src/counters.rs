// SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2025 Hunter Hardy <thehunterhardy@icloud.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How busy an Intel graphics card is, once a second, for the system statistics. The kernel only tells programs with a
//! right of their own. Everybody can start this one, so it uses that right for nothing but opening these counters, and has
//! given it up before it writes the first line.
use rustix::thread::{CapabilitySet, CapabilitySets, capabilities, set_capabilities, set_no_new_privs};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

/// Number for the end of the program, and words
type End = (u8, String);

const DEVICES: &str = "/sys/bus/event_source/devices";
/// The first card of the older driver has a name without a place.
const FIRST: &str = "0000:00:02.0";
/// Render, copy, video, and making videos better
const CLASSES: usize = 4;
const RENDER: usize = 0;
const VIDEO: usize = 2;
/// No card has as many, and each one takes an open file.
const MOST: usize = 256;

/// i915_drm.h: the kind of a counter is in the lowest four bits, then comes the number of the engine, and then its class.
const OLD_KIND: u64 = 0xf;
const OLD_CLASS_SHIFT: u32 = 12;
const OLD_FREQUENCY: u64 = 0x10_0000;
const OLD_INTERRUPTS: u64 = 0x10_0002;

/// xe_pmu.c: the kind is in the lowest twelve bits, then come number, class, and part of the card.
const NEW_ACTIVE: u64 = 2;
const NEW_TOTAL: u64 = 3;
const NEW_FREQUENCY: u64 = 4;

/// The start of the kernel's `perf_event_attr`. That much has always been there, and all that comes later is zero.
#[repr(C)]
#[derive(Default)]
struct Question {
    kind: u32,
    size: u32,
    config: u64,
    period: u64,
    sample: u64,
    format: u64,
    options: u64,
    other: [u64; 2],
}

/// perf_event.h: how long it has counted, a number for each counter, and all counters of a group at once
const FORMAT: u64 = 1 | 1 << 2 | 1 << 3;
const CLOSE_ON_EXEC: libc::c_ulong = 1 << 3;
/// `_IOR('$', 7, __u64 *)`
const GET_ID: libc::c_ulong = 0x8008_2407;

fn open(kind: u32, config: u64, group: Option<&OwnedFd>) -> Option<OwnedFd> {
    let question = Question { kind, size: size_of::<Question>() as u32, config, format: FORMAT, ..Question::default() };
    let group = group.map_or(-1, AsRawFd::as_raw_fd);
    // Safety: Linux reads as much as the size says. What it gives back is ours. All programs, on the first processor.
    unsafe {
        let new = libc::syscall(libc::SYS_perf_event_open, &raw const question, -1, 0, group, CLOSE_ON_EXEC);
        i32::try_from(new).ok().filter(|n| *n >= 0).map(|n| OwnedFd::from_raw_fd(n))
    }
}

fn id(counter: &OwnedFd) -> Option<u64> {
    let mut id = 0u64;
    // Safety: Linux writes one number.
    (unsafe { libc::ioctl(counter.as_raw_fd(), GET_ID, &raw mut id) } == 0).then_some(id)
}

/// Counters that are read together. The first one stands for all.
#[derive(Default)]
struct Group {
    open: Vec<OwnedFd>,
    /// Which counter has which number
    known: BTreeMap<u64, u64>,
}

struct Reading {
    time: u64,
    /// Counters and values, in the order in which they were opened
    values: Vec<(u64, u64)>,
}

impl Reading {
    fn of(&self, config: u64) -> Option<u64> { self.values.iter().find(|(c, _)| *c == config).map(|(_, value)| *value) }
}

impl Group {
    fn open(kind: u32, configs: &[u64]) -> Result<Self, End> {
        let mut group = Self::default();
        for &config in configs {
            if let Some(new) = open(kind, config, group.open.first()) {
                if let Some(id) = id(&new) {
                    group.known.insert(id, config);
                }
                group.open.push(new);
            }
        }
        if group.open.is_empty() { Err((255, "Failed opening any event".into())) } else { Ok(group) }
    }

    /// How many there are, the time, and then a value and a number for each
    fn read(&self) -> Result<Reading, End> {
        let mut room = vec![0u64; 2 + 2 * self.open.len()];
        // Safety: there is as much room as we say.
        let count = unsafe { libc::read(self.open[0].as_raw_fd(), room.as_mut_ptr().cast(), size_of_val(&*room)) };
        let Ok(count) = usize::try_from(count) else {
            let error = io::Error::last_os_error().raw_os_error().unwrap_or(1);
            return Err((error as u8, "Error reading events".into()));
        };
        room.truncate(count / size_of::<u64>());
        let [many, time, all @ ..] = &room[..] else { return Err((1, "Error reading events".into())) };
        let pairs = all.as_chunks::<2>().0.iter().take(usize::try_from(*many).unwrap_or(0));
        Ok(Reading { time: *time, values: pairs.filter_map(|[value, id]| Some((*self.known.get(id)?, *value))).collect() })
    }
}

/// `0000:00:02.0`, with more digits in front on large computers. It becomes a part of a path.
fn is_place(text: &str) -> bool {
    let is_hex = |t: &str, lengths: std::ops::RangeInclusive<usize>| lengths.contains(&t.len()) && t.bytes().all(|b| b.is_ascii_hexdigit());
    let parts: Vec<_> = text.split(':').collect();
    let [domain, bus, rest] = parts[..] else { return false };
    rest.split_once('.').is_some_and(|(device, function)| is_hex(domain, 4..=8) && is_hex(bus, 2..=2) && is_hex(device, 2..=2) && is_hex(function, 1..=1))
}

/// The first line of a small file
fn line(path: &str) -> io::Result<String> {
    let mut text = String::new();
    File::open(path)?.take(4096).read_to_string(&mut text)?;
    Ok(text.lines().next().unwrap_or_default().trim().to_owned())
}

/// What the kernel calls this kind of counters
fn kind(folder: &str) -> Result<u32, End> {
    let path = format!("{folder}/type");
    let text = line(&path).map_err(|e| (1, format!("Could not open {path}: {e}")))?;
    text.parse::<i32>().ok().and_then(|n| n.try_into().ok()).ok_or_else(|| (1, format!("Error reading type from {path}")))
}

/// `config=0x1000`
fn config(text: &str) -> Option<u64> {
    let number = text.strip_prefix("config=")?;
    number.strip_prefix("0x").map_or_else(|| number.parse().ok(), |hex| u64::from_str_radix(hex, 16).ok())
}

fn old_class(config: u64) -> Option<usize> { usize::try_from(config >> OLD_CLASS_SHIFT).ok().filter(|c| *c < CLASSES && config & OLD_KIND == 0) }

/// The engines of a card with the older driver
fn old_engines(folder: &str) -> Vec<u64> {
    let files = fs::read_dir(format!("{folder}/events")).into_iter().flatten().flatten().filter(|f| f.path().is_file());
    let mut all: Vec<_> = files.filter_map(|f| f.file_name().into_string().ok()).filter(|n| n.ends_with("busy")).collect();
    all.sort();
    all.truncate(MOST);
    all.iter().filter_map(|name| {
        let text = line(&format!("{folder}/events/{name}")).unwrap_or_default();
        let found = config(&text).filter(|c| old_class(*c).is_some());
        if found.is_none() {
            eprintln!("{name}: {text:?} is no engine");
        }
        found
    }).collect()
}

/// Time since the start, and then names and what they have counted. An engine counts nanoseconds.
fn old_line(reading: &Reading, engines: [u64; CLASSES]) -> String {
    let mut text = reading.time.to_string();
    let mut busy = [0u64; CLASSES];
    for &(config, value) in &reading.values {
        match config {
            OLD_FREQUENCY => _ = write!(text, "|Frequency|{value}"),
            OLD_INTERRUPTS => _ = write!(text, "|Interrupts|{value}"),
            _ => _ = old_class(config).map(|c| busy[c] = busy[c].wrapping_add(value)),
        }
    }
    for (i, name) in ["Render", "Copy", "Video", "Enhance"].iter().enumerate() {
        let _ = write!(text, "|{name}|{}", busy[i].checked_div(engines[i]).unwrap_or(0));
    }
    text
}

fn new_config(what: u64, class: u64, number: u64, part: u64) -> u64 { what | number << 12 | class << 20 | part << 60 }

/// The newer driver has no list, so we try. Class, active and total ticks of each engine
fn new_engines(kind: u32) -> Vec<(usize, u64, u64)> {
    let mut all = Vec::new();
    for part in 0..8 {
        let before = all.len();
        for class in 0..CLASSES as u64 {
            let there = (0..16).map(|number| new_config(NEW_ACTIVE, class, number, part)).take_while(|c| open(kind, *c, None).is_some());
            all.extend(there.map(|active| (class as usize, active, active - NEW_ACTIVE + NEW_TOTAL)));
        }
        if all.len() == before {
            break;
        }
    }
    all
}

/// Megahertz and percentages since the last time
fn new_line(engines: &[(usize, u64, u64)], last: Option<&Reading>, now: &Reading) -> String {
    let mut text = String::new();
    let Some(last) = last else { return text };
    let since = |config| now.of(config)?.checked_sub(last.of(config)?);
    let time = now.time.checked_sub(last.time).filter(|t| *t > 0 && last.time > 0);
    if let Some((time, count)) = time.zip(since(NEW_FREQUENCY)) {
        let _ = write!(text, "|Frequency|{}", count.wrapping_mul(1_000_000_000) / time);
    }
    for (class, name) in [(RENDER, "Render"), (VIDEO, "Video")] {
        let of_class = engines.iter().filter(|e| e.0 == class).filter_map(|(_, active, total)| since(*active).zip(since(*total))).filter(|(_, total)| *total > 0);
        let (active, total) = of_class.fold((0u64, 0u64), |sum, one| (sum.0.wrapping_add(one.0), sum.1.wrapping_add(one.1)));
        if total > 0 {
            let _ = write!(text, "|{name}|{}", (active as f64 / total as f64 * 100.) as u64);
        }
    }
    text
}

fn rights(have: CapabilitySet, use_now: CapabilitySet) -> Result<(), End> {
    set_capabilities(None, CapabilitySets { effective: use_now, permitted: have, inheritable: CapabilitySet::empty() }).map_err(|e| (1, format!("Can't give up rights: {e}")))
}

/// Until nobody reads it any more
fn say(text: &str) -> bool {
    let mut out = io::stdout().lock();
    writeln!(out, "{text}").and_then(|()| out.flush()).is_ok()
}

fn run(driver: &str, place: &str) -> Result<(), End> {
    // Everything but this one right goes first, and that isn't in use while files are read.
    let mine = capabilities(None).map_or(CapabilitySet::empty(), |c| c.permitted) & CapabilitySet::PERFMON;
    rights(mine, CapabilitySet::empty())?;
    let _ = set_no_new_privs(true);
    if !is_place(place) {
        return Err((1, format!("Invalid PCI address format: {place:?}")));
    }
    let name = place.replace(':', "_");
    let folder = if driver == "i915" && place == FIRST { format!("{DEVICES}/i915") } else { format!("{DEVICES}/{driver}_{name}") };
    let kind = kind(&folder)?;
    let old = if driver == "i915" { old_engines(&folder) } else { Vec::new() };
    rights(mine, mine)?;
    let new = if driver == "xe" { new_engines(kind) } else { Vec::new() };
    let mut configs: Vec<_> = if driver == "xe" { vec![NEW_FREQUENCY] } else { old.clone() };
    configs.extend(if driver == "xe" { new.iter().flat_map(|(_, active, total)| [*active, *total]).collect() } else { vec![OLD_FREQUENCY, OLD_INTERRUPTS] });
    let group = Group::open(kind, &configs);
    rights(CapabilitySet::empty(), CapabilitySet::empty())?;
    let group = group?;
    let mut engines = [0; CLASSES];
    old.iter().filter_map(|c| old_class(*c)).for_each(|c| engines[c] += 1);
    let mut last = None;
    loop {
        let now = group.read()?;
        let text = if driver == "xe" { new_line(&new, last.as_ref(), &now) } else { old_line(&now, engines) };
        if !say(&text) {
            return Ok(());
        }
        last = Some(now);
        thread::sleep(Duration::from_secs(1));
    }
}

fn main() -> ExitCode {
    let words: Vec<_> = std::env::args().skip(1).collect();
    let end = match words.iter().map(|w| &**w).collect::<Vec<_>>()[..] {
        [driver @ ("i915" | "xe"), place] => run(driver, place),
        _ => Err((1, "the system statistics start this with a driver, i915 or xe, and the place of a card like 0000:00:02.0".into())),
    };
    match end {
        Ok(()) => ExitCode::SUCCESS,
        Err((number, why)) => {
            eprintln!("{why}");
            ExitCode::from(number)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert!(["0000:00:02.0", "0000:03:00.0", "10000:e1:1f.7", "abcd:EF:01.a"].into_iter().all(is_place));
        assert!(["", "0000:00:02", "0000:00:02.", "000:00:02.0", "0000:00:02.00", "0000:00:0/.0", "../0:00:02.0", "0000:00:02.0/..", "0000:00:02.0 ", "0000:00:02:0", "+000:00:02.0", "0000:00:00:02.0"].into_iter().all(|p| !is_place(p)));
    }

    #[test]
    fn numbers_of_counters() {
        assert_eq!(["config=0x1000", "config=8192", "config=0", "config=0xffffffffffffffff"].map(config), [Some(0x1000), Some(8192), Some(0), Some(u64::MAX)]);
        assert_eq!(["", "config=", "config=0x", "config=-1", "config=0x1 ", "event=0x1", "config=0x10000000000000000", "config=x"].map(config), [None; 8]);
        assert_eq!([0, 0x1010, 0x2000, 0x3000].map(old_class), [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!([1, 0x4000, OLD_FREQUENCY, u64::MAX].map(old_class), [None; 4]);
        assert_eq!(new_config(NEW_ACTIVE, 2, 3, 1), 0x1000_0000_0020_3002);
    }

    #[test]
    fn lines_of_the_older_driver() {
        let reading = Reading { time: 5, values: vec![(0, 10), (0x10, 21), (0x2000, 7), (OLD_FREQUENCY, 300), (OLD_INTERRUPTS, 4)] };
        assert_eq!(old_line(&reading, [2, 0, 1, 0]), "5|Frequency|300|Interrupts|4|Render|15|Copy|0|Video|7|Enhance|0");
        assert_eq!(old_line(&Reading { time: 0, values: vec![(0, u64::MAX), (0x10, 2)] }, [1, 0, 0, 0]), "0|Render|1|Copy|0|Video|0|Enhance|0");
    }

    #[test]
    fn lines_of_the_newer_driver() {
        let engines = [(0, 2, 3), (0, 0x1002, 0x1003), (1, 0x10_0002, 0x10_0003), (2, 0x20_0002, 0x20_0003)];
        let reading = |time, values: [u64; 7]| Reading { time, values: [4, 2, 3, 0x1002, 0x1003, 0x20_0002, 0x20_0003].into_iter().zip(values).collect() };
        let first = reading(1_000, [100, 10, 100, 10, 100, 5, 5]);
        assert_eq!(new_line(&engines, None, &first), "");
        assert_eq!(new_line(&engines, Some(&first), &reading(2_000_001_000, [2_700, 60, 200, 10, 200, 6, 8])), "|Frequency|1300|Render|25|Video|33");
        // Nothing has passed, or something runs backwards.
        assert_eq!(new_line(&engines, Some(&first), &first), "");
        assert_eq!(new_line(&engines, Some(&first), &reading(900, [90, 9, 200, 60, 200, 5, 6])), "|Render|50|Video|0");
    }

    #[test]
    fn nothing_without_a_card() {
        assert_eq!(run("i915", "../../etc").unwrap_err().0, 1);
        assert_eq!(run("xe", "ffff:ff:1f.7").unwrap_err().0, 1);
    }
}
