// SPDX-FileCopyrightText: 2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2015 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What this program asks others to do: sleep, lock, show something, and write files that belong to root.
use crate::bus::PROFILES;
use crate::settings::Sleep;
use crate::steps::Light;
use anyhow::{Context, Result, anyhow, ensure};
use async_io::Async;
use rustix::time::{Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create, timerfd_settime};
use saphirre_kde::qt::{self, Map};
use saphirre_kde::service::{self, Place};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use zbus::Connection;
use zbus::fdo::DBusProxy;
use zbus::names::BusName;
use zbus::zvariant::{OwnedValue, Value};

pub const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
pub const LOGIND: Place = ["org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager"];
pub const LOCKER: Place = ["org.freedesktop.ScreenSaver", "/ScreenSaver", "org.freedesktop.ScreenSaver"];
pub const KEYBOARD: Place = ["org.freedesktop.UPower", "/org/freedesktop/UPower/KbdBacklight", "org.freedesktop.UPower.KbdBacklight"];
const PANEL: Place = ["org.kde.plasmashell", "/org/kde/osdService", "org.kde.osdService"];
/// Exists while the session ends.
const SHUTDOWN: Place = ["org.kde.Shutdown", "/Shutdown", "org.kde.Shutdown"];
const LEAVE: Place = ["org.kde.LogoutPrompt", "/LogoutPrompt", "org.kde.LogoutPrompt"];
const PLAYERS: &str = "org.mpris.MediaPlayer2.";
/// Players on a phone go on: only this computer sleeps.
const ON_PHONE: &str = "org.mpris.MediaPlayer2.kdeconnect.mpris_";
const WAKERS: &str = "/sys/class/wakeup";
const BLUETOOTH: &str = "/sys/class/bluetooth";

pub type Properties = HashMap<String, OwnedValue>;

pub fn percent(light: Light) -> i32 { if light.max > light.min { (f64::from(light.now - light.min) / f64::from(light.max - light.min) * 100.).round() as i32 } else { 0 } }

/// Say what went wrong, and go on.
pub fn complain<T>(what: &str, result: Result<T, impl std::fmt::Display>) -> Option<T> { result.map_err(|e| eprintln!("{what}: {e:#}")).ok() }

pub async fn show_keyboard(bus: &Connection, light: Light) { complain("The panel doesn't show the light", service::tell(bus, PANEL, "keyboardBrightnessChanged", &percent(light)).await); }

pub async fn show_screen(bus: &Connection, light: Light, id: &str, label: &str, index: usize) {
    // No place in particular
    let place = (0, 0, 0, 0);
    let index = i32::try_from(index).unwrap_or(-1);
    complain("The panel doesn't show the brightness", service::tell(bus, PANEL, "screenBrightnessChanged", &(percent(light), id, label, index, place)).await);
}

pub async fn show_performance(bus: &Connection, profile: &str) { complain("The panel doesn't show the profile", service::tell(bus, PANEL, "powerProfileChanged", &profile).await); }

pub async fn set_performance(system: &Connection, profile: &str) -> zbus::Result<()> {
    let [name, path, interface] = PROFILES;
    service::ask(system, [name, path, PROPERTIES], "Set", &(interface, "ActiveProfile", Value::from(profile))).await?;
    Ok(())
}

pub async fn properties(bus: &Connection, [name, path, interface]: Place<'_>) -> Result<Properties> { Ok(service::ask(bus, [name, path, PROPERTIES], "GetAll", &interface).await?.body().deserialize()?) }

pub async fn is_there(bus: &Connection, name: &str) -> bool {
    async { anyhow::Ok(DBusProxy::new(bus).await?.name_has_owner(BusName::try_from(name)?).await?) }.await.unwrap_or_default()
}

/// Something that needs root's rights. `helper` and `action` without `org.kde.powerdevil.` in front
pub async fn helper(system: &Connection, helper: &str, action: &str, arguments: &Map) -> Result<Map> {
    let mut bytes = Vec::new();
    qt::write(&mut bytes, arguments);
    let name = format!("org.kde.powerdevil.{helper}");
    let me = system.unique_name().map(|n| n.as_bytes().to_vec()).unwrap_or_default();
    let nothing = Nothing::new();
    let place = [&*name, "/", "org.kde.kf6auth"];
    let what = (format!("{name}.{action}"), me, &nothing, bytes, &nothing);
    // The last one is for open files, but there are none.
    let reply = service::ask(system, place, "performAction", &Files(what)).await?;
    let bytes: Vec<u8> = reply.body().deserialize()?;
    qt::read_answer(&bytes).context("An answer that nobody can read")?.map_err(|e| anyhow!(e))
}

/// Of an empty list of files, D-Bus wants to know that it would be files.
#[derive(serde::Serialize)]
#[serde(transparent)]
struct Files<'a>((String, Vec<u8>, &'a Nothing<'a>, Vec<u8>, &'a Nothing<'a>));

type Nothing<'a> = HashMap<&'a str, Value<'a>>;

impl zbus::zvariant::Type for Files<'_> {
    const SIGNATURE: &'static zbus::zvariant::Signature = <(String, Vec<u8>, HashMap<&str, Value>, Vec<u8>, HashMap<&str, zbus::zvariant::Fd>) as zbus::zvariant::Type>::SIGNATURE;
}

/// Whether logind can do it, maybe after asking for a password
pub async fn can(system: &Connection, what: &str) -> bool {
    let answer = async { anyhow::Ok(service::ask(system, LOGIND, what, &()).await?.body().deserialize::<String>()?) }.await;
    complain("logind doesn't know what the computer can do", answer).is_some_and(|a| matches!(&*a, "yes" | "challenge" | "inhibited" | "inhibited-blocked" | "challenge-inhibitor-blocked"))
}

/// Whether anything came of it
pub async fn sleep(session: &Connection, system: &Connection, method: &str) -> Result<()> {
    ensure!(!is_there(session, SHUTDOWN[0]).await, "the session is just ending");
    // logind may ask for a password, so there's no hurry.
    let [name, path, interface] = LOGIND;
    system.call_method(Some(name), path, Some(interface), method, &true).await?;
    Ok(())
}

/// Linux doesn't fall asleep if something wakes it up from now on.
pub async fn count_wakeups(system: &Connection) { complain("Linux may miss something that wakes it up", helper(system, "wakeupsourcehelper", "setwakeupcount", &Map::new()).await); }

/// How logind calls it, with what this computer can do
pub fn way(sleep: Sleep, both: bool, later: bool) -> &'static str {
    match sleep {
        Sleep::Later if later => "SuspendThenHibernate",
        Sleep::Both if both => "HybridSleep",
        _ => "Suspend",
    }
}

pub async fn shut_down(session: &Connection) { complain("Can't shut down", service::tell(session, SHUTDOWN, "logoutAndShutdown", &()).await); }

pub async fn lock(session: &Connection) { complain("Can't lock the screen", service::tell(session, LOCKER, "Lock", &()).await); }

pub async fn ask_to_leave(session: &Connection) { complain("Can't ask what to do", service::tell(session, LEAVE, "promptAll", &()).await); }

pub async fn pause_players(session: &Connection) -> Result<()> {
    let names = DBusProxy::new(session).await?.list_names().await?;
    for name in names.iter().filter(|n| n.starts_with(PLAYERS) && !n.starts_with(ON_PHONE)) {
        service::tell(session, [name, "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player"], "Pause", &()).await?;
    }
    Ok(())
}

/// Quotes hold words together, and three of them are one that people see.
fn words(command: &str) -> Vec<String> {
    let (mut all, mut word, mut quotes, mut quoted) = (Vec::new(), String::new(), 0, false);
    for letter in command.chars() {
        if letter == '"' {
            quotes += 1;
            if quotes == 3 {
                quotes = 0;
                word.push(letter);
            }
            continue;
        }
        if quotes > 0 {
            if quotes == 1 {
                quoted = !quoted;
            }
            quotes = 0;
        }
        if !quoted && letter.is_whitespace() {
            if !word.is_empty() {
                all.push(std::mem::take(&mut word));
            }
        } else {
            word.push(letter);
        }
    }
    all.extend(Some(word).filter(|w| !w.is_empty()));
    all
}

/// What comes back closes when the program has ended.
fn run(command: &str) -> Option<mpsc::Receiver<()>> {
    let mut words = words(command).into_iter();
    let program = words.next()?;
    let started = Command::new(&program).args(words).stdin(Stdio::null()).spawn();
    let mut child = complain(&format!("Can't start {program}"), started)?;
    let (running, over) = mpsc::channel();
    // Otherwise it stays in the list of programs after it has ended.
    thread::spawn(move || {
        _ = child.wait();
        drop(running);
    });
    Some(over)
}

/// Runs commands one after the other. People put something back at the end of a profile and change it again at the
/// beginning of the next, so that has to happen in this order. A command that takes long doesn't hold up the others.
pub fn commands() -> mpsc::Sender<String> {
    let (sender, inbox) = mpsc::channel::<String>();
    thread::spawn(move || {
        for command in inbox {
            _ = run(&command).map(|over| over.recv_timeout(Duration::from_millis(500)));
        }
    });
    sender
}

/// How often each device has woken the computer
pub type Wakeups = BTreeMap<String, u64>;

fn line(file: PathBuf) -> Option<String> { Some(fs::read_to_string(file).ok()?.trim().to_owned()) }

fn wakers() -> Vec<PathBuf> { fs::read_dir(WAKERS).into_iter().flatten().flatten().map(|e| e.path()).collect() }

pub fn wakeups() -> Wakeups { wakers().into_iter().filter_map(|w| Some((line(w.join("name"))?, line(w.join("wakeup_count"))?.parse().unwrap_or_default()))).collect() }

/// If it was a timer or the network and not the user: then the computer stays dark.
pub fn woken_quietly(before: &Wakeups) -> bool {
    let has_woken = |w: &PathBuf| Some(line(w.join("wakeup_count"))?.parse::<u64>().ok()? > before.get(&line(w.join("name"))?).copied().unwrap_or_default());
    wakers().into_iter().filter(|w| has_woken(w).unwrap_or_default()).any(|w| is_quiet(&w.join("device")))
}

fn is_quiet(device: &Path) -> bool {
    let name = |link: &str| fs::read_link(device.join(link)).ok().and_then(|l| Some(l.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
    match &*name("subsystem") {
        "power_supply" => return false,
        "rpmsg" => return true,
        _ => {}
    }
    ["alarmtimer", "rtc", "ath", "iwl"].iter().any(|d| name("driver").contains(d)) || device.join("net").exists() || carries_bluetooth(device)
}

/// A watch or headphones can wake the computer through the adapter. A hub with an adapter and a keyboard doesn't count.
fn carries_bluetooth(device: &Path) -> bool {
    let Ok(device) = device.canonicalize() else { return false };
    let adapters: Vec<_> = fs::read_dir(BLUETOOTH).into_iter().flatten().flatten().filter_map(|e| e.path().canonicalize().ok()).filter(|a| a.starts_with(&device) && *a != device).collect();
    let below = wakers().into_iter().filter_map(|w| w.join("device").canonicalize().ok()).filter(|d| d.starts_with(&device) && *d != device);
    !adapters.is_empty() && below.into_iter().all(|d| adapters.iter().any(|a| a.starts_with(&d) && *a != d))
}

/// Rings at a time of day, and wakes the computer up for it if this program may do that.
pub struct Bell(Async<OwnedFd>);

impl Bell {
    pub fn new() -> Result<Self> {
        let new = |clock| timerfd_create(clock, TimerfdFlags::CLOEXEC | TimerfdFlags::NONBLOCK);
        Ok(Self(Async::new(new(TimerfdClockId::RealtimeAlarm).or_else(|_| new(TimerfdClockId::Realtime))?)?))
    }

    /// In seconds since 1970, or not at all
    pub fn set(&self, at: Option<u64>) -> Result<()> {
        let time = |tv_sec| Timespec { tv_sec, tv_nsec: 0 };
        let when = Itimerspec { it_interval: time(0), it_value: time(at.unwrap_or_default().try_into().unwrap_or(i64::MAX)) };
        timerfd_settime(&self.0, TimerfdTimerFlags::ABSTIME, &when)?;
        Ok(())
    }

    pub async fn rang(&self) -> Result<()> {
        self.0.read_with(|fd| Ok(rustix::io::read(fd, &mut [0u8; 8])?)).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(words("notify-send  \"on battery\" now"), ["notify-send", "on battery", "now"]);
        assert_eq!(words(r#"say """hello""" a"b c"d"#), ["say", "\"hello\"", "ab cd"]);
        assert_eq!(words("  "), Vec::<String>::new());
    }

    #[test]
    fn ways_to_sleep() {
        assert_eq!([way(Sleep::Later, true, true), way(Sleep::Later, true, false), way(Sleep::Both, true, true), way(Sleep::Memory, true, true)], ["SuspendThenHibernate", "Suspend", "HybridSleep", "Suspend"]);
    }

    #[test]
    fn rounds() { assert_eq!([percent(Light::keyboard(1, 3)), percent(Light::screen(10_000, 0, 10_000)), percent(Light::default())], [33, 100, 0]); }

    #[test]
    fn one_command_after_the_other() {
        let file = std::env::temp_dir().join(format!("power-commands-{}", std::process::id()));
        let commands = super::commands();
        let start = std::time::Instant::now();
        for words in ["sleep .2; echo first", "echo second", "sleep 9", "echo third"] {
            commands.send(format!("sh -c \"{words} >> {}\"", file.display())).unwrap();
        }
        commands.send("/nowhere/at/all".into()).unwrap();
        let read = || fs::read_to_string(&file).unwrap_or_default();
        while read().lines().count() < 3 && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(read(), "first\nsecond\nthird\n");
        assert!(start.elapsed() < Duration::from_secs(3), "it waited for the long one");
        fs::remove_file(file).unwrap();
    }
}
