// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen reader, files on the desktop and searches for file names.
use super::{Log, PROGRAMS, begin_with, listen, world_with};
use anyhow::{Result, ensure};
use saphirre_kde::testing::{Random, World, interface};
use std::fs;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use zbus::MatchRule;
use zbus::blocking::{Connection, connection};

const DAEMON: &str = "org.kde.kded6";
const NOTIFY: &str = "org.kde.KDirNotify";

/// What systemd was told, and how the unit is
#[derive(Clone, Default)]
struct Systemd {
    told: Log,
    state: Arc<Mutex<[&'static str; 2]>>,
}

#[zbus::interface(name = "org.freedesktop.systemd1.Manager")]
impl Systemd {
    fn enable_unit_files(&self, files: Vec<String>, runtime: bool, force: bool) -> (bool, Vec<(String, String, String)>) {
        self.told.lock().expect("told").push(format!("enable {files:?} {runtime} {force}"));
        self.state.lock().expect("state")[0] = "enabled";
        (true, Vec::new())
    }
    fn disable_unit_files(&self, files: Vec<String>, runtime: bool) -> Vec<(String, String, String)> {
        self.told.lock().expect("told").push(format!("disable {files:?} {runtime}"));
        self.state.lock().expect("state")[0] = "disabled";
        Vec::new()
    }
    fn start_unit(&self, name: &str, mode: &str) -> zbus::zvariant::OwnedObjectPath {
        self.told.lock().expect("told").push(format!("start {name} {mode}"));
        self.state.lock().expect("state")[1] = "active";
        zbus::zvariant::ObjectPath::from_static_str_unchecked("/job").into()
    }
    fn stop_unit(&self, name: &str, mode: &str) -> zbus::zvariant::OwnedObjectPath {
        self.told.lock().expect("told").push(format!("stop {name} {mode}"));
        self.state.lock().expect("state")[1] = "inactive";
        zbus::zvariant::ObjectPath::from_static_str_unchecked("/job").into()
    }
}

struct Unit(Systemd);

#[zbus::interface(name = "org.freedesktop.systemd1.Unit")]
impl Unit {
    #[zbus(property)]
    fn unit_file_state(&self) -> String { self.0.state.lock().expect("state")[0].into() }
    #[zbus(property)]
    fn active_state(&self) -> String { self.0.state.lock().expect("state")[1].into() }
}

/// Everything that both programs say and do with this screen reader
fn reader(program: &str, settings: &str, state: [&'static str; 2]) -> Result<Vec<String>> {
    let only = ["statusnotifierwatcher", "screenreader"];
    let mut world = world_with(program, &only)?;
    world.write("config/kaccessrc", settings)?;
    let systemd = Systemd::default();
    *systemd.state.lock().expect("state") = state;
    let path = "/org/freedesktop/systemd1";
    let _other = connection::Builder::address(&*world.session.address)?.serve_at(path, systemd.clone())?.serve_at(format!("{path}/unit/orca_2eservice"), Unit(systemd.clone()))?.name("org.freedesktop.systemd1")?.build()?;
    let bus = begin_with(&mut world, program, &only)?;
    let mut all = Vec::new();
    let place = "/modules/screenreader";
    if program == PROGRAMS[1] {
        println!("{:?} {state:?}: {}", settings, interface(&bus, DAEMON, place)?.len());
    }
    let call = |method: &str, on: Option<bool>| {
        let reply = match on {
            Some(on) => bus.call_method(Some(DAEMON), place, Some("org.kde.screenreader"), method, &on),
            None => bus.call_method(Some(DAEMON), place, Some("org.kde.screenreader"), method, &()),
        };
        reply.map_or_else(|e| e.to_string(), |r| r.body().deserialize::<bool>().map_or_else(|_| "nothing".into(), |b| b.to_string()))
    };
    for (method, on) in [("enabled", None), ("enabledByDefault", None), ("toggle", None), ("enabled", None), ("toggle", None), ("setEnabled", Some(true)), ("enabled", None), ("setEnabled", Some(true)), ("setEnabled", Some(false)), ("enabled", None)] {
        all.push(format!("{method} {on:?}: {}", call(method, on)));
        all.append(&mut systemd.told.lock().expect("told"));
    }
    all.push(world.read("config/kaccessrc").unwrap_or_default());
    Ok(all)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_reader() -> Result<()> {
    for settings in ["", "[ScreenReader]\nEnabled=true\n", "[ScreenReader]\nEnabled=false\nOther=1\n", "[ScreenReader]\nSystemdManaged=true\nEnabled=true\n"] {
        for state in [["disabled", "inactive"], ["enabled", "active"], ["", "failed"]] {
            let [theirs, ours] = PROGRAMS.map(|p| reader(p, settings, state));
            let (theirs, ours) = (theirs?, ours?);
            ensure!(theirs == ours, "{settings} {state:?}\n{theirs:#?}\n{ours:#?}");
        }
    }
    println!("12 screen readers, 0 differ");
    Ok(())
}

struct Side {
    world: World,
    bus: Connection,
    heard: Log,
}

impl Side {
    fn new(program: &str) -> Result<Self> {
        let only = ["statusnotifierwatcher"];
        let mut world = world_with(program, &only)?;
        for folder in ["Desktop/sub dir", "Desktop/grün #1/deep", "Other", "elsewhere"] {
            fs::create_dir_all(world.folder.join("home").join(folder))?;
        }
        world.write("config/user-dirs.dirs", "XDG_DESKTOP_DIR=\"$HOME/Desktop\"\n")?;
        world.write("config/trashrc", "[Status]\nEmpty=true\n")?;
        let ears = world.session.connect()?;
        let heard = listen(&ears, MatchRule::builder().interface(NOTIFY)?.build(), |m| {
            let body = m.body();
            let what = body.deserialize::<Vec<String>>().or_else(|_| body.deserialize::<String>().map(|s| vec![s]));
            format!("{} {} {what:?}", m.header().path().map_or("", |p| p.as_str()), m.header().member().map_or("", |p| p.as_str()))
        })?;
        let bus = begin_with(&mut world, program, &only)?;
        for module in ["desktopnotifier", "filenamesearchmodule"] {
            let is_there: bool = bus.call_method(Some(DAEMON), "/kded", Some(DAEMON), "loadModule", &module)?.body().deserialize()?;
            ensure!(is_there, "{program} has no {module}");
        }
        Ok(Self { world, bus, heard })
    }

    fn say(&self, what: &str, folder: &str) -> Result<()> { Ok(self.bus.emit_signal(None::<&str>, "/", NOTIFY, what, &folder)?) }

    /// Without the same thing twice: KDE's says it for every file.
    fn heard(&self, but: &str) -> Vec<String> {
        let mut all: Vec<_> = std::mem::take(&mut *self.heard.lock().expect("heard"));
        all.retain(|l| !l.contains(but));
        all.sort();
        all.dedup();
        all
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_desktop() -> Result<()> {
    let sides = [Side::new(PROGRAMS[0])?, Side::new(PROGRAMS[1])?];
    let compare = |what: &str| -> Result<usize> {
        thread::sleep(Duration::from_millis(250));
        let [theirs, ours] = [&sides[0], &sides[1]].map(|s| s.heard("nothing"));
        ensure!(theirs == ours, "{what}\n{theirs:#?}\n{ours:#?}");
        Ok(ours.len())
    };
    let link = |url: &str, kind: &str| format!("[Desktop Entry]\nType={kind}\nURL={url}\nName=x\n");
    let mut r = Random(3);
    let mut all = 0;
    for folder in ["Desktop/sub dir", "Desktop/grün #1", "Desktop/grün #1/deep"] {
        for side in &sides {
            let path = side.world.folder.join("home").join(folder);
            side.bus.call_method(Some(DAEMON), "/modules/desktopnotifier", Some("org.kde.DesktopNotifier"), "watchDir", &path.to_string_lossy().as_ref())?;
        }
    }
    for step in 0..150 {
        let folder = r.one(&["Desktop", "Desktop", "Desktop/sub dir", "Desktop/grün #1", "Desktop/grün #1/deep"]);
        let file = r.one(&["a", "b c", "trash.desktop", "Müll #2.desktop", "home.desktop", "new"]);
        let what = r.below(6);
        for side in &sides {
            let path = side.world.folder.join("home").join(folder).join(file);
            match what {
                0 if !path.exists() => fs::write(&path, link("trash:/", "Link"))?,
                1 if !path.exists() => fs::write(&path, link(if step % 2 == 0 { "/home" } else { "trash:/" }, if step % 2 == 0 { "Link" } else { "Application" }))?,
                2 if path.exists() => fs::remove_file(&path)?,
                3 if path.exists() => fs::rename(&path, path.with_file_name("moved"))?,
                // KDE's programs write their settings next to the old ones and swap them.
                4 | 5 => {
                    side.world.write("config/trashrc.new", &format!("[Status]\nEmpty={}\n", step % 2 == 0))?;
                    fs::rename(side.world.folder.join("config/trashrc.new"), side.world.folder.join("config/trashrc"))?;
                }
                _ => {}
            }
        }
        all += compare(&format!("{step}: {what} {folder}/{file}"))?;
    }
    println!("150 steps, {all} heard, 0 differ");
    ensure!(all > 40, "too little happened");
    for (dirs, is_new) in [("XDG_DESKTOP_DIR=\"$HOME/Desktop\"\n#\n", false), ("XDG_DESKTOP_DIR=\"$HOME/Other\"\n", true)] {
        for side in &sides {
            side.world.write("config/user-dirs.new", dirs)?;
            fs::rename(side.world.folder.join("config/user-dirs.new"), side.world.folder.join("config/user-dirs.dirs"))?;
        }
        ensure!((compare(dirs)? == 1) == is_new, "{dirs}");
    }
    // Unlike KDE's, ours also hears about files in the new place, without being told to.
    sides[1].world.write("home/Other/new", "")?;
    thread::sleep(Duration::from_millis(250));
    ensure!(sides[1].heard("nothing") == [r#"/ FilesAdded Ok(["desktop:/"])"#], "nobody looks at the new desktop");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_names() -> Result<()> {
    let sides = [Side::new(PROGRAMS[0])?, Side::new(PROGRAMS[1])?];
    let searches = ["filenamesearch:?search=a b&url=file:///home/sam&title=x", "filenamesearch:/?url=file:///home&search=ü", "file:///home/sam", "tags:/red"];
    let folders = ["file:///home/sam", "file:///home/sam/a b", "file:///home/sam/grün/x%23y", "smb://server/home/sam", "trash:/"];
    let mut r = Random(6);
    let (mut open, mut heard): (Vec<&str>, usize) = (Vec::new(), 0);
    for step in 0..80 {
        let (search, folder) = (r.one(&searches), r.one(&folders));
        let what = r.below(3);
        for side in &sides {
            match what {
                0 if !open.contains(&search) => side.say("enteredDirectory", search)?,
                1 if open.contains(&search) => side.say("leftDirectory", search)?,
                _ => side.say("FilesAdded", folder)?,
            }
        }
        match what {
            0 if !open.contains(&search) => open.push(search),
            1 => open.retain(|s| *s != search),
            _ => {}
        }
        let start = Instant::now();
        loop {
            thread::sleep(Duration::from_millis(50));
            let [theirs, ours] = [&sides[0], &sides[1]].map(|s| s.heard.lock().expect("heard").clone());
            let sorted = |mut all: Vec<String>| {
                all.sort();
                all
            };
            if sorted(theirs.clone()) == sorted(ours.clone()) {
                break;
            }
            ensure!(start.elapsed() < Duration::from_secs(2), "{step}: {what} {search} {folder}, open are {open:?}\n{theirs:#?}\n{ours:#?}");
        }
        heard += sides[1].heard("Directory").iter().filter(|l| l.contains("filenamesearch")).count();
        sides[0].heard("");
    }
    println!("80 steps, {heard} searches looked again, 0 differ");
    ensure!(heard > 15, "too little happened");
    // KDE's looks again in every search, whatever has changed.
    let ours = &sides[1];
    ours.say("enteredDirectory", searches[0])?;
    ours.say("FilesAdded", "file:///srv")?;
    thread::sleep(Duration::from_millis(100));
    ensure!(!ours.heard("Directory").iter().any(|l| l.contains("filenamesearch") && l.contains("/home/sam")), "that folder is somewhere else");
    Ok(())
}

#[test]
#[ignore = "needs a private bus"]
fn missing_reader() -> Result<()> {
    let only = ["statusnotifierwatcher", "screenreader"];
    let mut world = world_with(PROGRAMS[1], &only)?;
    let old = "[ScreenReader]\nEnabled=true\n";
    world.write("config/kaccessrc", old)?;
    let _bus = begin_with(&mut world, PROGRAMS[1], &only)?;
    ensure!(world.read("config/kaccessrc").as_deref() == Some(old), "it has forgotten that");
    Ok(())
}
