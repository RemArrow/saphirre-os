// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What KDE's programs and ours write down at the end of a session, and what they start after a login. A made-up
//! compositor has the windows, and a made-up systemd writes down what it is asked to start. Only for
//! tests/services/compare.sh.
//!
//! Different on purpose, and shown in tests of their own:
//! - A window belongs to the entry that has its name, before others that say that such windows are theirs.
//! - If several entries fit, KDE's takes any of them. Two entries with the same name in different folders are one for it.
//! - Nothing of the old list stays. KDE's leaves lines for other languages, and marks for what is gone.
//! - A name with `#`, `?` or `%` isn't lost.
//! - What the session server starts is compared by its whole name.
//! - Autostart that is turned off doesn't count.
//! - A program in a folder of the menu can be asked over the bus to show itself. KDE's asks for a name with the folder in it.
//! - A `loginMode` that doesn't exist makes KDE's end at once. For ours it is the usual one.
//! - An entry outside the menu without a `Type`, whose line needs a shell, doesn't start: ours leaves these to `kioclient`.
//! - Nothing starts twice, and no list and no window makes ours crash or wait for good.
use anyhow::{Context, Result, ensure};
use compositor::{Compositor, Fate, State, Window};
use saphirre_kde::testing::{Random, World, limit};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::zvariant::{ObjectPath, OwnedValue, Structure, Value};

#[path = "compare/compositor.rs"]
mod compositor;
#[path = "compare/restore.rs"]
mod restore;
#[path = "compare/save.rs"]
mod save;

const OURS: &str = "/work/target/release/saphirre-last-session";
/// KDE's programs for single entries. Each moves, and in its old place is a script that says when ours has called it.
const THEIRS: [&str; 2] = ["kstart", "kioclient"];
/// Sleeps, whatever it is called and told
const SLEEPER: &str = "/tmp/sleeper";
const SYSTEMD: &str = "org.freedesktop.systemd1";
const UNIT: &str = "/org/freedesktop/systemd1/unit/one";
const LIST: &str = "state/plasmasessionrestorestaterc";
const FOLDERS: [&str; 7] = ["config", "system", "data", "more", "state", "home", "cache"];

type Order = (String, String, Vec<(String, OwnedValue)>, Vec<(String, Vec<(String, OwnedValue)>)>);

fn build(source: &str, options: &[&str], to: &str) {
    fs::write(format!("{to}.c"), source).expect("source");
    assert!(Command::new("gcc").args(options).args(["-o", to, &format!("{to}.c")]).status().expect("gcc").success());
}

fn prepare() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        limit(Duration::from_secs(1500));
        for name in THEIRS {
            let [old, new] = [format!("/usr/bin/{name}"), format!("/usr/lib/theirs-{name}")];
            fs::copy(&old, &new).expect("KDE's program");
            fs::remove_file(&old).expect("KDE's program");
            fs::write(&old, format!("#!/bin/sh\nfor last; do :; done\necho \"$last\" >> \"$HOME/../handed\"\n[ \"$last\" != hangs ] || exec sleep 100\nexec -a {name} {new} \"$@\"\n")).expect("script");
            fs::set_permissions(&old, fs::Permissions::from_mode(0o755)).expect("script");
        }
        build("#include <unistd.h>\nint main(void) { alarm(600); pause(); }", &[], SLEEPER);
        let _ = Command::new("localedef").args(["-i", "de_DE", "-f", "UTF-8", "de_DE.UTF-8"]).output();
    });
}

/// Answers like systemd, and like programs that can be asked to show themselves
fn answer(bus: &Connection) -> Result<()> {
    let mut broken = Vec::new();
    for message in MessageIterator::from(bus.clone()) {
        let message = message?;
        let header = message.header();
        if message.message_type() != Type::MethodCall {
            continue;
        }
        match &*header.member().map(ToString::to_string).unwrap_or_default() {
            "Get" => bus.reply(&header, &Value::from("261.2-1-arch"))?,
            "StartTransientUnit" => {
                let (name, _, about, _): Order = message.body().deserialize()?;
                let is = |word: &str| about.iter().any(|(k, v)| k == "Description" && v.to_string().contains(word));
                if is("mute") {
                    continue;
                }
                // Programs with these in their names don't start, or systemd is gone after them.
                if is("refused") || is("silent") {
                    bus.reply_error(&header, if is("silent") { "org.freedesktop.DBus.Error.NoReply" } else { "org.freedesktop.DBus.Error.InvalidArgs" }, &"No")?;
                    continue;
                }
                let job = ObjectPath::try_from("/org/freedesktop/systemd1/job/1")?;
                bus.reply(&header, &job)?;
                if is("deaf") {
                    continue;
                }
                let (place, face) = ("/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager");
                let (result, unit) = if is("broken") { ("failed", "/broken") } else { ("done", UNIT) };
                broken.extend(is("broken").then(|| name.clone()));
                bus.emit_signal(None::<&str>, place, face, "UnitNew", &(&name, ObjectPath::try_from(unit)?))?;
                bus.emit_signal(None::<&str>, place, face, "JobRemoved", &(1u32, &job, &name, result))?;
            }
            "GetUnit" => bus.reply(&header, &ObjectPath::try_from(if broken.contains(&message.body().deserialize()?) { "/broken" } else { UNIT })?)?,
            "GetAll" => {
                let is_broken = header.path().is_some_and(|p| p.as_str() == "/broken");
                let about = BTreeMap::from([("ActiveState", Value::from(if is_broken { "failed" } else { "active" })), ("ExecMainPID", 7u32.into()), ("ExecMainCode", 1i32.into()), ("ExecMainStatus", if is_broken { 203i32 } else { 0 }.into())]);
                bus.reply(&header, &about)?;
            }
            _ => bus.reply(&header, &())?,
        }
    }
    Ok(())
}

/// What matters of what is said on a bus
fn told(message: &zbus::Message) -> Option<String> {
    let header = message.header();
    let part = |p: Option<String>| p.unwrap_or_default();
    let (to, member) = (part(header.destination().map(ToString::to_string)), part(header.member().map(ToString::to_string)));
    let is_own = |name: &str| name == "org.freedesktop.DBus";
    if !matches!(message.message_type(), Type::Signal | Type::MethodCall) || is_own(&to) || header.sender().is_some_and(|s| is_own(s)) {
        return None;
    }
    // How to ask whether something runs is up to each of them. Qt asks the next one whether it could take pictures, and the
    // list of windows of KDE's asks the last one how the desktops are arranged.
    if to == SYSTEMD && member != "StartTransientUnit" || ["UnitNew", "JobRemoved"].contains(&&*member) || ["org.freedesktop.portal.Desktop", "org.kde.KWin"].contains(&&*to) {
        return None;
    }
    let body = match message.body().deserialize::<Order>() {
        Ok((name, mode, mut about, more)) if member == "StartTransientUnit" => {
            let name = name.split_once('@').filter(|(_, n)| n.len() == 40 && n.as_bytes()[12] == b'4').map_or(name.clone(), |(n, _)| format!("{n}@*"));
            for (_, value) in about.iter_mut().filter(|(k, _)| k == "Environment") {
                let mut all: Vec<String> = value.try_clone().ok()?.try_into().ok()?;
                // The script in front of `kstart` adds these, and each run has a compositor of its own.
                all.retain(|v| !["PWD=", "OLDPWD=", "SHLVL=", "_=", "WAYLAND_DISPLAY="].iter().any(|n| v.starts_with(n)));
                all.sort();
                *value = Value::from(all).try_into().ok()?;
            }
            about.sort_by(|a, b| a.0.cmp(&b.0));
            format!("{name} {mode} {} {more:?}", about.iter().map(|(k, v)| format!("\n    {k}={}", **v)).collect::<String>())
        }
        _ => message.body().deserialize::<Structure>().map(|b| b.to_string()).unwrap_or_default(),
    };
    Some(format!("{to} {} {}.{member} {body}", part(header.path().map(ToString::to_string)), part(header.interface().map(ToString::to_string))))
}

/// Hears everything on both buses
struct Ear {
    mouths: [Connection; 2],
    heard: Receiver<String>,
}

impl Ear {
    fn new(world: &World) -> Result<Self> {
        let (mouths, systemd) = ([world.session.connect()?, world.system.connect()?], world.session.connect()?);
        for name in [SYSTEMD, "org.test.Shows"] {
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

    /// What was said since the last time. Everything starts at once, so the order means nothing.
    fn hear(&self) -> Result<Vec<String>> {
        self.mouths.iter().try_for_each(|m| m.emit_signal(None::<&str>, "/", "test.Ear", "End", &()))?;
        let (mut all, mut ends) = (Vec::new(), 0);
        while ends < self.mouths.len() {
            let line = self.heard.recv_timeout(Duration::from_secs(60)).context("a bus is silent")?;
            if line.contains("test.Ear.End") { ends += 1 } else { all.push(line) }
        }
        all.sort();
        Ok(all)
    }
}

#[derive(Clone, Debug)]
enum What {
    Text(String),
    Link(String),
    Pipe,
}

/// A process that has windows: what it was started with, and its variables. `@` stands for the folder of the test.
#[derive(Clone, Debug, Default)]
struct Process {
    words: Vec<String>,
    variables: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
struct Case {
    saves: bool,
    files: Vec<(String, What)>,
    /// The number of a process is its place in the list, beginning with 1.
    compositor: State,
    processes: Vec<Process>,
    variables: Vec<(String, String)>,
}

#[derive(Clone, Default, PartialEq)]
struct Seen {
    /// Below zero is a crash. Nothing if it had to be stopped.
    code: Option<i32>,
    out: String,
    files: BTreeMap<PathBuf, (u32, Vec<u8>)>,
    said: Vec<String>,
    /// Only for us
    complaints: String,
    handed: String,
}

struct Stage {
    world: World,
    ear: Ear,
    patience: Duration,
    count: AtomicU32,
}

struct Processes(Vec<Child>);

impl Drop for Processes {
    fn drop(&mut self) {
        for child in &mut self.0 {
            _ = child.kill();
            _ = child.wait();
        }
    }
}

impl Stage {
    fn new() -> Result<Self> {
        prepare();
        let world = World::new("UTC")?;
        fs::create_dir(world.folder.join("kinds"))?;
        symlink("/usr/share/mime", world.folder.join("kinds/mime"))?;
        Ok(Self { ear: Ear::new(&world)?, world, patience: Duration::from_secs(40), count: AtomicU32::new(0) })
    }

    fn whole(&self, text: &str) -> String { text.replace('@', self.world.folder.to_str().unwrap_or_default()) }

    fn set(&self, case: &Case) -> Result<()> {
        _ = fs::remove_file(self.world.folder.join("handed"));
        for name in FOLDERS {
            let folder = self.world.folder.join(name);
            _ = fs::remove_dir_all(&folder);
            fs::create_dir(&folder)?;
        }
        for (name, what) in &case.files {
            let path = self.world.folder.join(name);
            fs::create_dir_all(path.parent().context("no folder")?)?;
            match what {
                What::Text(text) => fs::write(&path, self.whole(text))?,
                What::Link(to) => symlink(self.whole(to), &path)?,
                What::Pipe => ensure!(Command::new("mkfifo").arg(&path).status()?.success(), "no pipe"),
            }
        }
        Ok(())
    }

    fn command(&self, is_ours: bool, case: &Case, socket: &Path) -> Command {
        let (word, folder) = (if case.saves { "save" } else { "restore" }, self.world.folder.display());
        let mut c = self.world.command(&if is_ours { format!("{OURS} {word}") } else { format!("/usr/lib/plasma-fallback-session-{word}") });
        c.env_remove("LD_PRELOAD").env("QT_QPA_PLATFORM", "wayland").env("WAYLAND_DISPLAY", socket).env("XDG_CONFIG_DIRS", format!("{folder}/system:/etc/xdg"));
        c.env("XDG_DATA_HOME", format!("{folder}/data")).env("XDG_DATA_DIRS", format!("{folder}/more:{folder}/kinds")).env("XDG_CACHE_HOME", format!("{folder}/cache"));
        c.envs(case.variables.iter().map(|(k, v)| (k, v))).current_dir("/").stdin(Stdio::null());
        c
    }

    fn start(&self, case: &Case) -> Result<Processes> {
        let mut all = Processes(Vec::new());
        for process in &case.processes {
            let words: Vec<_> = process.words.iter().map(|w| self.whole(w)).collect();
            let mut c = Command::new(SLEEPER);
            c.arg0(words.first().context("no name")?).args(&words[1..]).env_clear().envs(process.variables.iter().map(|(k, v)| (k, self.whole(v))));
            all.0.push(c.spawn()?);
        }
        Ok(all)
    }

    /// With processes that are there already
    fn run(&self, is_ours: bool, case: &Case, processes: &Processes) -> Result<Seen> {
        self.set(case)?;
        let mut state = case.compositor.clone();
        for window in &mut state.windows {
            window.program = self.whole(&window.program);
            window.process = processes.0.get((window.process as usize).wrapping_sub(1)).map_or(0, Child::id);
        }
        let [socket, out, err] = [format!("wayland-{}", self.count.fetch_add(1, Ordering::Relaxed)), "out".into(), "err".into()].map(|f| self.world.folder.join(f));
        let compositor = Compositor::open(&socket, state)?;
        let mut child = self.command(is_ours, case, &socket).stdout(File::create(&out)?).stderr(File::create(&err)?).spawn()?;
        let start = Instant::now();
        let code = loop {
            if let Some(status) = child.try_wait()? {
                break status.code().or_else(|| status.signal().map(|s| -s));
            } else if start.elapsed() > self.patience {
                child.kill()?;
                child.wait()?;
                break None;
            }
            thread::sleep(Duration::from_millis(1));
        };
        drop(compositor);
        let mut files = BTreeMap::new();
        FOLDERS.iter().filter(|f| **f != "cache").try_for_each(|name| look(&self.world.folder, Path::new(name), &mut files))?;
        Ok(Seen { code, out: fs::read_to_string(out)?, files, said: self.ear.hear()?, complaints: fs::read_to_string(err)?, handed: self.world.read("handed").unwrap_or_default() })
    }

    /// KDE's, and then ours
    fn both(&self, case: &Case) -> Result<[Seen; 2]> {
        let processes = self.start(case)?;
        Ok([self.run(false, case, &processes)?, self.run(true, case, &processes)?])
    }
}

fn look(root: &Path, name: &Path, all: &mut BTreeMap<PathBuf, (u32, Vec<u8>)>) -> Result<()> {
    let path = root.join(name);
    let about = fs::symlink_metadata(&path)?;
    all.insert(name.into(), (about.permissions().mode(), if about.is_file() { fs::read(&path)? } else { Vec::new() }));
    if about.is_dir() {
        for entry in fs::read_dir(&path)? {
            look(root, &name.join(entry?.file_name()), all)?;
        }
    }
    Ok(())
}

fn is_same([theirs, mine]: &[Seen; 2]) -> bool { (theirs.code, &theirs.out, &theirs.files, &theirs.said) == (mine.code, &mine.out, &mine.files, &mine.said) }

fn describe(case: &Case, [theirs, mine]: &[Seen; 2]) -> String {
    let mut out = format!("\n=== saves: {} {:?}\n", case.saves, case.variables);
    case.files.iter().for_each(|(name, what)| out += &if let What::Text(t) = what { format!("--- {name}\n{t}\n") } else { format!("--- {name} {what:?}\n") });
    case.compositor.windows.iter().for_each(|w| out += &format!("--- version {} {w:?}\n", case.compositor.version));
    case.processes.iter().for_each(|p| out += &format!("--- {p:?}\n"));
    for (side, seen, other) in [("KDE", theirs, mine), ("ours", mine, theirs)] {
        out += &format!("+++ {side}: {:?} {:?}\n{}\nhanded: {}\n", seen.code, seen.out, seen.complaints.chars().take(1500).collect::<String>(), seen.handed);
        let count = |of: &Seen, line: &str| of.said.iter().filter(|s| *s == line).count();
        seen.said.iter().filter(|s| count(seen, s) > count(other, s)).for_each(|s| out += &format!("  only {side}: {s}\n"));
        for (name, (mode, bytes)) in seen.files.iter().filter(|(n, f)| other.files.get(*n) != Some(f)) {
            out += &format!("+++ {side}: {} {mode:o}\n{}\n", name.display(), String::from_utf8_lossy(bytes));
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
    (0..case.compositor.windows.len()).for_each(|n| without(&|c| _ = c.compositor.windows.remove(n)));
    for (n, (_, what)) in case.files.iter().enumerate() {
        let What::Text(text) = what else { continue };
        let lines: Vec<_> = text.split_inclusive('\n').collect();
        (0..lines.len()).filter(|l| !lines[*l].starts_with("Type=")).for_each(|l| without(&|c| c.files[n].1 = What::Text([&lines[..l], &lines[l + 1..]].concat().concat())));
    }
    all
}

/// Many random cases. `settle` takes away what is different on purpose, and counts what the case was good for.
fn compare(rounds: u64, make: impl Fn(&mut Random) -> Case + Sync, settle: impl Fn(&Case, &mut [Seen; 2]) -> u32 + Sync) -> Result<u32> {
    let [bad, done, good] = [0; 3].map(AtomicU32::new);
    let is_first = std::env::var_os("FIRST").is_some();
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let work = |thread: u64| -> Result<()> {
        let (stage, mut r) = (Stage::new()?, Random(seed * 7919 + thread * 977 + 13));
        for _ in 0..rounds {
            // For planted mistakes: one difference is enough.
            if is_first && bad.load(Ordering::Relaxed) > 0 {
                break;
            }
            let mut case = make(&mut r);
            let look = |case: &Case| -> Result<_> {
                let mut seen = stage.both(case)?;
                good.fetch_add(settle(case, &mut seen), Ordering::Relaxed);
                Ok(seen)
            };
            let mut seen = look(&case)?;
            done.fetch_add(1, Ordering::Relaxed);
            if is_same(&seen) || bad.fetch_add(1, Ordering::Relaxed) > 5 {
                continue;
            }
            if is_first {
                println!("{}", describe(&case, &seen).chars().rev().take(700).collect::<Vec<_>>().into_iter().rev().collect::<String>());
                break;
            }
            // The smallest case is easier to read.
            let start = Instant::now();
            'smaller: loop {
                for new in less(&case) {
                    if start.elapsed() > Duration::from_secs(40) {
                        break 'smaller;
                    }
                    let now = look(&new)?;
                    if !is_same(&now) {
                        (case, seen) = (new, now);
                        continue 'smaller;
                    }
                }
                break;
            }
            println!("{}", describe(&case, &seen).chars().take(6000).collect::<String>());
        }
        Ok(())
    };
    thread::scope(|scope| {
        let threads: Vec<_> = (0..4).map(|i| scope.spawn({ let work = &work; move || work(i + 1) })).collect();
        threads.into_iter().try_for_each(|t| t.join().expect("a thread failed"))
    })?;
    let [bad, done, good] = [bad, done, good].map(AtomicU32::into_inner);
    println!("{done} cases: {bad} differ");
    ensure!(bad == 0);
    Ok(good)
}

fn some<T: Clone>(r: &mut Random, of: &[T], most: u64) -> Vec<T> { (0..r.below(most + 1)).map(|_| r.one(of)).collect() }

/// Takes one that nobody else gets
fn take<T: Clone>(r: &mut Random, of: &mut Vec<T>) -> T { of.remove(r.below(of.len() as u64) as usize) }

/// Says at the end how much memory a program has had, in kB: all, and what no other program can share with it
const PEAK: &str = r#"
#include <stdio.h>
#include <stdlib.h>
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

/// Time and memory with all programs of the system. KDE's has made its cache before.
fn cost(case: &Case) -> Result<()> {
    let stage = Stage::new()?;
    let [library, peak] = ["peak.so", "peak"].map(|f| stage.world.folder.join(f));
    build(PEAK, &["-shared", "-fPIC"], library.to_str().context("no name")?);
    for (side, is_ours) in [("KDE's", false), ("ours", true)] {
        stage.set(case)?;
        let run = |more: &[(&str, &Path)]| -> Result<Duration> {
            let socket = stage.world.folder.join(format!("wayland-{}", stage.count.fetch_add(1, Ordering::Relaxed)));
            let _compositor = Compositor::open(&socket, case.compositor.clone())?;
            let start = Instant::now();
            let status = stage.command(is_ours, case, &socket).env("XDG_DATA_DIRS", "/usr/share").envs(more.iter().copied()).stderr(Stdio::null()).status()?;
            let time = start.elapsed();
            ensure!(status.success(), "{side} {status}");
            Ok(time)
        };
        run(&[])?;
        let mut times: Vec<_> = (0..30).map(|_| run(&[])).collect::<Result<_>>()?;
        times.sort();
        run(&[("LD_PRELOAD", &library), ("PEAK", &peak)])?;
        println!("saves: {}, {side}: {:.1} ms, {}", case.saves, times[times.len() / 2].as_secs_f64() * 1000., fs::read_to_string(&peak)?);
    }
    Ok(())
}
