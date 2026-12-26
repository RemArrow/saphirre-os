// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Modules from other packages, and modules that only start when somebody calls them.
use super::{Log, PROGRAMS, begin_with, listen, world_with};
use anyhow::{Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::process::Command;
use std::sync::Once;
use std::thread;
use std::time::{Duration, Instant};
use zbus::MatchRule;
use zbus::blocking::Connection;
use zbus::blocking::fdo::DBusProxy;
use zbus::zvariant::Value;

const DAEMON: &str = "org.kde.kded6";
const FOLDER: &str = "/tmp/plugins/kf6/kded";
/// Each with what it says about itself
const GUESTS: [(&str, &str); 4] = [("first", r#""X-KDE-Kded-autoload": true"#), ("second", r#""X-KDE-Kded-autoload": false, "X-KDE-DBus-ServiceName": "org.example.second""#),
    ("third", r#""X-KDE-Kded-autoload": false, "X-KDE-Kded-load-on-demand": false"#), ("fourth", r#""X-KDE-Kded-autoload": true, "X-KDE-OnlyShowOnQtPlatforms": ["xcb"]"#)];
/// Some of ours that don't change anything by themselves
const OURS: [&str; 9] = ["appmenu", "gtkconfig", "mprisservice", "remotenotifier", "ktimezoned", "soliduiserver", "desktopnotifier", "filenamesearchmodule", "trashdirnotify"];
const ONLY: [&str; 1] = ["statusnotifierwatcher"];

fn prepare() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = symlink("saphirre-guests", "/work/target/release/guests");
        fs::create_dir_all(FOLDER).expect("folder");
        let flags = Command::new("pkg-config").args(["--cflags", "--libs", "Qt6Widgets", "Qt6DBus"]).output().expect("pkg-config").stdout;
        let flags = String::from_utf8(flags).expect("text");
        let all = GUESTS.map(|(name, about)| {
            let folder = format!("/tmp/{name}");
            fs::create_dir_all(&folder).expect("folder");
            fs::write(format!("{folder}/guest.json"), format!("{{\"KPlugin\": {{\"Name\": \"{name}\"}}, {about}}}")).expect("json");
            let define = format!("-DNAME=\"{name}\"");
            let kde = ["KCoreAddons", "KDBusAddons"].map(|n| format!("-I/usr/include/KF6/{n}"));
            let moc = Command::new("/usr/lib/qt6/moc").args(["/src/tests/services/guest.cpp", "-o"]).arg(format!("{folder}/guest.moc")).arg(format!("-I{folder}")).args(&kde).status();
            assert!(moc.expect("moc").success());
            let mut command = Command::new("g++");
            command.args(["-shared", "-fPIC", "/src/tests/services/guest.cpp", "-o"]).arg(format!("{FOLDER}/{name}.so")).arg(format!("-I{folder}")).arg(define);
            command.args(kde).args(flags.split_whitespace()).args(["-lKF6CoreAddons", "-lKF6DBusAddons"]).spawn().expect("g++")
        });
        for mut one in all {
            assert!(one.wait().expect("g++").success());
        }
        fs::write(format!("{FOLDER}/broken.so"), "not a program").expect("file");
    });
}

/// zbus doesn't say whether there are two numbers, or one thing that has two.
fn is_point(message: &zbus::Message) -> bool { message.data().windows(4).any(|w| w == b"(ii)") }

struct Side {
    world: World,
    bus: Connection,
    heard: Log,
}

impl Side {
    fn new(program: &str, settings: &str) -> Result<Self> {
        prepare();
        let mut world = world_with(program, &ONLY)?;
        world.variables.push(("QT_PLUGIN_PATH".into(), "/tmp/plugins".into()));
        world.write("config/kded5rc", settings)?;
        let ears = world.session.connect()?;
        let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(DAEMON)?.path_namespace("/modules")?.build();
        let heard = listen(&ears, rule, |m| {
            let header = m.header();
            format!("{} {}.{} {:?}", header.path().map_or("", |p| p.as_str()), header.interface().map_or("", |p| p.as_str()), header.member().map_or("", |p| p.as_str()), (m.body().deserialize::<(String, i32)>().ok(), m.body().deserialize::<(i32, i32)>().ok(), is_point(m)))
        })?;
        let bus = begin_with(&mut world, program, &ONLY)?;
        let side = Self { world, bus, heard };
        Ok(side)
    }

    fn daemon(&self, method: &str, name: &str, on: bool) -> String {
        let reply = match method {
            "setModuleAutoloading" => self.bus.call_method(Some(DAEMON), "/kded", Some(DAEMON), method, &(name, on)),
            "reconfigure" => self.bus.call_method(Some(DAEMON), "/kded", Some(DAEMON), method, &()),
            _ => self.bus.call_method(Some(DAEMON), "/kded", Some(DAEMON), method, &name),
        };
        reply.map_or_else(|e| e.to_string(), |r| r.body().deserialize::<bool>().map_or_else(|_| "nothing".into(), |b| b.to_string()))
    }

    fn call(&self, name: &str, method: &str) -> String {
        let (path, interface) = (format!("/modules/{name}"), Some("org.example.Guest"));
        let reply = match method {
            "echo" => {
                let all = HashMap::from([("a", Value::from((1u8, vec!["x", "ü"], HashMap::from([("deep", Value::from(2.5))]))))]);
                self.bus.call_method(Some(DAEMON), &*path, interface, method, &(all, vec!["b", "c"], -5i64))
            }
            "middle" => self.bus.call_method(Some(DAEMON), &*path, interface, method, &((10i32, 20i32, 5i32, 7i32),)),
            "say" => self.bus.call_method(Some(DAEMON), &*path, interface, method, &"loud"),
            "word" => self.bus.call_method(Some(DAEMON), format!("{path}/more"), Some("org.freedesktop.DBus.Properties"), "Get", &("org.example.More", "word")),
            "Introspect" => self.bus.call_method(Some(DAEMON), &*path, Some("org.freedesktop.DBus.Introspectable"), method, &()),
            "without" => self.bus.call_method(Some(DAEMON), &*path, None::<&str>, "calls", &()),
            _ => self.bus.call_method(Some(DAEMON), &*path, interface, method, &()),
        };
        match reply {
            Ok(reply) if *reply.body().signature() == zbus::zvariant::Signature::Unit => "nothing".into(),
            Ok(reply) if method == "Introspect" => reply.body().deserialize::<String>().map(|t| t.contains("org.example.Guest").to_string()).unwrap_or_default(),
            // A map has no order.
            Ok(reply) if method == "echo" => reply.body().deserialize::<HashMap<String, Value>>().map(|all| format!("{:?}", all.iter().collect::<std::collections::BTreeMap<_, _>>())).unwrap_or_else(|e| e.to_string()),
            Ok(reply) => format!("{:?} {}", reply.body().deserialize::<zbus::zvariant::Structure>(), is_point(&reply)),
            Err(e) => e.to_string(),
        }
    }

    fn loaded(&self) -> Result<Vec<String>> {
        let mut all: Vec<String> = self.bus.call_method(Some(DAEMON), "/kded", Some(DAEMON), "loadedModules", &())?.body().deserialize()?;
        all.sort();
        Ok(all)
    }

    fn heard(&self) -> Vec<String> { self.heard.lock().expect("heard").clone() }

    fn has_name(&self) -> Result<bool> { Ok(DBusProxy::new(&self.bus)?.name_has_owner("org.example.second".try_into()?)?) }
}

/// Both sides have the same, sooner or later.
fn same<T: PartialEq + std::fmt::Debug>(sides: &[Side; 2], what: &str, look: impl Fn(&Side) -> Result<T>) -> Result<()> {
    let start = Instant::now();
    loop {
        let [theirs, ours] = [look(&sides[0])?, look(&sides[1])?];
        if theirs == ours {
            return Ok(());
        }
        ensure!(start.elapsed() < Duration::from_secs(5), "{what}\n{theirs:#?}\n{ours:#?}\n{}", sides[1].world.read("log").unwrap_or_default());
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_guests() -> Result<()> {
    let mut count = 0;
    let mut answers = std::collections::BTreeMap::new();
    for (seed, settings) in [(1u64, ""), (2, "[Module-first]\nautoload=false\n[Module-third]\nautoload=true\n")] {
        let mut r = Random(seed);
        let sides = [Side::new(PROGRAMS[0], settings)?, Side::new(PROGRAMS[1], settings)?];
        same(&sides, "at the start", Side::loaded)?;
        for step in 0..150 {
            let guest = if r.below(12) == 0 { r.one(&["broken", "nobody", "a/b"]) } else { r.one(&GUESTS).0 };
            let (what, [theirs, ours]) = match r.below(10) {
                0..=2 => {
                    let method = r.one(&["loadModule", "unloadModule", "isModuleAutoloaded", "isModuleLoadedOnDemand", "setModuleAutoloading", "reconfigure"]);
                    let on = r.below(2) == 0;
                    (format!("{method} {guest} {on}"), [0, 1].map(|i| sides[i].daemon(method, guest, on)))
                }
                3..=6 => {
                    let method = r.one(&["echo", "calls", "nothing", "fail", "say", "word", "Introspect", "without", "missing", "middle"]);
                    (format!("{method} of {guest}"), [0, 1].map(|i| sides[i].call(guest, method)))
                }
                7 | 8 => {
                    // Not every one of ours has something there.
                    let name = r.one(&OURS);
                    sides.iter().for_each(|s| _ = s.call(name, "Introspect"));
                    (format!("somebody calls {name}"), ["".into(), "".into()])
                }
                _ => {
                    let name = r.one(&OURS);
                    (format!("unloadModule {name}"), [0, 1].map(|i| sides[i].daemon("unloadModule", name, false)))
                }
            };
            ensure!(theirs == ours, "{seed}, {step}, {what}:\n{theirs}\n{ours}\n{}", sides[1].world.read("log").unwrap_or_default());
            *answers.entry(ours.chars().take(40).collect::<String>()).or_insert(0) += 1;
            same(&sides, &what, Side::loaded)?;
            same(&sides, &what, |s| Ok(s.heard()))?;
            count += 1;
        }
        same(&sides, "names", |s| if s.loaded()?.iter().any(|l| l == "second") { s.has_name() } else { Ok(true) })?;
        ensure!(sides[1].heard().len() > 4, "{:?}", sides[1].heard());
    }
    println!("{count} wishes, 0 differ: {answers:#?}");
    Ok(())
}

/// A crash only takes other modules from other packages along.
#[test]
#[ignore = "needs KDE's program"]
fn own_guests() -> Result<()> {
    let mut side = Side::new(PROGRAMS[1], "")?;
    let start = Instant::now();
    while side.loaded()? != ["first", "statusnotifierwatcher"] {
        ensure!(start.elapsed() < Duration::from_secs(10), "{:?}", side.loaded()?);
        thread::sleep(Duration::from_millis(10));
    }
    let count = |name: &str| fs::read_dir("/proc").map(|all| all.flatten().filter(|p| fs::read_to_string(p.path().join("cmdline")).is_ok_and(|c| c.split('\0').next().is_some_and(|c| c.ends_with(name)))).count());
    ensure!(side.call("first", "calls").contains('1') && side.call("first", "calls").contains('2') && side.world.running());
    let answer = side.call("first", "crash");
    ensure!(answer.contains("NoReply") || answer.contains("disconnected"), "{answer}");
    let start = Instant::now();
    while side.loaded()? != ["statusnotifierwatcher"] {
        ensure!(start.elapsed() < Duration::from_secs(5), "{:?}", side.loaded()?);
        thread::sleep(Duration::from_millis(10));
    }
    // The next call starts it anew.
    let answer = side.call("first", "calls");
    ensure!(answer.contains('1') && side.world.running(), "{answer}");
    // Without modules that run, the program for them ends.
    side.world.write("config/kded5rc", "[Module-first]\nautoload=false\n")?;
    side.daemon("unloadModule", "first", false);
    side.daemon("reconfigure", "", false);
    ensure!(side.loaded()? == ["statusnotifierwatcher"], "{:?}", side.loaded()?);
    let start = Instant::now();
    while count("release/guests")? > 0 {
        ensure!(start.elapsed() < Duration::from_secs(5), "it goes on");
        thread::sleep(Duration::from_millis(10));
    }
    // It ends with ours, too.
    side.daemon("loadModule", "second", false);
    ensure!(count("release/guests")? == 1);
    side.world.quit()?;
    let start = Instant::now();
    while count("release/guests")? > 0 {
        ensure!(start.elapsed() < Duration::from_secs(5), "it goes on without ours");
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Without the program for them, whoever calls such a module hears that, and at once.
#[test]
#[ignore = "needs KDE's program"]
fn no_guests() -> Result<()> {
    fs::create_dir_all("/tmp/alone")?;
    fs::copy(PROGRAMS[1], "/tmp/alone/modules")?;
    let mut side = Side::new("/tmp/alone/modules", "")?;
    let start = Instant::now();
    let answer = side.call("first", "calls");
    ensure!(answer.contains("Failed") && start.elapsed() < Duration::from_secs(2), "{answer} after {:?}", start.elapsed());
    ensure!(side.daemon("loadModule", "first", false) == "false" && side.loaded()? == ["statusnotifierwatcher"] && side.world.running());
    Ok(())
}

/// The next one is there as soon as somebody hears that it is.
#[test]
#[ignore = "needs KDE's program"]
fn there_again_at_once() -> Result<()> {
    let side = Side::new(PROGRAMS[1], "")?;
    let has = || side.bus.call_method(Some(DAEMON), "/StatusNotifierWatcher", Some("org.freedesktop.DBus.Properties"), "Get", &("org.kde.StatusNotifierWatcher", "ProtocolVersion"));
    for round in 0..50 {
        ensure!(side.daemon("unloadModule", "statusnotifierwatcher", false) == "true", "{round}");
        if round % 2 == 0 {
            ensure!(has().is_err() && !DBusProxy::new(&side.bus)?.name_has_owner("org.kde.StatusNotifierWatcher".try_into()?)?, "{round}: it's still there");
        }
        ensure!(side.daemon("loadModule", "statusnotifierwatcher", false) == "true", "{round}");
        for _ in 0..3 {
            ensure!(has().is_ok() && DBusProxy::new(&side.bus)?.name_has_owner("org.kde.StatusNotifierWatcher".try_into()?)?, "{round}: {:?}", has());
        }
    }
    Ok(())
}
