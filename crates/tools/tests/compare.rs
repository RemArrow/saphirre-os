// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our small tools next to KDE's, one call after the other in the same folder. Only for tests/services/compare.sh.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{PermissionsExt, chown, symlink};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use std::{fs, thread};
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;

#[path = "compare/looks.rs"]
mod looks;

#[path = "compare/programs.rs"]
mod programs;

#[path = "compare/settings.rs"]
mod settings;

#[path = "compare/themes.rs"]
mod themes;

const OURS: &str = "/work/target/release/saphirre-tools";
/// Somebody who may not do everything
const SOMEBODY: u32 = 1000;

/// Everything on a bus, whoever it is for
struct Ear {
    mouth: Connection,
    heard: Receiver<String>,
}

impl Ear {
    fn new(world: &World) -> Result<Self> {
        let (bus, mouth) = (world.session.connect()?, world.session.connect()?);
        bus.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus.Monitoring"), "BecomeMonitor", &(&[] as &[&str], 0u32))?;
        let (tell, heard) = channel();
        thread::spawn(move || {
            for message in MessageIterator::from(bus).flatten() {
                let header = message.header();
                let kind = message.message_type();
                if !matches!(kind, Type::Signal | Type::MethodCall) || header.destination().is_some_and(|d| d == "org.freedesktop.DBus") || header.sender().is_some_and(|s| s == "org.freedesktop.DBus") {
                    continue;
                }
                let part = |p: Option<String>| p.unwrap_or_default();
                let changed = message.body().deserialize::<BTreeMap<String, Vec<Vec<u8>>>>().map(|all| all.iter().map(|(group, keys)| format!("{group:?} {:?}", keys.iter().map(|k| shown(k)).collect::<Vec<_>>())).collect::<Vec<_>>().join(", "));
                let body = changed.unwrap_or_else(|_| message.body().deserialize::<zbus::zvariant::Structure>().map(|b| b.to_string()).unwrap_or_default());
                // Names of programs on the bus are different every time.
                let to = part(header.destination().map(ToString::to_string).filter(|d| !d.starts_with(':')));
                let line = format!("{kind:?} {to} {} {}.{} {body}", part(header.path().map(ToString::to_string)), part(header.interface().map(ToString::to_string)), part(header.member().map(ToString::to_string)));
                if tell.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self { mouth, heard })
    }

    /// What was said since the last time
    fn hear(&self) -> Result<Vec<String>> {
        self.mouth.emit_signal(None::<&str>, "/", "test.Ear", "End", &())?;
        let mut all = Vec::new();
        loop {
            let line = self.heard.recv_timeout(Duration::from_secs(10)).context("the bus is silent")?;
            if line.contains("test.Ear.End") {
                return Ok(all);
            }
            all.push(line);
        }
    }
}

#[derive(Clone, Default)]
enum What {
    #[default]
    Folder,
    File(Vec<u8>),
    Link(String),
}

/// One call, and the files before it
#[derive(Clone, Default)]
struct Case {
    files: Vec<(String, What, u32)>,
    arguments: Vec<OsString>,
    variables: Vec<(String, OsString)>,
    is_somebody: bool,
    /// Whether somebody answers for the compositor and the panels
    has_desktop: bool,
}

#[derive(Clone, Default, PartialEq)]
struct Seen {
    code: Option<i32>,
    out: Vec<u8>,
    complaints: Vec<String>,
    files: BTreeMap<String, (u32, Vec<u8>)>,
    said: Vec<String>,
}

/// Where both work: files in `config`, `system`, `more` and `home` of its folder
struct Stage {
    world: World,
    ear: Ear,
    desktop: Connection,
}

const DESKTOP: [&str; 2] = ["org.kde.KWin", "org.kde.plasmashell"];

const FOLDERS: [&str; 4] = ["config", "system", "more", "home"];

impl Stage {
    fn new() -> Result<Self> {
        let world = World::new("UTC")?;
        fs::set_permissions(&world.folder, fs::Permissions::from_mode(0o755))?;
        let desktop = world.session.connect()?;
        let bus = desktop.clone();
        thread::spawn(move || {
            for message in MessageIterator::from(bus.clone()).flatten().filter(|m| m.message_type() == Type::MethodCall) {
                if bus.reply(&message.header(), &()).is_err() {
                    break;
                }
            }
        });
        Ok(Self { ear: Ear::new(&world)?, world, desktop })
    }

    fn folder(&self) -> &str { self.world.folder.to_str().unwrap_or_default() }

    fn set(&self, case: &Case) -> Result<()> {
        for name in FOLDERS {
            let folder = self.world.folder.join(name);
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir(&folder)?;
        }
        for (name, what, _) in &case.files {
            let path = self.world.folder.join(name);
            fs::create_dir_all(path.parent().context("no folder")?)?;
            match what {
                What::Folder => fs::create_dir_all(&path)?,
                What::File(bytes) => fs::write(&path, bytes)?,
                What::Link(to) => symlink(to, &path)?,
            }
        }
        let owner = if case.is_somebody { SOMEBODY } else { 0 };
        for name in FOLDERS {
            own(&self.world.folder.join(name), owner)?;
        }
        for (name, what, mode) in &case.files {
            if !matches!(what, What::Link(_)) && *mode != 0 {
                fs::set_permissions(self.world.folder.join(name), fs::Permissions::from_mode(*mode & 0o7777))?;
            }
        }
        Ok(())
    }

    fn command(&self, program: &str, name: &str, case: &Case) -> Command {
        let mut c = self.world.command(program);
        c.arg0(name).env_remove("LD_PRELOAD").env("QT_QPA_PLATFORM", "offscreen").env("XDG_CONFIG_DIRS", format!("{0}/system:{0}/more", self.folder()));
        c.args(&case.arguments).envs(case.variables.iter().map(|(n, v)| (n, v))).current_dir(self.world.folder.join("home")).stdin(Stdio::null());
        if case.is_somebody {
            c.uid(SOMEBODY).gid(SOMEBODY);
        }
        c
    }

    fn run(&self, program: &str, name: &str, case: &Case) -> Result<Seen> {
        self.set(case)?;
        for name in DESKTOP {
            if case.has_desktop { self.desktop.request_name(name)? } else { _ = self.desktop.release_name(name)? }
        }
        let output = self.command(program, name, case).output()?;
        let files = FOLDERS.iter().try_fold(BTreeMap::new(), |mut all, name| look(&self.world.folder, name, &mut all).map(|()| all))?;
        // KDE's libraries write remarks for developers.
        let is_remark = |l: &&str| l.is_empty() || ["kf.", "qt.", "org.kde.", "Detected locale", "Qt depends on", "If this causes", "for more information"].iter().any(|s| l.starts_with(s));
        let complaints = String::from_utf8_lossy(&output.stderr).lines().filter(|l| !is_remark(l)).map(str::to_owned).collect();
        Ok(Seen { code: output.status.code(), out: output.stdout, complaints, files, said: self.ear.hear()? })
    }

    /// KDE's, and then ours. Its notices get lost sometimes, so it may try again.
    fn both(&self, name: &str, case: &Case) -> Result<[Seen; 2]> {
        let mine = self.run(OURS, name, case)?;
        let mut theirs = Seen::default();
        for _ in 0..12 {
            theirs = self.run(&format!("/usr/bin/{name}"), name, case)?;
            let count = |s: &Seen| s.said.iter().filter(|s| is_about_us(s)).count();
            if theirs.said.len() >= mine.said.len() && count(&theirs) >= count(&mine) {
                break;
            }
            LOST.fetch_add(1, Ordering::Relaxed);
        }
        Ok([theirs, mine])
    }
}

/// What the tools for themes say
fn is_about_us(said: &str) -> bool {
    ["kconfig.notify", "KGlobalSettings", "BlendChanges", "evaluateScript", "KIconLoader", "KDEPlatformTheme", "org.kde.KWin.reloadConfig", "loadLookAndFeelDefaultLayout"].iter().any(|n| said.contains(n))
}

/// How often KDE's ended before anybody heard it
static LOST: AtomicU32 = AtomicU32::new(0);

fn own(path: &Path, owner: u32) -> Result<()> {
    if path.is_symlink() {
        return Ok(());
    }
    chown(path, Some(owner), Some(owner))?;
    if path.is_dir() {
        fs::read_dir(path)?.try_for_each(|e| own(&e?.path(), owner))?;
    }
    Ok(())
}

fn look(root: &Path, name: &str, all: &mut BTreeMap<String, (u32, Vec<u8>)>) -> Result<()> {
    let path = root.join(name);
    // What a tool has started can still come and go in here.
    let Ok(about) = fs::symlink_metadata(&path) else { return Ok(()) };
    let bytes = if about.is_symlink() { fs::read_link(&path)?.into_os_string().into_vec() } else if about.is_file() { fs::read(&path)? } else { Vec::new() };
    all.insert(name.into(), (about.permissions().mode(), bytes));
    if about.is_dir() {
        for entry in fs::read_dir(&path)? {
            look(root, &format!("{name}/{}", entry?.file_name().to_string_lossy()), all)?;
        }
    }
    Ok(())
}

fn shown(bytes: &[u8]) -> String { bytes.escape_ascii().to_string().replace("\\n", "\n") }

fn describe(case: &Case, [theirs, mine]: &[Seen; 2]) -> String {
    let words: Vec<_> = case.arguments.iter().map(|a| shown(a.as_bytes())).collect();
    let mut out = format!("\n=== {words:?} {:?} somebody: {}\n", case.variables, case.is_somebody);
    for (name, what, mode) in &case.files {
        out += &match what {
            What::Folder => format!("--- {name}/ {mode:o}\n"),
            What::File(bytes) => format!("--- {name} {mode:o}\n{}\n", shown(bytes)),
            What::Link(to) => format!("--- {name} -> {to}\n"),
        };
    }
    let same = theirs.said.iter().zip(&mine.said).take_while(|(a, b)| a == b).count();
    for (side, seen) in [("KDE", theirs), ("ours", mine)] {
        out += &format!("+++ {side}: {:?} {:?} {:?}, after {same} messages: {:?}\n", seen.code, shown(&seen.out), seen.complaints, &seen.said[same..]);
        for (name, (mode, bytes)) in &seen.files {
            let other = if side == "KDE" { mine } else { theirs };
            if other.files.get(name) != Some(&(*mode, bytes.clone())) {
                out += &format!("+++ {side}: {name} {mode:o}\n{}\n", shown(bytes));
            }
        }
    }
    out
}

/// All cases with a little less in them
fn less(case: &Case) -> Vec<Case> {
    let mut all = Vec::new();
    let mut without = |change: &dyn Fn(&mut Case)| {
        let mut new = case.clone();
        change(&mut new);
        all.push(new);
    };
    (0..case.files.len()).for_each(|n| without(&|c| _ = c.files.remove(n)));
    (0..case.variables.len()).for_each(|n| without(&|c| _ = c.variables.remove(n)));
    (0..case.arguments.len()).for_each(|n| without(&|c| _ = c.arguments.remove(n)));
    for (n, (_, what, _)) in case.files.iter().enumerate() {
        let What::File(bytes) = what else { continue };
        let lines: Vec<_> = bytes.split_inclusive(|b| *b == b'\n').collect();
        (0..lines.len()).for_each(|l| without(&|c| c.files[n].1 = What::File([&lines[..l], &lines[l + 1..]].concat().concat())));
    }
    all
}

/// Ours doesn't lock a group in the user's file because the system does, but keeps the lock of one with nothing in it. It writes
/// the lock of a deleted key so that KDE's programs find it.
fn forget_locks(case: &Case, seen: &mut [Seen; 2]) {
    if !has_lock(case) {
        return;
    }
    for (_, bytes) in seen.iter_mut().flat_map(|s| s.files.values_mut()) {
        *bytes = without_empty(&String::from_utf8_lossy(bytes).replace("][$i]\n", "]\n").replace("[$di]\n", "[$id]\n")).into_bytes();
    }
}

/// Settings without the groups that have nothing in them
fn without_empty(text: &str) -> String {
    let text = "\n".to_owned() + text;
    // What comes first has no name.
    let groups = text.split("\n[").enumerate().map(|(i, g)| if i == 0 { g.trim().to_owned() } else { format!("[{}", g.trim_end()) });
    groups.filter(|g| !g.is_empty() && (!g.starts_with('[') || g.contains('\n'))).collect::<Vec<_>>().join("\n\n")
}

fn has_lock(case: &Case) -> bool { case.files.iter().any(|(_, what, _)| matches!(what, What::File(bytes) if bytes.windows(2).any(|w| w == b"[$"))) }

fn before<'a>(case: &'a Case, name: &str) -> Option<&'a Vec<u8>> { case.files.iter().rev().find_map(|(n, what, _)| if let What::File(bytes) = what { (n == name).then_some(bytes) } else { None }) }

/// Whether all settings of the user are what they were
fn is_as_before(case: &Case, seen: &Seen) -> bool {
    // The mode says that it's a file.
    seen.files.iter().filter(|(name, (mode, _))| name.starts_with("config/") && mode & 0o170000 == 0o100000).all(|(name, (_, bytes))| before(case, name) == Some(bytes))
        && case.files.iter().all(|(name, what, _)| !name.starts_with("config/") || !matches!(what, What::File(_)) || seen.files.contains_key(name))
}

/// Many random calls. `settle` takes away what is different on purpose.
fn compare(rounds: u64, make: impl Fn(&mut Random, &str) -> (&'static str, Case) + Sync, settle: impl Fn(&Case, &mut [Seen; 2]) + Sync) -> Result<()> {
    let [bad, done] = [0; 2].map(AtomicU32::new);
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let work = |thread: u64| -> Result<()> {
        let (stage, mut r) = (Stage::new()?, Random(seed * 7919 + thread * 977 + 13));
        for _ in 0..rounds {
            let (name, case) = make(&mut r, stage.folder());
            let look = |case: &Case| -> Result<_> {
                let mut seen = stage.both(name, case)?;
                settle(case, &mut seen);
                Ok(seen)
            };
            let mut seen = look(&case)?;
            done.fetch_add(1, Ordering::Relaxed);
            if seen[0] != seen[1] && bad.fetch_add(1, Ordering::Relaxed) < 12 {
                // The smallest case is easier to read.
                let mut case = case;
                'smaller: loop {
                    for new in less(&case) {
                        let now = look(&new)?;
                        if now[0] != now[1] {
                            (case, seen) = (new, now);
                            continue 'smaller;
                        }
                    }
                    break;
                }
                println!("{name}{}", describe(&case, &seen));
            }
        }
        Ok(())
    };
    thread::scope(|scope| {
        let threads: Vec<_> = (0..5).map(|i| scope.spawn({ let work = &work; move || work(i + 1) })).collect();
        threads.into_iter().try_for_each(|t| t.join().expect("a thread failed"))
    })?;
    let [bad, done, lost] = [&bad, &done, &LOST].map(|a| a.load(Ordering::Relaxed));
    println!("{done} calls: {bad} differ, KDE's lost {lost} notices");
    ensure!(bad == 0);
    Ok(())
}

/// Says at the end how much memory a program has had, in kB: all, and what no other program can share with it
const PEAK: &str = r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
__attribute__((destructor)) static void end(void) {
    char line[256];
    long all = 0, own = 0, n;
    FILE *in = fopen("/proc/self/status", "r"), *out = fopen(getenv("PEAK"), "w");
    while (in && fgets(line, sizeof line, in)) {
        if (sscanf(line, "VmHWM: %ld", &n) == 1) all = n;
        if (sscanf(line, "RssAnon: %ld", &n) == 1) own = n;
    }
    if (out) fprintf(out, "%ld kB, %ld kB of its own", all, own), fclose(out);
}"#;

/// Time and memory of one call
fn cost(name: &str, case: &Case) -> Result<()> {
    let stage = Stage::new()?;
    stage.set(case)?;
    let [source, library, peak] = ["peak.c", "peak.so", "peak"].map(|f| stage.world.folder.join(f));
    fs::write(&source, PEAK)?;
    ensure!(Command::new("gcc").args(["-shared", "-fPIC", "-o"]).args([&library, &source]).status()?.success(), "no gcc");
    for (side, program) in [("KDE's", format!("/usr/bin/{name}")), ("ours", OURS.into())] {
        let mut times: Vec<_> = (0..40).map(|_| -> Result<Duration> {
            let start = Instant::now();
            stage.command(&program, name, case).output()?;
            Ok(start.elapsed())
        }).collect::<Result<_>>()?;
        times.sort();
        stage.command(&program, name, case).env("LD_PRELOAD", &library).env("PEAK", &peak).output()?;
        println!("{name}, {side}: {:.1} ms, {}", times[times.len() / 2].as_secs_f64() * 1000., fs::read_to_string(&peak)?);
    }
    Ok(())
}

fn words(all: &[&str]) -> Vec<OsString> { all.iter().map(|w| OsStr::new(w).to_owned()).collect() }
