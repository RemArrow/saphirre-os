// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our tools that open and start things next to KDE's, one call after the other in the same folder. Nothing is really
//! started: a made-up systemd writes down what it is asked for. Only for tests/services/compare.sh.
use anyhow::{Context, Result, ensure};
use jiff::Timestamp;
use saphirre_kde::testing::{Random, World};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{PermissionsExt, chown, symlink};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::zvariant::{ObjectPath, OwnedValue, Structure, Value};

#[path = "compare/kinds.rs"]
mod kinds;

#[path = "compare/open.rs"]
mod open;

#[path = "compare/small.rs"]
mod small;

#[path = "compare/start.rs"]
mod start;

#[path = "compare/trash.rs"]
mod trash;

const OURS: &str = "/work/target/release/saphirre-open";
/// KDE's programs move here. In their old place is a script that says when ours has called one of them.
const THEIRS: &str = "/usr/lib/theirs";
const NAMES: [&str; 9] = ["kbroadcastnotification", "kde-inhibit", "kde-open", "kde-systemd-start-condition", "kioclient", "kmimetypefinder", "kstart", "ktrash6", "plasma-open-settings"];
/// What ours ends with if it has called KDE's
const HANDED: i32 = 99;
/// Somebody who may not do everything
const SOMEBODY: u32 = 1000;
const SYSTEMD: &str = "org.freedesktop.systemd1";
const UNIT: &str = "/org/freedesktop/systemd1/unit/one";

/// What systemd is asked to start: its name, what to do if it is there, what it is like, and what else
type Order = (String, String, Vec<(String, OwnedValue)>, Vec<(String, Vec<(String, OwnedValue)>)>);

fn prepare() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        fs::create_dir_all(THEIRS).expect("folder");
        for name in NAMES {
            let (old, new) = (format!("/usr/bin/{name}"), format!("{THEIRS}/{name}"));
            fs::copy(&old, &new).expect("KDE's program");
            fs::remove_file(&old).expect("KDE's program");
            fs::write(&old, format!("#!/bin/sh\nexit {HANDED}\n")).expect("script");
            fs::set_permissions(&old, fs::Permissions::from_mode(0o755)).expect("script");
        }
        let _ = Command::new("localedef").args(["-i", "de_DE", "-f", "UTF-8", "de_DE.UTF-8"]).output();
    });
}

/// Answers like systemd and like programs that can be asked to show themselves
fn answer(bus: &Connection) -> Result<()> {
    // Those with this in their names start, but end at once.
    let mut is_broken = false;
    for message in MessageIterator::from(bus.clone()) {
        let message = message?;
        let header = message.header();
        if message.message_type() != Type::MethodCall {
            continue;
        }
        let to = header.destination().map(ToString::to_string).unwrap_or_default();
        match &*header.member().map(ToString::to_string).unwrap_or_default() {
            "Get" => bus.reply(&header, &Value::from("261.2-1-arch"))?,
            "StartTransientUnit" => {
                let (name, _, about, _): Order = message.body().deserialize()?;
                // Programs with this in their names don't start.
                if about.iter().any(|(k, v)| k == "Description" && v.to_string().contains("refused")) {
                    bus.reply_error(&header, "org.freedesktop.DBus.Error.InvalidArgs", &"No")?;
                    continue;
                }
                is_broken = about.iter().any(|(k, v)| k == "Description" && v.to_string().contains("broken"));
                let job = ObjectPath::try_from("/org/freedesktop/systemd1/job/1")?;
                bus.reply(&header, &job)?;
                let (place, face) = ("/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager");
                bus.emit_signal(None::<&str>, place, face, "UnitNew", &(&name, ObjectPath::try_from(UNIT)?))?;
                bus.emit_signal(None::<&str>, place, face, "JobRemoved", &(1u32, &job, &name, if is_broken { "failed" } else { "done" }))?;
            }
            "GetUnit" => bus.reply(&header, &ObjectPath::try_from(UNIT)?)?,
            "GetAll" => {
                let about = BTreeMap::from([("ActiveState", Value::from(if is_broken { "failed" } else { "active" })), ("ExecMainPID", 7u32.into()), ("ExecMainCode", 1i32.into()), ("ExecMainStatus", if is_broken { 203i32 } else { 0 }.into())]);
                bus.reply(&header, &about)?;
            }
            "Activate" if to.ends_with("Broken") => bus.reply_error(&header, "org.test.Error", &"I don't want to")?,
            _ => bus.reply(&header, &())?,
        }
    }
    Ok(())
}

/// Everything that matters on both buses, whoever it is for
struct Ear {
    mouths: [Connection; 2],
    heard: Receiver<String>,
}

fn told(message: &zbus::Message) -> Option<String> {
    let header = message.header();
    let part = |p: Option<String>| p.unwrap_or_default();
    let (to, member) = (part(header.destination().map(ToString::to_string)), part(header.member().map(ToString::to_string)));
    let is_own = |name: &str| name == "org.freedesktop.DBus";
    if !matches!(message.message_type(), Type::Signal | Type::MethodCall) || is_own(&to) || header.sender().is_some_and(|s| is_own(s)) {
        return None;
    }
    // How to ask whether something runs is up to each of them.
    if to == SYSTEMD && member != "StartTransientUnit" || ["UnitNew", "JobRemoved"].contains(&&*member) {
        return None;
    }
    let body = match message.body().deserialize::<Order>() {
        Ok((name, mode, mut about, more)) if member == "StartTransientUnit" => {
            let name = name.split_once('@').filter(|(_, n)| n.len() == 40 && n.as_bytes()[12] == b'4').map_or(name.clone(), |(n, _)| format!("{n}@*"));
            for (key, value) in &mut about {
                if key == "Environment" {
                    let mut all: Vec<String> = value.try_clone().ok()?.try_into().ok()?;
                    all.sort();
                    *value = Value::from(all).try_into().ok()?;
                }
            }
            about.sort_by(|a, b| a.0.cmp(&b.0));
            format!("{name} {mode} {} {more:?}", about.iter().map(|(k, v)| format!("\n    {k}={}", **v)).collect::<String>())
        }
        _ => message.body().deserialize::<Structure>().map(|b| b.to_string()).unwrap_or_default(),
    };
    // Names of programs on the bus are different every time.
    let to = Some(to).filter(|d| !d.starts_with(':')).unwrap_or_default();
    Some(format!("{to} {} {}.{member} {body}", part(header.path().map(ToString::to_string)), part(header.interface().map(ToString::to_string))))
}

impl Ear {
    fn new(world: &World) -> Result<Self> {
        let (mouths, systemd) = ([world.session.connect()?, world.system.connect()?], world.session.connect()?);
        for name in [SYSTEMD, "org.test.Shows", "org.test.dash-ed", "org.test.Broken", "org.freedesktop.ScreenSaver", "org.freedesktop.Notifications", "org.kde.KWin.NightLight"] {
            systemd.request_name(name)?;
        }
        thread::spawn(move || answer(&systemd));
        let (tell, heard) = channel();
        for bus in [world.session.connect()?, world.system.connect()?] {
            bus.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus.Monitoring"), "BecomeMonitor", &(&[] as &[&str], 0u32))?;
            let tell = tell.clone();
            thread::spawn(move || MessageIterator::from(bus).flatten().filter_map(|m| told(&m)).try_for_each(|line| tell.send(line)));
        }
        Ok(Self { mouths, heard })
    }

    /// What was said since the last time
    fn hear(&self) -> Result<Vec<String>> {
        self.mouths.iter().try_for_each(|m| m.emit_signal(None::<&str>, "/", "test.Ear", "End", &()))?;
        let (mut all, mut ends) = (Vec::new(), 0);
        while ends < self.mouths.len() {
            let line = self.heard.recv_timeout(Duration::from_secs(10)).context("a bus is silent")?;
            if line.contains("test.Ear.End") { ends += 1 } else { all.push(line) }
        }
        Ok(all)
    }
}

#[derive(Clone, Default)]
enum What {
    #[default]
    Folder,
    File(Vec<u8>),
    Link(String),
}

/// One call, and the files before it. Their names can have any bytes.
#[derive(Clone, Default)]
struct Case {
    files: Vec<(OsString, What, u32)>,
    arguments: Vec<OsString>,
    variables: Vec<(String, OsString)>,
    input: Vec<u8>,
    is_somebody: bool,
}

#[derive(Clone, Default, PartialEq)]
struct Seen {
    code: Option<i32>,
    out: Vec<u8>,
    complaints: Vec<String>,
    files: BTreeMap<OsString, (u32, Vec<u8>)>,
    said: Vec<String>,
}

/// Where both work: files in these folders
struct Stage {
    world: World,
    ear: Ear,
    /// KDE's waits for an answer if it shows a window.
    patience: Duration,
}

const FOLDERS: [&str; 5] = ["config", "system", "data", "more", "home"];

impl Stage {
    fn new() -> Result<Self> {
        prepare();
        let world = World::new("UTC")?;
        fs::set_permissions(&world.folder, fs::Permissions::from_mode(0o755))?;
        fs::create_dir(world.folder.join("kinds"))?;
        symlink("/usr/share/mime", world.folder.join("kinds/mime"))?;
        symlink("/usr/share/locale", world.folder.join("kinds/locale"))?;
        Ok(Self { ear: Ear::new(&world)?, world, patience: Duration::from_secs(4) })
    }

    fn folder(&self) -> &str { self.world.folder.to_str().unwrap_or_default() }

    fn set(&self, case: &Case) -> Result<()> {
        for name in FOLDERS.into_iter().chain(["cache"]) {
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
        for name in FOLDERS.into_iter().chain(["cache"]) {
            own(&self.world.folder.join(name), owner)?;
        }
        for (name, what, mode) in &case.files {
            let path = self.world.folder.join(name);
            // A mode with this belongs to the administrator.
            if mode & 0o100_000 != 0 {
                chown(&path, Some(0), Some(0))?;
            }
            if !matches!(what, What::Link(_)) && *mode != 0 {
                fs::set_permissions(path, fs::Permissions::from_mode(*mode & 0o7777))?;
            }
        }
        Ok(())
    }

    fn command(&self, program: &str, name: &str, case: &Case) -> Command {
        let (mut c, folder) = (self.world.command(program), self.folder());
        c.arg0(name).env_remove("LD_PRELOAD").env("QT_QPA_PLATFORM", "offscreen").env("XDG_CONFIG_DIRS", format!("{folder}/system:/etc/xdg"));
        c.env("XDG_DATA_HOME", format!("{folder}/data")).env("XDG_DATA_DIRS", format!("{folder}/more:{folder}/kinds")).env("XDG_CACHE_HOME", format!("{folder}/cache"));
        c.args(&case.arguments).envs(case.variables.iter().map(|(n, v)| (n, v))).current_dir(self.world.folder.join("home"));
        if case.is_somebody {
            c.uid(SOMEBODY).gid(SOMEBODY);
        }
        c
    }

    fn run(&self, program: &str, name: &str, case: &Case) -> Result<Seen> {
        self.set(case)?;
        let [input, out, err] = ["input", "out", "err"].map(|f| self.world.folder.join(f));
        fs::write(&input, &case.input)?;
        let mut child = self.command(program, name, case).stdin(File::open(input)?).stdout(File::create(&out)?).stderr(File::create(&err)?).spawn()?;
        let start = Instant::now();
        let code = loop {
            if let Some(status) = child.try_wait()? {
                // Below zero is a crash.
                break status.code().or_else(|| status.signal().map(|s| -s));
            } else if start.elapsed() > self.patience {
                child.kill()?;
                child.wait()?;
                break None;
            }
            thread::sleep(Duration::from_millis(2));
        };
        let mut files = BTreeMap::new();
        FOLDERS.iter().try_for_each(|name| look(&self.world.folder, OsStr::new(name), &mut files))?;
        // KDE's libraries write remarks for developers.
        let is_remark = |l: &&str| l.is_empty() || ["kf.", "qt.", "org.kde.", "QStandardPaths: ", "QFSFileEngine::", "Detected locale", "Qt depends on", "If this causes", "for more information"].iter().any(|s| l.starts_with(s));
        let complaints = String::from_utf8_lossy(&fs::read(err)?).lines().filter(|l| !is_remark(l)).map(str::to_owned).collect();
        Ok(Seen { code, out: fs::read(out)?, complaints, files, said: self.ear.hear()? })
    }

    /// KDE's, and then ours, or nothing if ours has left it to KDE's.
    fn both(&self, name: &str, case: &Case) -> Result<Option<[Seen; 2]>> {
        let mine = self.run(OURS, name, case)?;
        if mine.code == Some(HANDED) {
            // It may not have done anything until then.
            let before = self.untouched(case)?;
            ensure!(before == mine.files && mine.said.iter().all(|s| s.contains("refused")), "ours has done something before it called KDE's: {}", describe(case, &[Seen { files: before, ..Seen::default() }, mine]));
            return Ok(None);
        }
        Ok(Some([self.run(&format!("{THEIRS}/{name}"), name, case)?, mine]))
    }

    fn untouched(&self, case: &Case) -> Result<BTreeMap<OsString, (u32, Vec<u8>)>> {
        self.set(case)?;
        let mut files = BTreeMap::new();
        FOLDERS.iter().try_for_each(|name| look(&self.world.folder, OsStr::new(name), &mut files))?;
        Ok(files)
    }
}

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

fn look(root: &Path, name: &OsStr, all: &mut BTreeMap<OsString, (u32, Vec<u8>)>) -> Result<()> {
    let path = root.join(name);
    let about = fs::symlink_metadata(&path)?;
    let bytes = if about.is_symlink() { fs::read_link(&path)?.into_os_string().into_vec() } else if about.is_file() { fs::read(&path)? } else { Vec::new() };
    all.insert(name.into(), (about.permissions().mode(), bytes));
    if about.is_dir() {
        for entry in fs::read_dir(&path)? {
            look(root, Path::new(name).join(entry?.file_name()).as_os_str(), all)?;
        }
    }
    Ok(())
}

/// In the place of times that are only now
fn without_times(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    let now = Timestamp::now().as_second() - 3600;
    while let Some((before, after)) = rest.split_once('"') {
        out += before;
        out.push('"');
        let is_now = after.split('"').next().and_then(|t| t.parse::<Timestamp>().ok()).is_some_and(|t| t.as_second() > now);
        rest = after;
        if is_now {
            // They have the same number of digits.
            out += &format!("now{}", after.find('"').unwrap_or_default());
            rest = &after[after.find('"').unwrap_or_default()..];
        }
    }
    out + rest
}

/// Each tag with its attributes in order. KDE's libraries write the same list in two ways, with other quotation marks and
/// empty lines.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for part in text.split('<').filter(|p| !p.starts_with('?')) {
        let (tag, after) = part.split_once('>').unwrap_or(("", part));
        let (name, mut rest) = tag.split_once(' ').unwrap_or((tag, ""));
        let mut all = Vec::new();
        while let Some((key, (value, next))) = rest.split_once("=\"").and_then(|(k, v)| Some((k, v.split_once('"')?))) {
            all.push(format!(" {}={}", key.trim(), value.replace("&apos;", "'")));
            rest = next;
        }
        all.sort();
        out += &format!("{name}{}{} {}\n", all.concat(), rest.trim(), after.trim());
    }
    out
}

/// Lists that mean the same are the same.
fn settle_lists(seen: &mut [Seen; 2]) {
    for (_, bytes) in seen.iter_mut().flat_map(|s| s.files.iter_mut()).filter(|(n, _)| n.as_bytes().ends_with(b"recently-used.xbel")).map(|(_, f)| f) {
        *bytes = plain(&without_times(&String::from_utf8_lossy(bytes))).into();
    }
}

fn shown(bytes: &[u8]) -> String { bytes.escape_ascii().to_string().replace("\\n", "\n") }

fn describe(case: &Case, [theirs, mine]: &[Seen; 2]) -> String {
    let words: Vec<_> = case.arguments.iter().map(|a| shown(a.as_bytes())).collect();
    let mut out = format!("\n=== {words:?} {:?} somebody: {} input: {}\n", case.variables, case.is_somebody, shown(&case.input[..case.input.len().min(300)]));
    for (name, what, mode) in &case.files {
        let name = shown(name.as_bytes());
        out += &match what {
            What::Folder => format!("--- {name}/ {mode:o}\n"),
            What::File(bytes) => format!("--- {name} {mode:o}\n{}\n", shown(bytes)),
            What::Link(to) => format!("--- {name} -> {to}\n"),
        };
    }
    for (side, seen) in [("KDE", theirs), ("ours", mine)] {
        out += &format!("+++ {side}: {:?} {:?} {:?} {}\n", seen.code, shown(&seen.out), seen.complaints, seen.said.join("\n  "));
        for (name, (mode, bytes)) in &seen.files {
            let other = if side == "KDE" { mine } else { theirs };
            if other.files.get(name) != Some(&(*mode, bytes.clone())) {
                out += &format!("+++ {side}: {} {mode:o}\n{}\n", shown(name.as_bytes()), shown(bytes));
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
    for (n, (name, what, _)) in case.files.iter().enumerate() {
        // Half a list of bookmarks is something else.
        let What::File(bytes) = what else { continue };
        if name.as_bytes().ends_with(b"xbel") {
            continue;
        }
        let lines: Vec<_> = bytes.split_inclusive(|b| *b == b'\n').collect();
        (0..lines.len()).for_each(|l| without(&|c| c.files[n].1 = What::File([&lines[..l], &lines[l + 1..]].concat().concat())));
    }
    all
}

/// Many random calls. `settle` takes away what is different on purpose, and at least so many of a hundred have to be done
/// by ours alone.
fn compare(rounds: u64, least: u32, make: impl Fn(&mut Random, &str) -> (&'static str, Case) + Sync, settle: impl Fn(&Case, &mut [Seen; 2]) + Sync) -> Result<()> {
    let [bad, done, handed] = [0; 3].map(AtomicU32::new);
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let work = |thread: u64| -> Result<()> {
        let (stage, mut r) = (Stage::new()?, Random(seed * 7919 + thread * 977 + 13));
        for _ in 0..rounds {
            let (name, case) = make(&mut r, stage.folder());
            let look = |case: &Case| -> Result<_> {
                let Some(mut seen) = stage.both(name, case)? else { return Ok(None) };
                settle_lists(&mut seen);
                settle(case, &mut seen);
                Ok(Some(seen).filter(|s| s[0] != s[1]).or_else(|| Some(<[Seen; 2]>::default())))
            };
            done.fetch_add(1, Ordering::Relaxed);
            let Some(mut seen) = look(&case)? else {
                handed.fetch_add(1, Ordering::Relaxed);
                continue;
            };
            if seen[0] != seen[1] && bad.fetch_add(1, Ordering::Relaxed) < 9 {
                // The smallest case is easier to read.
                let mut case = case;
                'smaller: loop {
                    for new in less(&case) {
                        if let Some(now) = look(&new)?
                            && now[0] != now[1]
                        {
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
        let threads: Vec<_> = (0..4).map(|i| scope.spawn({ let work = &work; move || work(i + 1) })).collect();
        threads.into_iter().try_for_each(|t| t.join().expect("a thread failed"))
    })?;
    let [bad, done, handed] = [&bad, &done, &handed].map(|a| a.load(Ordering::Relaxed));
    println!("{done} calls: {bad} differ, ours has left {handed} to KDE's");
    ensure!(bad == 0);
    ensure!((done - handed) * 100 >= least * done, "ours does too little");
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

/// Time and memory of one call with all programs of the system. KDE's has made its cache before.
fn cost(name: &str, case: &Case) -> Result<()> {
    let stage = Stage::new()?;
    let [source, library, peak] = ["peak.c", "peak.so", "peak"].map(|f| stage.world.folder.join(f));
    fs::write(&source, PEAK)?;
    ensure!(Command::new("gcc").args(["-shared", "-fPIC", "-o"]).args([&library, &source]).status()?.success(), "no gcc");
    for (side, program) in [("KDE's", format!("{THEIRS}/{name}")), ("ours", OURS.into())] {
        stage.set(case)?;
        let run = |more: &[(&str, &Path)]| -> Result<Duration> {
            let start = Instant::now();
            let status = stage.command(&program, name, case).env("XDG_DATA_DIRS", "/usr/share").envs(more.iter().copied()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
            ensure!(status.success(), "{program} ends with {status}");
            Ok(start.elapsed())
        };
        run(&[])?;
        let mut times: Vec<_> = (0..40).map(|_| run(&[])).collect::<Result<_>>()?;
        times.sort();
        run(&[("LD_PRELOAD", &library), ("PEAK", &peak)])?;
        println!("{name} {:?}, {side}: {:.1} ms, {}", case.arguments, times[times.len() / 2].as_secs_f64() * 1000., fs::read_to_string(&peak)?);
    }
    Ok(())
}

fn entry_of(name: &str, line: &str) -> Vec<u8> { format!("[Desktop Entry]\nType=Application\nName={name}\nExec={line}\n").into() }

fn words(all: &[&str]) -> Vec<OsString> { all.iter().map(|w| OsStr::new(w).to_owned()).collect() }

#[test]
#[ignore = "needs KDE's programs"]
fn same_texts() -> Result<()> {
    let stage = Stage::new()?;
    let mut bad = 0;
    let all: [(&str, &[&str]); 29] = [
        ("kbroadcastnotification", &["--help"]),
        ("kbroadcastnotification", &[]),
        ("kbroadcastnotification", &["--version"]),
        ("kde-inhibit", &["--help"]),
        ("kde-inhibit", &["--help-all"]),
        ("kde-inhibit", &["--power"]),
        ("kde-systemd-start-condition", &["--help"]),
        ("kde-systemd-start-condition", &[]),
        ("kde-open", &["--help"]),
        ("kde-open", &["--help-all"]),
        ("kde-open", &["--version"]),
        ("kde-open", &[]),
        ("kde-open", &["--overwrite", "a"]),
        ("kioclient", &["-h"]),
        ("kioclient", &["--help-all"]),
        ("kioclient", &["-v"]),
        ("kioclient", &["exec"]),
        ("kioclient", &["exec", "a", "b", "c"]),
        ("kioclient", &["--x", "-y"]),
        ("kmimetypefinder", &["--help"]),
        ("kmimetypefinder", &[]),
        ("kmimetypefinder", &["--content=1", "a"]),
        ("kstart", &["--help"]),
        ("kstart", &["--help-all"]),
        ("kstart", &[]),
        ("kstart", &["--application"]),
        ("ktrash6", &["--help"]),
        ("ktrash6", &["--version"]),
        ("ktrash6", &["--restore"]),
    ];
    for (name, arguments) in all {
        for language in ["C.UTF-8", "de_DE.UTF-8"] {
            let case = Case { arguments: words(arguments), variables: vec![("LANG".into(), language.into())], ..Case::default() };
            let seen = stage.both(name, &case)?.context("ours has left it to KDE's")?;
            if seen[0] != seen[1] {
                bad += 1;
                println!("{name}{}", describe(&case, &seen));
            }
        }
    }
    ensure!(bad == 0, "{bad} differ");
    Ok(())
}

#[test]
#[ignore = "needs KDE's programs"]
fn costs() -> Result<()> {
    let files = vec![("home/a.txt".into(), What::File(b"text\n".into()), 0), ("data/Trash/info/a.trashinfo".into(), What::File(b"[Trash Info]\nPath=/a\n".into()), 0), ("data/Trash/files/a".into(), What::File(b"x".into()), 0)];
    for (name, arguments) in [("kde-open", &["a.txt"] as &[&str]), ("kioclient", &["exec", "https://example.org"]), ("kmimetypefinder", &["a.txt"]), ("kstart", &["true"]), ("kstart", &["--application", "org.kde.kate"]), ("ktrash6", &["--empty"]), ("kbroadcastnotification", &["a"]), ("kde-inhibit", &["true"]), ("kde-systemd-start-condition", &["--condition", "a:b:c:true"])] {
        cost(name, &Case { files: files.clone(), arguments: words(arguments), ..Case::default() })?;
    }
    Ok(())
}
