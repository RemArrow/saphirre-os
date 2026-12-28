// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The programs for the counters of Intel cards. The cards are made up: tests/services/counters.c answers in place of the
//! kernel, and the folders of the kernel are ours. Nothing here opens a counter of this computer.
//!
//! Different on purpose:
//! - Ours is one program for both drivers, and the driver comes first.
//! - It has given up all rights before the first line, and those that it doesn't need at once. KDE's keep theirs.
//! - The place of a card has to look like one for both drivers.
//! - A file about an engine with something odd in it is no engine. KDE's takes `config=x` for the first one.
use super::*;
use std::io::Read;

const PLACE: &str = "/sys/bus/event_source/devices";
const DRIVERS: [&str; 2] = ["i915", "xe"];

fn shim() -> Result<&'static str> {
    static BUILT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let file = "/run/counters.so";
    let done = BUILT.get_or_init(|| Command::new("gcc").args(["-O2", "-shared", "-fPIC", "-o", file, "/src/tests/services/counters.c"]).status().is_ok_and(|s| s.success()));
    ensure!(*done, "counters.c doesn't build");
    Ok(file)
}

/// A program that sees the cards in `folder/cards`, and counters that COUNTERS decides about
fn command(who: usize, driver: usize, place: &str, folder: &Path, counters: &str) -> Result<Command> {
    let mut c = Command::new("unshare");
    c.args(["--mount", "--propagation", "private", "sh", "-c", &format!("mount --bind {} {PLACE} && exec \"$@\"", folder.join("cards").display()), "sh"]);
    // Only for the program itself
    c.args(["env", &format!("LD_PRELOAD={}", shim()?), &format!("COUNTERS={counters}")]);
    if who == 0 { c.arg(["/usr/lib/ksystemstats_intel_helper", "/usr/lib/ksystemstats_xe_helper"][driver]) } else { c.args([&ours("saphirre-gpu-counters"), DRIVERS[driver]]) };
    c.arg(place).stdin(Stdio::null());
    Ok(c)
}

/// What a program writes, how it ends, and what it has asked the kernel for
fn story(who: usize, driver: usize, place: &str, folder: &Path, seed: u64, times: usize) -> Result<(String, Option<i32>, Vec<String>)> {
    let log = folder.join(format!("log{who}"));
    let _ = fs::remove_file(&log);
    let out = command(who, driver, place, folder, &format!("{seed} {times} {}", log.display()))?.output()?;
    let asked = fs::read_to_string(&log).unwrap_or_default().lines().map(str::to_owned).collect();
    Ok((String::from_utf8(out.stdout)?, out.status.code(), asked))
}

fn world() -> Result<World> {
    limit(TIME);
    World::new("UTC")
}

#[test]
#[ignore = "needs KDE's program"]
fn same_lines() -> Result<()> {
    let world = world()?;
    let mut r = Random(2026);
    let (mut lines, mut refused) = (0, 0);
    for round in 0..500u64 {
        let driver = r.below(2) as usize;
        let place = r.one(&["0000:00:02.0", "0000:03:00.0", "0000:e3:1f.a", "abcd:00:02.0"]);
        let first = driver == 0 && place == "0000:00:02.0";
        let name = if first { "i915".into() } else { format!("{}_{}", DRIVERS[driver], place.replace(':', "_")) };
        let card = world.folder.join("cards").join(&name);
        let _ = fs::remove_dir_all(world.folder.join("cards"));
        fs::create_dir_all(card.join("events"))?;
        if r.below(20) != 0 {
            fs::write(card.join("type"), r.one(&["10\n", "28\n", "4711", "\n", "x\n", " 12 \n"]))?;
        }
        for class in 0..4u64 {
            for number in 0..r.below(4) {
                let config = match r.below(20) {
                    0 => "event=0x1\n".into(),
                    1 => format!("config=0x{:x}\n", (class + 5) << 12),
                    2 => format!("config=0x{:x}\n", class << 12 | 3),
                    3 => format!("config={}\n", class << 12 | number << 4),
                    4 => String::new(),
                    _ => format!("config=0x{:x}\n", class << 12 | number << 4),
                };
                fs::write(card.join(format!("events/e{class}{number}-busy")), config)?;
            }
        }
        fs::write(card.join("events/interrupts"), "config=0x100002\n")?;
        fs::write(card.join("events/rcs0-wait"), "config=0x1\n")?;
        fs::create_dir(card.join("events/folder-busy"))?;
        let other = r.below(15) == 0;
        let place = if other { "0000:07:00.0" } else { place };
        let (seed, times) = (r.below(1_000_000), 1 + r.below(6) as usize);
        let [mut kde, mut own] = [story(0, driver, place, &world.folder, seed, times)?, story(1, driver, place, &world.folder, seed, times)?];
        // The rights are another test. KDE's opens the engines in the order in which they are on the disk.
        for side in [&mut kde, &mut own] {
            side.2.retain(|l| !l.starts_with("rights"));
            side.2.sort();
        }
        // The older driver's first one can be another engine then, and its place in the group doesn't count.
        for side in [&mut kde.2, &mut own.2] {
            side.iter_mut().for_each(|l| *l = l.replace("group new", "group first"));
            side.sort();
        }
        ensure!(kde == own, "round {round}, {driver} {place} {seed} {times}: {kde:#?}\ninstead\n{own:#?}");
        lines += kde.0.lines().count();
        refused += usize::from(kde.0.is_empty());
    }
    println!("{lines} lines are the same, 0 differ, and {refused} cards that neither can read");
    ensure!(lines > 800 && refused > 20, "that's not enough");
    Ok(())
}

/// One right to open the counters, and none when the first line is written
#[test]
#[ignore = "needs KDE's program"]
fn rights() -> Result<()> {
    let world = world()?;
    for (driver, name) in ["i915", "xe_0000_00_02.0"].into_iter().enumerate() {
        let card = world.folder.join("cards").join(name);
        fs::create_dir_all(card.join("events"))?;
        fs::write(card.join("type"), "10\n")?;
        for who in [0, 1] {
            let (_, _, asked) = story(who, driver, "0000:00:02.0", &world.folder, 3, 2)?;
            let rights: Vec<_> = asked.iter().filter_map(|l| l.strip_prefix("rights ")).collect();
            println!("{} {name}: {rights:?}", WHO[who]);
            let number = |i: usize| -> Result<[u64; 2]> {
                let words: Vec<_> = rights.get(i).context("no rights")?.split(' ').collect();
                Ok([u64::from_str_radix(words[1], 16)?, u64::from_str_radix(words[2], 16)?])
            };
            const PERFMON: u64 = 1 << 38;
            ensure!(if who == 0 { number(0)? == number(1)? && number(1)?[1] & PERFMON != 0 } else { number(0)? == [PERFMON; 2] && number(1)? == [0; 2] }, "{} {rights:?}", WHO[who]);
        }
    }
    Ok(())
}

/// What anybody can type, without a made-up card
#[test]
#[ignore = "needs KDE's program"]
fn odd_places() -> Result<()> {
    let world = world()?;
    let trap = world.folder.join("cards/i915_trap");
    fs::create_dir_all(trap.join("events"))?;
    fs::write(trap.join("type"), "1\n")?;
    let mut opened = Vec::new();
    for driver in [0, 1] {
        for place in ["", "/etc", "..", "../../../../run", "trap", "0000:00:02.0/..", "0000:00:02.0\n", "-h", "0000:00:02.0 "] {
            let [kde, own] = [story(0, driver, place, &world.folder, 3, 1)?, story(1, driver, place, &world.folder, 3, 1)?];
            ensure!(own.0.is_empty() && own.1 == Some(1) && own.2.is_empty(), "{place:?}: {own:?}");
            if !kde.2.is_empty() {
                opened.push(place);
            }
        }
    }
    println!("KDE's opened counters for {opened:?}, ours for none.");
    ensure!(opened == ["trap"], "{opened:?}");
    Ok(())
}

/// The program that reads it goes away. Nobody stays behind.
#[test]
#[ignore = "needs KDE's program"]
fn ends_without_a_reader() -> Result<()> {
    let world = world()?;
    let card = world.folder.join("cards/i915");
    fs::create_dir_all(card.join("events"))?;
    fs::write(card.join("type"), "10\n")?;
    for who in [0, 1] {
        let mut c = command(who, 0, "0000:00:02.0", &world.folder, "3 1000000000 /dev/null")?;
        let mut running = Running(c.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?);
        let mut out = running.0.stdout.take().context("no output")?;
        out.read_exact(&mut [0; 10])?;
        drop(out);
        until("it has ended", || running.0.try_wait().ok().flatten()).with_context(|| WHO[who])?;
    }
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    let world = world()?;
    let card = world.folder.join("cards/i915");
    fs::create_dir_all(card.join("events"))?;
    fs::write(card.join("type"), "10\n")?;
    for who in [0, 1] {
        let mut times: Vec<_> = (0..21).map(|_| -> Result<_> {
            let start = Instant::now();
            story(who, 0, "0000:00:02.0", &world.folder, 3, 1)?;
            Ok(start.elapsed().as_micros())
        }).collect::<Result<_>>()?;
        times.sort_unstable();
        // Nobody reads what it writes, so it waits in the end.
        let running = Running(command(who, 0, "0000:00:02.0", &world.folder, "3 1000000000 /dev/null")?.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?);
        thread::sleep(Duration::from_secs(1));
        let memory = fs::read_to_string(format!("/proc/{}/smaps_rollup", running.0.id()))?;
        let own: u64 = memory.lines().filter(|l| l.starts_with("Private")).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum();
        println!("{} counters: {:.1} ms from the start to the first line and the end, {own} kB of its own", WHO[who], times[10] as f64 / 1000.);
    }
    Ok(())
}
