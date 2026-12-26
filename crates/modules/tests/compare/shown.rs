// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Folders that aren't on a disk of this computer: searches, tags and network shares.
use super::{PROGRAMS, begin_with, world_with};
use anyhow::{Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};
use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator};

const ONLY: [&str; 3] = ["statusnotifierwatcher", "baloosearchmodule", "smbwatcher"];
const NOTIFY: &str = "org.kde.KDirNotify";
/// Instead of KDE's, which needs a server: says when it starts and ends.
const HELPER: &str = "/usr/lib/kf6/smbnotifier";
const SCRIPT: &str = r#"#!/bin/sh
echo "+ $1" >> "$HOME/shares"
case "$1" in */done) exit 0;; */fails) exit 2;; esac
sleep 1000 &
trap 'kill $!; echo "- $1" >> "$HOME/shares"; exit 0' TERM
wait
"#;

struct Side {
    world: World,
    /// Two file managers
    windows: [Connection; 2],
    heard: Arc<Mutex<BTreeSet<String>>>,
}

impl Side {
    fn new(program: &str) -> Result<Self> {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            fs::write(HELPER, SCRIPT).expect("helper");
            fs::set_permissions(HELPER, fs::Permissions::from_mode(0o755)).expect("helper");
        });
        let mut world = world_with(program, &ONLY)?;
        let heard = Arc::new(Mutex::new(BTreeSet::new()));
        let ears = world.session.connect()?;
        let signals = MessageIterator::for_match_rule(MatchRule::builder().interface(NOTIFY)?.build(), &ears, Some(4096))?;
        let out = heard.clone();
        thread::spawn(move || {
            for signal in signals.flatten() {
                let (header, body) = (signal.header(), signal.body());
                let name = header.member().map_or("", |m| m.as_str()).to_owned();
                if name.starts_with("Files") {
                    let what = body.deserialize::<Vec<String>>().or_else(|_| body.deserialize::<String>().map(|s| vec![s]));
                    out.lock().expect("heard").insert(format!("{:?} {name} {what:?}", header.path().map(ToString::to_string)));
                }
            }
        });
        let _ = begin_with(&mut world, program, &ONLY)?;
        let windows = [world.session.connect()?, world.session.connect()?];
        Ok(Self { world, windows, heard })
    }

    fn say(&self, window: usize, what: &str, folder: &str) -> Result<()> { Ok(self.windows[window].emit_signal(None::<&str>, "/", NOTIFY, what, &folder)?) }

    fn heard(&self) -> BTreeSet<String> { std::mem::take(&mut *self.heard.lock().expect("heard")) }

    /// Which folders have a helper now
    fn watched(&self) -> Vec<String> {
        let mut out = Vec::new();
        for line in self.world.read("home/shares").unwrap_or_default().lines() {
            match line.split_at(2) {
                ("+ ", folder) if !folder.ends_with("done") && !folder.ends_with("fails") => out.push(folder.to_owned()),
                (_, folder) => out.retain(|f| f != folder),
            }
        }
        out.sort();
        out
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_searches() -> Result<()> {
    let sides = [Side::new(PROGRAMS[0])?, Side::new(PROGRAMS[1])?];
    let folders = ["baloosearch:/documents", "baloosearch:/?json=%7B%22a b%22: 1%7D", "tags:/red", "tags:/grün/b c", "timeline:/today", "file:///home", "tagsfile:/x", "smb://server/share"];
    let mut r = Random(4);
    let (mut open, mut heard) = (Vec::new(), 0);
    let paths: Vec<String> = (1..=0x17f_u32).filter_map(char::from_u32).filter(|c| *c != '/').map(|c| format!("/home/a{c}b {c}")).collect();
    for step in 0..150 {
        let folder = r.one(&folders);
        let what = match r.below(5) {
            // Who has it open already doesn't say so again.
            0 | 1 if !open.contains(&folder) => {
                open.push(folder);
                format!("opened {folder}")
            }
            2 if open.contains(&folder) => {
                open.retain(|f| *f != folder);
                format!("closed {folder}")
            }
            3 => "found".to_owned(),
            _ => "tagged".to_owned(),
        };
        let some: Vec<_> = (0..=r.below(4)).map(|_| r.one(&paths)).collect();
        for side in &sides {
            match what.split_once(' ') {
                Some(("opened", folder)) => side.say(0, "enteredDirectory", folder)?,
                Some((_, folder)) => side.say(0, "leftDirectory", folder)?,
                None if what == "found" => side.windows[1].emit_signal(None::<&str>, "/files", "org.kde.baloo", "updated", &())?,
                None if step < 2 => side.windows[1].emit_signal(None::<&str>, "/files", "org.kde", "changed", &(&paths,))?,
                None => side.windows[1].emit_signal(None::<&str>, "/files", "org.kde", "changed", &(&some,))?,
            }
        }
        thread::sleep(Duration::from_millis(60));
        let [theirs, ours] = [sides[0].heard(), sides[1].heard()];
        let words = |a: &BTreeSet<String>, b: &BTreeSet<String>| a.difference(b).flat_map(|l| l.split(", ")).filter(|w| !b.iter().any(|l| l.contains(w))).collect::<Vec<_>>().join(" ");
        ensure!(theirs == ours, "{step}: {what} with {open:?}\nonly KDE's: {}\nonly ours: {}", words(&theirs, &ours), words(&ours, &theirs));
        heard += ours.len();
    }
    println!("150 steps, {heard} heard, 0 differ");
    ensure!(heard > 100, "too little happened");
    // Unlike KDE's, ours knows that another window still shows it.
    let ours = &sides[1];
    let found = || -> Result<bool> {
        thread::sleep(Duration::from_millis(60));
        ours.windows[1].emit_signal(None::<&str>, "/files", "org.kde.baloo", "updated", &())?;
        thread::sleep(Duration::from_millis(60));
        Ok(ours.heard().iter().any(|h| h.contains("tags:/both")))
    };
    ours.say(0, "enteredDirectory", "tags:/both")?;
    ours.say(1, "enteredDirectory", "tags:/both")?;
    ours.say(0, "leftDirectory", "tags:/both")?;
    ensure!(found()?, "one window is still open");
    ours.say(1, "leftDirectory", "tags:/both")?;
    ensure!(!found()?, "both windows are closed");
    let gone = ours.world.session.connect()?;
    gone.emit_signal(None::<&str>, "/", NOTIFY, "enteredDirectory", &"tags:/both")?;
    ensure!(found()?, "it is open again");
    gone.close()?;
    ensure!(!found()?, "the program has ended");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_shares() -> Result<()> {
    let mut sides = [Side::new(PROGRAMS[0])?, Side::new(PROGRAMS[1])?];
    let folders = [
        "smb://server/share", "smb://server/share/a b", "smb://sam@server/grün/", "cifs://server/old", "smb:/share", "smb://server", "smb://server/", "smb:///", "smb:/", "smb://server//x",
        "smb://?kio-workgroup=HOME", "smb://[fe80::1]/six", "file:///share", "smb://server/done", "tags:/red",
    ];
    let compare = |what: &str| -> Result<usize> {
        // It takes a moment until a helper has started and written it down.
        for _ in 0..100 {
            if sides[0].watched() == sides[1].watched() {
                break;
            }
            thread::sleep(Duration::from_millis(30));
        }
        let [theirs, ours] = [&sides[0], &sides[1]].map(Side::watched);
        let logs = [&sides[0], &sides[1]].map(|s| s.world.read("home/shares").unwrap_or_default());
        ensure!(theirs == ours, "{what}: {ours:?} instead of {theirs:?}\n{}\n{}", logs[0], logs[1]);
        Ok(ours.len())
    };
    let mut r = Random(9);
    let mut open: Vec<&str> = Vec::new();
    let mut most = 0;
    for step in 0..90 {
        let folder = r.one(&folders);
        let (what, now) = if open.contains(&folder) { ("leftDirectory", false) } else { ("enteredDirectory", true) };
        sides.iter().try_for_each(|s| s.say(0, what, folder))?;
        open.retain(|f| *f != folder);
        open.extend(now.then_some(folder));
        thread::sleep(Duration::from_millis(150));
        most = most.max(compare(&format!("{step}: {what} {folder}, open are {open:?}"))?);
    }
    println!("90 steps, up to {most} watched, 0 differ");
    ensure!(most > 4, "too little happened");
    for folder in open {
        sides.iter().try_for_each(|s| s.say(0, "leftDirectory", folder))?;
    }
    thread::sleep(Duration::from_millis(200));
    ensure!(compare("all closed")? == 0, "still watched");
    // Only the last ten
    let many: Vec<_> = (0..13).map(|n| format!("smb://server/{n}")).collect();
    for (time, folder) in (1_800_000_001..).zip(&many) {
        sides.iter().try_for_each(|s| s.world.set_clock(time).and_then(|()| s.say(0, "enteredDirectory", folder)))?;
        thread::sleep(Duration::from_millis(20));
    }
    thread::sleep(Duration::from_millis(300));
    ensure!(compare("many")? == 10, "not ten");
    // Unlike with KDE's, the others get their turn.
    let ours = &sides[1];
    ours.say(0, "leftDirectory", &many[12])?;
    thread::sleep(Duration::from_millis(300));
    ensure!(ours.watched().contains(&many[2]) && ours.watched().len() == 10, "{:?}", ours.watched());
    // After a look at a printer, KDE's does nothing any more.
    for (side, name) in sides.iter().zip(["KDE's", "ours"]) {
        side.say(0, "enteredDirectory", "smb://server/laser?kio-printer=true")?;
        side.say(0, "enteredDirectory", "smb://server/after")?;
        thread::sleep(Duration::from_millis(500));
        println!("after a look at a printer, {name} still works: {}", side.watched().contains(&"smb://server/after".into()));
    }
    ensure!(sides[1].watched().contains(&"smb://server/after".into()), "{}", sides[1].world.end());
    Ok(())
}

/// The server may want a password first.
#[test]
#[ignore = "needs KDE's program"]
fn again() -> Result<()> {
    let sides = [Side::new(PROGRAMS[0])?, Side::new(PROGRAMS[1])?];
    sides.iter().try_for_each(|s| s.say(0, "enteredDirectory", "smb://server/fails"))?;
    let start = Instant::now();
    let mut times = [const { Vec::new() }; 2];
    while start.elapsed() < Duration::from_secs(43) {
        for (side, times) in sides.iter().zip(&mut times) {
            let tries = side.world.read("home/shares").unwrap_or_default().lines().count();
            if tries > times.len() {
                times.push(start.elapsed().as_secs_f32().round());
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    println!("tries after {times:?} seconds");
    ensure!(times[0] == times[1] && times[1].len() == 4, "not the same");
    Ok(())
}
