// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The keys to log out, shut down and restart.
use super::media::Manager;
use super::{Log, PROGRAMS, begin, settled, world};
use anyhow::{Result, ensure};
use saphirre_kde::testing::World;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use zbus::blocking::{Connection, connection};
use zbus::{fdo, interface};

const KEYS: [&str; 8] = ["Log Out", "LogOut", "Shut Down", "Reboot", "Log Out Without Confirmation", "Halt Without Confirmation", "Reboot Without Confirmation", "Something else"];
/// What the login service says. The last one says nothing.
const LOGIN: [&str; 9] = ["yes", "no", "na", "challenge", "inhibited", "inhibited-blocked", "challenge-inhibitor-blocked", "error", ""];
const FORBIDDEN: [&str; 4] = ["", "action/logout=false", "logout=false", "action/shutdown=false"];

struct Screen(Log);

#[interface(name = "org.kde.LogoutPrompt")]
impl Screen {
    #[zbus(name = "promptAll")]
    fn all(&self) { self.0.lock().expect("log").push("screen: all".into()); }
    #[zbus(name = "promptLogout")]
    fn logout(&self) { self.0.lock().expect("log").push("screen: log out".into()); }
    #[zbus(name = "promptShutDown")]
    fn shutdown(&self) { self.0.lock().expect("log").push("screen: shut down".into()); }
    #[zbus(name = "promptReboot")]
    fn reboot(&self) { self.0.lock().expect("log").push("screen: restart".into()); }
}

struct End(Log);

#[interface(name = "org.kde.Shutdown")]
impl End {
    #[zbus(name = "logout")]
    fn logout(&self) { self.0.lock().expect("log").push("log out".into()); }
    #[zbus(name = "logoutAndShutdown")]
    fn shutdown(&self) { self.0.lock().expect("log").push("shut down".into()); }
    #[zbus(name = "logoutAndReboot")]
    fn reboot(&self) { self.0.lock().expect("log").push("restart".into()); }
}

struct Lock(Arc<Mutex<bool>>);

#[interface(name = "org.freedesktop.ScreenSaver")]
impl Lock {
    fn get_active(&self) -> bool { *self.0.lock().expect("lock") }
}

struct Login(&'static str);

#[interface(name = "org.freedesktop.login1.Manager")]
impl Login {
    fn can_power_off(&self) -> fdo::Result<String> { if self.0 == "error" { Err(fdo::Error::Failed("no".into())) } else { Ok(self.0.into()) } }
    /// So that nobody mixes them up.
    fn can_reboot(&self) -> fdo::Result<String> { if self.0 == "error" { Err(fdo::Error::Failed("no".into())) } else { Ok(if self.0 == "yes" { "no" } else { "yes" }.into()) } }
}

struct Stage {
    _world: World,
    bus: Connection,
    manager: Connection,
    registered: Log,
    log: Log,
    locked: Arc<Mutex<bool>>,
    saver: Connection,
    _others: [Option<Connection>; 2],
}

fn stage(program: &str, login: &'static str, forbidden: &str) -> Result<Stage> {
    let mut world = world(program)?;
    world.write("system/kdeglobals", &format!("[KDE Action Restrictions]\n{forbidden}\n"))?;
    let (registered, log, locked) = (Log::default(), Log::default(), Arc::default());
    let on = |bus: &str, name: &str| connection::Builder::address(bus)?.name(name.to_owned());
    let session = world.session.address.clone();
    let manager = on(&session, "org.kde.kglobalaccel")?.serve_at("/kglobalaccel", Manager(registered.clone()))?.build()?;
    let ends = on(&session, "org.kde.LogoutPrompt")?.name("org.kde.Shutdown")?.serve_at("/LogoutPrompt", Screen(log.clone()))?.serve_at("/Shutdown", End(log.clone()))?.build()?;
    let saver = on(&session, "org.freedesktop.ScreenSaver")?.serve_at("/ScreenSaver", Lock(Arc::clone(&locked)))?.build()?;
    let system = if login.is_empty() { None } else { Some(on(&world.system.address, "org.freedesktop.login1")?.serve_at("/org/freedesktop/login1", Login(login))?.build()?) };
    let bus = begin(&mut world, program)?;
    Ok(Stage { _world: world, bus, manager, registered, log, locked, saver, _others: [Some(ends), system] })
}

impl Stage {
    fn press(&self, key: &str, wanted: Option<&Vec<String>>) -> Result<Vec<String>> {
        self.manager.emit_signal(None::<&str>, "/component/ksmserver", "org.kde.kglobalaccel.Component", "globalShortcutPressed", &("ksmserver", key, 0i64))?;
        let wanted = wanted.filter(|w| !w.is_empty());
        if wanted.is_none() {
            // KDE's answers this after the key. That nothing comes only shows after a while.
            let _ = self.bus.call_method(Some("org.kde.kded6"), "/kded", Some("org.kde.kded6"), "loadedModules", &());
            thread::sleep(Duration::from_millis(120));
        }
        let seen = settled(|| Ok(self.log.lock().expect("log").clone()), wanted);
        self.log.lock().expect("log").clear();
        seen
    }

    fn all(&self, wanted: Option<&Vec<Vec<String>>>) -> Result<Vec<Vec<String>>> {
        let mut out = Vec::new();
        for key in KEYS {
            out.push(self.press(key, wanted.and_then(|w| w.get(out.len())))?);
        }
        *self.locked.lock().expect("lock") = true;
        for key in [KEYS[0], KEYS[1]] {
            out.push(self.press(key, wanted.and_then(|w| w.get(out.len())))?);
        }
        // Nobody knows whether it is locked, whatever it was before. Then it is open again.
        self.saver.release_name("org.freedesktop.ScreenSaver")?;
        out.push(self.press(KEYS[0], wanted.and_then(|w| w.get(out.len())))?);
        *self.locked.lock().expect("lock") = false;
        out.push(self.press(KEYS[0], wanted.and_then(|w| w.get(out.len())))?);
        self.saver.request_name("org.freedesktop.ScreenSaver")?;
        out.push(self.press(KEYS[0], wanted.and_then(|w| w.get(out.len())))?);
        Ok(out)
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_ends() -> Result<()> {
    let cases: Vec<_> = LOGIN.iter().flat_map(|l| FORBIDDEN.iter().map(move |f| (*l, *f))).collect();
    let one = |(login, forbidden): (&'static str, &str)| -> Result<usize> {
        let [theirs, ours] = PROGRAMS.map(|p| stage(p, login, forbidden));
        let (theirs, ours) = (theirs?, ours?);
        let wanted = theirs.all(None)?;
        let seen = ours.all(Some(&wanted))?;
        ensure!(wanted == seen, "{login:?} {forbidden:?}:\n{wanted:?}\n{seen:?}");
        let names = |s: &Stage| s.registered.lock().expect("log").iter().filter(|l| l.contains("\"ksmserver\"")).cloned().collect::<Vec<_>>();
        ensure!(names(&theirs) == names(&ours) && names(&ours).len() == 21, "{:#?}\n{:#?}", names(&theirs), names(&ours));
        Ok(wanted.concat().len())
    };
    let mut sum = 0;
    for some in cases.chunks(6) {
        let results: Vec<_> = thread::scope(|s| some.iter().map(|c| s.spawn(move || one(*c))).collect::<Vec<_>>().into_iter().map(|t| t.join().expect("case")).collect());
        for r in results {
            sum += r?;
        }
    }
    println!("{} sessions, {} keys, {sum} did something, 0 differ", cases.len(), cases.len() * 13);
    Ok(())
}
