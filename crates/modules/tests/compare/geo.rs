// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The time zone of the place, without the internet: a library answers for Qt, and a script in place of curl.
use super::{ALONE, Log, PROGRAMS, begin_with, world_with};
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::pretend::{Objects, Pretend, properties};
use saphirre_kde::testing::{Random, World};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, connection};
use zbus::interface;
use zbus::zvariant::ObjectPath;

const ONLY: [&str; 2] = ["statusnotifierwatcher", "geotimezoned"];
const DAEMON: &str = "org.kde.kded6";
const NETWORK: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const REQUEST: &str = "https://geoip.kde.org/v1/timezone KDE/Plasma/geotimezoned/6.8.4\n";

struct Time {
    zone: String,
    link: PathBuf,
    log: Log,
}

/// Each program sees its own /etc/localtime.
const APART: &str = "/usr/bin/unshare --mount /tmp/apart";

fn move_to(link: &Path, zone: &str) {
    let new = link.with_extension("new");
    symlink(format!("/usr/share/zoneinfo/{zone}"), &new).expect("link");
    fs::rename(new, link).expect("link");
}

#[interface(name = "org.freedesktop.timedate1")]
impl Time {
    #[zbus(property)]
    fn timezone(&self) -> &str { &self.zone }

    fn set_timezone(&mut self, zone: &str, interactive: bool) {
        self.log.lock().expect("log").push(format!("{zone} {interactive}"));
        self.zone = zone.into();
        move_to(&self.link, zone);
    }
}

struct Panel(Log);

#[interface(name = "org.kde.osdService")]
impl Panel {
    #[zbus(name = "showText")]
    fn show_text(&self, icon: &str, text: &str) { self.0.lock().expect("log").push(format!("{icon} {text}")); }
}

fn connection(i: usize) -> String { format!("{ROOT}/ActiveConnection/{i}") }

fn network(world: &World) -> Result<Pretend> {
    let paths = (1..=4).map(|i| ObjectPath::try_from(connection(i))).collect::<zbus::zvariant::Result<Vec<_>>>()?;
    let main = properties([("Version", "1.54.0".into()), ("Connectivity", 4u32.into()), ("Metered", 2u32.into()), ("ActiveConnections", paths.into()), ("PrimaryConnection", ObjectPath::try_from(connection(1))?.into()), ("Devices", Vec::<ObjectPath>::new().into())]);
    let mut objects = Objects::from([(ROOT.into(), BTreeMap::from([(NETWORK.into(), main)]))]);
    for i in 1..=4 {
        let settings = ObjectPath::try_from(format!("{ROOT}/Settings/{i}"))?;
        objects.insert(connection(i), BTreeMap::from([(ACTIVE.into(), properties([("Uuid", format!("network-{i}").into()), ("Vpn", (i == 4).into()), ("Connection", settings.into())]))]));
    }
    Pretend::new(&world.system, NETWORK, ROOT, &[], objects)
}

fn prepare() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let flags = Command::new("pkg-config").args(["--cflags", "--libs", "Qt6Network"]).output().expect("pkg-config");
        let flags = String::from_utf8_lossy(&flags.stdout).into_owned();
        assert!(Command::new("g++").args(["-O1", "-shared", "-fPIC", "-o", "/tmp/geo.so", "/src/tests/services/geo.cpp"]).args(flags.split_whitespace()).status().expect("g++").success());
        let _ = fs::remove_file("/usr/bin/curl");
        fs::write("/usr/bin/curl", "#!/bin/bash\nwhile [[ $# -gt 1 ]]; do [[ $1 == -A ]] && agent=$2; shift; done\necho \"$1 $agent\" >> \"$HOME/requests\"\nsleep 0.05\ncat \"$HOME/reply\"\n").expect("script");
        fs::write("/tmp/apart", "#!/bin/sh\nmount --bind \"$HOME/zone\" /run/zone && unset TZ && exec \"$@\"\n").expect("script");
        for file in ["/usr/bin/curl", "/tmp/apart"] {
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).expect("script");
        }
        fs::create_dir_all("/run/zone").expect("folder");
        let _ = fs::remove_file("/etc/localtime");
        symlink("/run/zone/localtime", "/etc/localtime").expect("link");
    });
}

type State = (String, Vec<String>, Vec<String>, String);

fn run(program: &str, seed: u64, steps: usize) -> Result<Vec<State>> {
    let mut world = world_with(program, &ONLY)?;
    // Minutes pass in less than a second.
    world.variables.extend([("LD_PRELOAD".into(), if program == PROGRAMS[0] { "/tmp/clock.so:/tmp/geo.so" } else { "/tmp/clock.so" }.into()), ("SPEED".into(), "200".into())]);
    world.write("state/geotimezonedstaterc", "[Network]\nLastConnectionUuid=network-1\n")?;
    world.write("home/reply", r#"{"time_zone":"America/Detroit"}"#)?;
    let (times, texts) = (Log::default(), Log::default());
    let link = world.folder.join("home/zone/localtime");
    fs::create_dir_all(link.with_file_name(""))?;
    move_to(&link, "Europe/Berlin");
    let _time = connection::Builder::address(&*world.system.address)?.name("org.freedesktop.timedate1")?.serve_at("/org/freedesktop/timedate1", Time { zone: "Europe/Berlin".into(), link, log: times.clone() })?.build()?;
    let _panel = connection::Builder::address(&*world.session.address)?.name("org.kde.plasmashell")?.serve_at("/org/kde/osdService", Panel(texts.clone()))?.build()?;
    let nm = network(&world)?;
    let bus = begin_with(&mut world, &format!("{APART} {program}"), &ONLY)?;
    let wait = |bus: &Connection| -> Result<State> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(2000) {
            // Rust's timers only look at the fast clock when something happens.
            bus.call_method(Some(DAEMON), "/", Some("org.freedesktop.DBus.Peer"), "Ping", &())?;
            thread::sleep(Duration::from_millis(20));
        }
        let saved = world.read("state/geotimezonedstaterc").unwrap_or_default();
        // Which name the zone has is up to us. The time is the same.
        let texts = texts.lock().expect("log").iter().map(|t| t.split(" (").next().unwrap_or_default().to_owned()).collect();
        let last = saved.lines().find(|l| l.starts_with("LastConnectionUuid")).unwrap_or_default().to_owned();
        Ok((world.read("home/requests").unwrap_or_default(), times.lock().expect("log").clone(), texts, last))
    };
    let go = |i| nm.set(ROOT, NETWORK, "PrimaryConnection", ObjectPath::try_from(connection(i))?);
    let mut seen = vec![wait(&bus)?];
    go(4)?;
    seen.push(wait(&bus)?);
    ensure!(seen.iter().all(|s| s.0.is_empty()), "{program} asked: {seen:?}");
    go(2)?;
    seen.push(wait(&bus)?);
    ensure!(seen[2].0 == REQUEST && seen[2].1 == ["America/Detroit true"] && seen[2].3.ends_with("network-2"), "{program}: {seen:#?} {:?}", world.read("log"));
    let mut r = Random(seed);
    for _ in 0..steps {
        world.write("home/reply", r.one(&[r#"{"time_zone":"Europe/Berlin"}"#, r#"{"time_zone":"Europe/Paris"}"#, "{}", "[", r#"{"time_zone":5}"#, r#"{"time_zone":"Asia/Tokyo"}"#]))?;
        nm.set(ROOT, NETWORK, "Connectivity", r.one(&[0u32, 1, 2, 3, 4, 4, 4]))?;
        nm.set(ROOT, NETWORK, "Metered", r.one(&[0u32, 1, 2, 2, 3, 4]))?;
        go(r.one(&[1, 2, 3, 4]))?;
        if r.below(3) == 0 {
            let reply = bus.call_method(Some(DAEMON), "/modules/geotimezoned", Some("org.kde.geotimezoned"), "refresh", &());
            let said = match reply {
                Ok(m) => m.body().deserialize::<String>()?,
                // How the reply is broken has other words.
                Err(zbus::Error::MethodError(name, ..)) => name.to_string(),
                Err(e) => return Err(e.into()),
            };
            seen.push((said, Vec::new(), Vec::new(), String::new()));
        }
        seen.push(wait(&bus)?);
    }
    Ok(seen)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_geo() -> Result<()> {
    prepare();
    let (mut steps, mut requests, mut texts) = (0, 0, 0);
    for seed in [3, 4] {
        let [theirs, ours] = thread::scope(|s| [PROGRAMS[0], ALONE].map(|p| s.spawn(move || run(p, seed, 11))).map(|t| t.join().expect("no panic")));
        let (theirs, ours) = (theirs?, ours?);
        for (i, (a, b)) in theirs.iter().zip(&ours).enumerate() {
            ensure!(a == b, "seed {seed}, step {i}:\n{a:#?}\n{b:#?}");
        }
        let last = ours.last().context("empty")?;
        (steps, requests, texts) = (steps + ours.len(), requests + last.0.lines().count(), texts + last.2.len());
    }
    println!("{steps} steps, {requests} questions, {texts} new times, 0 differ");
    ensure!(requests > 10 && texts > 3);
    Ok(())
}
