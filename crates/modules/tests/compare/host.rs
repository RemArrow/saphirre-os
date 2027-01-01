// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's daemon itself: modules that come and go, and what it keeps fresh.
use super::{Log, PROGRAMS, begin_with, listen, world_with};
use anyhow::{Result, ensure};
use saphirre_kde::testing::{Random, World, interface};
use std::fs;
use std::os::unix::fs::symlink;
use std::thread;
use std::time::{Duration, Instant};
use zbus::MatchRule;
use zbus::blocking::Connection;
use zbus::blocking::fdo::DBusProxy;

const DAEMON: &str = "org.kde.kded6";
/// Those that offer something, and some that don't
const MODULES: [&str; 10] = ["appmenu", "gtkconfig", "plasma_accentcolor_service", "ktimezoned", "mprisservice", "donationmessage", "remotenotifier", "trashdirnotify", "baloosearchmodule", "wpad_detector"];
const ONLY: [&str; 4] = ["statusnotifierwatcher", "appmenu", "plasma_accentcolor_service", "ktimezoned"];

const NAMES: [(&str, &str); 4] = [("appmenu", "org.kde.kappmenu"), ("gtkconfig", "org.kde.GtkConfig"), ("plasma_accentcolor_service", "org.kde.plasmashell.accentColor"), ("statusnotifierwatcher", "org.kde.StatusNotifierWatcher")];

struct Side {
    world: World,
    bus: Connection,
    is_ours: bool,
}

impl Side {
    fn new(program: &str) -> Result<Self> {
        let mut world = world_with(program, &ONLY)?;
        let bus = begin_with(&mut world, program, &ONLY)?;
        Ok(Self { world, bus, is_ours: program == PROGRAMS[1] })
    }

    /// What it answers, as text
    fn ask(&self, method: &str, module: &str, on: bool) -> String {
        let call = |body: &dyn Fn() -> zbus::Result<zbus::Message>| body().map(|m| m.body().deserialize::<bool>().map_or_else(|_| "nothing".into(), |b| b.to_string()));
        let send = || match method {
            "setModuleAutoloading" => self.bus.call_method(Some(DAEMON), "/kded", Some(DAEMON), method, &(module, on)),
            "reconfigure" => self.bus.call_method(Some(DAEMON), "/kded", Some(DAEMON), method, &()),
            _ => self.bus.call_method(Some(DAEMON), "/kded", Some(DAEMON), method, &module),
        };
        call(&send).unwrap_or_else(|e| format!("{e}"))
    }

    fn loaded(&self) -> Result<Vec<String>> {
        let mut all: Vec<String> = self.bus.call_method(Some(DAEMON), "/kded", Some(DAEMON), "loadedModules", &())?.body().deserialize()?;
        all.sort();
        Ok(all)
    }

    /// Whether what runs has its names. KDE's keeps those of modules that it has stopped.
    fn has_names(&self, loaded: &[String]) -> Result<bool> {
        let all: Vec<_> = DBusProxy::new(&self.bus)?.list_names()?.iter().map(ToString::to_string).collect();
        Ok(NAMES.iter().all(|(module, name)| {
            let (runs, there) = (loaded.iter().any(|l| l == module), all.iter().any(|n| n == name));
            runs == there || (there && !self.is_ours)
        }))
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_daemon() -> Result<()> {
    let sides = [Side::new(PROGRAMS[0])?, Side::new(PROGRAMS[1])?];
    for path in ["/kded", "/kbuildsycoca", "/MainApplication", "/org/kde/kded6", "/kded6"] {
        let [theirs, ours] = [&sides[0], &sides[1]].map(|s| interface(&s.bus, DAEMON, path).map(|all| all.into_iter().filter(|l| !l.starts_with("org.qtproject") && !l.starts_with("node ")).collect::<Vec<_>>()).map_err(|_| "nothing there"));
        println!("{path}: {}", ours.as_ref().map_or(0, Vec::len));
        ensure!(theirs == ours, "{path}\n{theirs:#?}\n{ours:#?}");
    }
    let mut r = Random(12);
    let mut done = Vec::new();
    for step in 0..160 {
        let method = r.one(&["loadModule", "loadModule", "unloadModule", "unloadModule", "isModuleAutoloaded", "setModuleAutoloading", "reconfigure"]);
        let module = if r.below(12) == 0 { r.one(&["", "nobody", "a/b"]) } else { r.one(&MODULES) };
        let on = r.below(2) == 0;
        done.push(format!("{method} {module} {on}"));
        let last = done.iter().rev().take(6).collect::<Vec<_>>();
        let [theirs, ours] = [&sides[0], &sides[1]].map(|s| s.ask(method, module, on));
        ensure!(theirs == ours, "{step}, {last:?}: {ours} instead of {theirs}");
        let start = Instant::now();
        loop {
            let [theirs, ours] = [sides[0].loaded()?, sides[1].loaded()?];
            let files = [&sides[0], &sides[1]].map(|s| s.world.read("config/kded5rc"));
            let is_same = theirs == ours && files[0] == files[1];
            if is_same && sides[0].has_names(&theirs)? && sides[1].has_names(&ours)? {
                break;
            }
            ensure!(start.elapsed() < Duration::from_secs(5), "{step}, {last:?}\n{theirs:?}\n{ours:?}\n{files:#?}\n{}", sides[1].world.read("log").unwrap_or_default());
            thread::sleep(Duration::from_millis(20));
        }
    }
    println!("{} wishes, 0 differ; at the end run {:?}", done.len(), sides[1].loaded()?);
    Ok(())
}

/// Waits until this is true, and says after how long. KDE's sometimes forgets something: it doesn't look at anything that
/// happens less than 1.5 seconds after the last time, nor at folders inside `applications`. Ours has to notice everything.
fn until(program: &str, what: &str, is_done: impl Fn() -> bool) -> Result<Option<Duration>> {
    let start = Instant::now();
    while !is_done() {
        if start.elapsed() > Duration::from_secs(10) {
            ensure!(program == PROGRAMS[0], "{what} never came");
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(Some(start.elapsed()))
}

/// What happens after new files have come
fn fresh(program: &str) -> Result<()> {
    let mut world = world_with(program, &ONLY)?;
    world.write("home/.local/share/applications/org.example.first.desktop", "[Desktop Entry]\nType=Application\nName=First\nExec=true\n")?;
    world.write("config/examplerc", "[Old]\nword=1\n")?;
    let ears = world.session.connect()?;
    let icons: Log = listen(&ears, MatchRule::builder().interface("org.kde.KIconLoader")?.build(), |m| format!("{:?} {:?} {:?}", m.header().path().map(ToString::to_string), m.header().member().map(ToString::to_string), m.body().deserialize::<i32>()))?;
    let _bus = begin_with(&mut world, program, &ONLY)?;
    let folder = world.folder.clone();
    // The list is a file whose name depends on the language and the folders.
    let has = |word: &str| {
        let wanted: Vec<u8> = word.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let files = fs::read_dir(folder.join("home/.cache")).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("ksycoca6"));
        files.into_iter().any(|f| fs::read(f.path()).is_ok_and(|all| all.windows(wanted.len()).any(|w| w == wanted)))
    };
    let mut times = vec![until(program, "the first program", || has("org.example.first"))?];
    thread::sleep(Duration::from_secs(2));
    world.write("home/.local/share/applications/org.example.second.desktop", "[Desktop Entry]\nType=Application\nName=Second\nExec=true\n")?;
    times.push(until(program, "the second program", || has("org.example.second"))?);
    fs::create_dir_all(folder.join("home/.local/share/applications/more"))?;
    thread::sleep(Duration::from_secs(3));
    world.write("home/.local/share/applications/more/third.desktop", "[Desktop Entry]\nType=Application\nName=Third Example\nExec=true\n")?;
    times.push(until(program, "a program in a new folder", || has("Third Example"))?);
    thread::sleep(Duration::from_secs(2));
    fs::remove_file(folder.join("home/.local/share/applications/org.example.first.desktop"))?;
    times.push(until(program, "one program less", || !has("org.example.first"))?);
    // A new version of a program has other settings.
    fs::create_dir_all(folder.join("home/.local/share/kconf_update"))?;
    thread::sleep(Duration::from_secs(2));
    world.write("home/.local/share/kconf_update/example.sh", "sed -i 's/Old/New/' \"$XDG_CONFIG_HOME/examplerc\"\n")?;
    world.write("home/.local/share/kconf_update/example.upd", "Version=6\nId=example1\nScript=example.sh,sh\n")?;
    times.push(until(program, "the new setting", || world.read("config/examplerc").is_some_and(|t| t.contains("[New]\nword=1")))?);
    let heard = || std::mem::take(&mut *icons.lock().expect("icons"));
    heard();
    fs::create_dir_all(folder.join("home/.local/share/icons"))?;
    thread::sleep(Duration::from_secs(2));
    let first = heard();
    fs::create_dir_all(folder.join("home/.local/share/icons/new"))?;
    thread::sleep(Duration::from_secs(2));
    let second = heard();
    println!("{program}: {times:.1?}, {first:?}, {second:?}");
    ensure!(!first.is_empty() && !second.is_empty(), "nobody said that there are new icons");
    ensure!(first.iter().chain(&second).all(|l| l == r#"Some("/KIconLoader") Some("iconChanged") Ok(0)"#), "{first:?} {second:?}");
    ensure!(world.running(), "{}", world.end());
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_news() -> Result<()> {
    for name in ["program-cache", "settings-update"] {
        let _ = symlink(format!("saphirre-{name}"), format!("/work/target/release/{name}"));
    }
    thread::scope(|s| PROGRAMS.map(|p| s.spawn(move || fresh(p))).into_iter().try_for_each(|t| t.join().expect("side")))
}

#[test]
#[ignore = "needs a private bus"]
fn quit_answers() -> Result<()> {
    for (path, interface) in [("/kded", DAEMON), ("/MainApplication", "org.qtproject.Qt.QCoreApplication")] {
        let mut side = Side::new(PROGRAMS[1])?;
        side.bus.call_method(Some(DAEMON), path, Some(interface), "quit", &())?;
        let start = Instant::now();
        while side.world.running() {
            ensure!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(())
}
