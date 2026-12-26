// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The start of the login screen, next to KDE's `startplasma-login-wayland`.
use super::{Differences, State, Systemd, run};
use anyhow::{Result, ensure};
use saphirre_kde::testing::World;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::connection;
use zbus::interface;
use zbus::zvariant::{ObjectPath, OwnedObjectPath};

const PROGRAMS: [&str; 2] = ["/usr/bin/startplasma-login-wayland", "/work/target/release/saphirre-session login"];
pub const SCREEN: &str = "plasma-login-wayland.target";
pub const UNIT: &str = "/org/freedesktop/systemd1/unit/login";

struct Unit(&'static str);

#[interface(name = "org.freedesktop.systemd1.Unit")]
impl Unit {
    #[zbus(property)]
    fn active_state(&self) -> &str { self.0 }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_login_screen() -> Result<()> {
    let mut all = Differences { programs: PROGRAMS, ..Differences::default() };
    all.same("a new computer", &|_| Ok(()));
    all.same("variables", &|w| {
        for (name, value) in [("LANG", "de_DE.UTF-8"), ("SNAP_NAME", "x"), ("SHELL", "/usr/bin/nologin"), ("SHLVL", "1"), ("XDG_SEAT", "seat0"), ("XDG_VTNR", "1"), ("XDG_CONFIG_DIRS", "/etc/more:/etc/xdg"), ("SDDM_SOCKET", "/run/x")] {
            w.variables.push((name.into(), value.into()));
        }
        w.write("config/plasma-localerc", "[Formats]\nLC_TIME=en_DK.UTF-8\nLC_ALL=\n[Translations]\nLANGUAGE=de:en_US\n")
    });
    // The settings can copy the look of somebody's desktop.
    for theme in ["org.kde.breezedark.desktop", "org.saphirre.rice-onyx", "org.example.gone"] {
        all.same(theme, &|w| w.write("config/kdeglobals", &format!("[KDE]\nLookAndFeelPackage={theme}\n")));
    }
    all.same("day and night", &|w| w.write("config/kdeglobals", "[KDE]\nAutomaticLookAndFeel=true\nLookAndFeelPackage=org.kde.breezedark.desktop\n"));
    all.same("an old scheme", &|w| w.write("config/kdeglobals", "[General]\nColorScheme=BreezeDark\nColorSchemeHash=123\n[Colors:View]\nBackgroundNormal=1,2,3\n"));
    all.end()
}

/// Ours only: KDE's waits for good when the compositor or the window has crashed. Whoever has started us shows another one.
#[test]
#[ignore = "needs a bus"]
fn a_login_screen_that_crashes() -> Result<()> {
    let world = World::new("Europe/Berlin")?;
    let state = Arc::new(Mutex::new(State { result: "done".into(), ..State::default() }));
    let systemd = Systemd { state: state.clone(), others: world.session.connect()?, stays: true };
    let systemd = connection::Builder::address(&*world.session.address)?.serve_at("/org/freedesktop/systemd1", systemd)?.serve_at(UNIT, Unit("active"))?.name("org.freedesktop.systemd1")?.build()?;
    let mut child = world.command(PROGRAMS[1]).stdin(Stdio::null()).stderr(std::fs::File::create(world.folder.join("log"))?).spawn()?;
    thread::sleep(Duration::from_secs(1));
    ensure!(child.try_wait()?.is_none(), "it ended by itself");
    let unit = systemd.object_server().interface::<_, Unit>(UNIT)?;
    unit.get_mut().0 = "inactive";
    zbus::block_on(unit.get().active_state_changed(unit.signal_emitter()))?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        ensure!(start.elapsed() < Duration::from_secs(5), "it stays");
        thread::sleep(Duration::from_millis(5));
    };
    let log = world.read("log").unwrap_or_default();
    ensure!(status.code() == Some(1) && log.contains("has ended"), "{status} {log}");
    // One that doesn't start at all
    let (outcome, world, time) = run(PROGRAMS[1], "dependency", &|_| Ok(()))?;
    let log = world.read("log").unwrap_or_default();
    ensure!(log.contains("doesn't start: dependency") && time < Duration::from_secs(5) && outcome.calls.iter().any(|c| c.starts_with("StopUnit")), "{time:?} {log}");
    Ok(())
}

/// The failed target may already be unloaded by the time we ask for its state.
#[test]
#[ignore = "needs a bus"]
fn login_screen_already_gone() -> Result<()> {
    let world = World::new("Europe/Berlin")?;
    let state = Arc::new(Mutex::new(State { result: "done".into(), ..State::default() }));
    let systemd = Systemd { state, others: world.session.connect()?, stays: true };
    let _bus = connection::Builder::address(&*world.session.address)?.serve_at("/org/freedesktop/systemd1", systemd)?.name("org.freedesktop.systemd1")?.build()?;
    let mut child = world.command(PROGRAMS[1]).stdin(Stdio::null()).spawn()?;
    for _ in 0..100 {
        if let Some(status) = child.try_wait()? {
            ensure!(status.code() == Some(1));
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }
    child.kill()?;
    child.wait()?;
    anyhow::bail!("still waiting for an object that is gone")
}

struct Stuck;

#[interface(name = "org.freedesktop.systemd1.Manager")]
impl Stuck {
    #[zbus(property)]
    fn environment(&self) -> Vec<String> { Vec::new() }

    fn set_environment(&self, _lines: Vec<String>) {}
    fn unset_environment(&self, _lines: Vec<String>) {}
    fn reset_failed(&self) {}
    fn subscribe(&self) {}
    // A job that never finishes
    fn start_unit(&self, _unit: &str, _mode: &str) -> OwnedObjectPath { super::JOB.try_into().unwrap() }
}

#[test]
#[ignore = "needs a bus"]
fn login_screen_never_ready() -> Result<()> {
    let world = World::new("Europe/Berlin")?;
    let bus = connection::Builder::address(&*world.session.address)?.serve_at("/org/freedesktop/systemd1", Stuck)?.name("org.freedesktop.systemd1")?.build()?;
    let mut child = world.command(PROGRAMS[1]).env("LD_PRELOAD", "/tmp/clock.so").env("SPEED", "60").stdin(Stdio::null()).stderr(std::fs::File::create(world.folder.join("log"))?).spawn()?;
    for _ in 0..100 {
        if let Some(status) = child.try_wait()? {
            let log = world.read("log").unwrap_or_default();
            ensure!(status.code() == Some(1) && log.contains("doesn't start"), "{status} {log}");
            return Ok(());
        }
        // Time only runs faster for it when something happens.
        bus.emit_signal(None::<()>, "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager", "JobRemoved", &(1u32, ObjectPath::try_from("/a/job")?, "another.service", "done"))?;
        thread::sleep(Duration::from_millis(50));
    }
    child.kill()?;
    child.wait()?;
    anyhow::bail!("still waiting for the compositor")
}
