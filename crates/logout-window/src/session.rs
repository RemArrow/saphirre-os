// SPDX-FileCopyrightText: 2019 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What this computer can do now, and doing it
use anyhow::{Context, Result};
use saphirre_kde::login::{LOGIN, is_possible, may_log_out};
use saphirre_kde::service::Place;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::thread;
use zbus::blocking::Connection;
use zbus::zvariant::OwnedValue;

const SHUTDOWN: Place = ["org.kde.Shutdown", "/Shutdown", "org.kde.Shutdown"];
const LOCK: Place = ["org.freedesktop.ScreenSaver", "/ScreenSaver", "org.freedesktop.ScreenSaver"];

/// What the question is about, with KDE's numbers
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    All = -1,
    LogOut = 0,
    Restart = 1,
    PowerOff = 2,
}

/// A program that wants to finish something first
#[derive(Clone, Debug, PartialEq)]
struct Blocker {
    who: String,
    why: String,
}

fn ask<T: zbus::export::serde::de::DeserializeOwned + zbus::zvariant::Type>(bus: &Connection, [service, path, interface]: Place, method: &str) -> Result<T> {
    Ok(bus.call_method(Some(service), path, Some(interface), method, &())?.body().deserialize()?)
}

/// Those that don't let the computer shut down. Others only want to know, or are about buttons and the lid.
fn blockers(all: Vec<(String, String, String, String, u32, u32)>) -> Vec<Blocker> {
    all.into_iter().filter(|(what, _, _, mode, ..)| mode == "block" && what.split(':').any(|w| w == "shutdown")).map(|(_, who, why, ..)| Blocker { who, why }).collect()
}

fn describe(all: &[Blocker]) -> String {
    let one = |b: &Blocker| if b.why.is_empty() { b.who.clone() } else { format!("{}: {}", b.who, b.why) };
    match all {
        [] => String::new(),
        [only] => format!("The computer can't shut down yet. {}", one(only)),
        all => format!("The computer can't shut down yet.\n{}", all.iter().map(one).collect::<Vec<_>>().join("\n")),
    }
}

/// The boot loader's name for what starts next
fn entry(id: &str) -> Option<String> {
    let output = Command::new("bootctl").args(["list", "--json=short"]).output().ok().filter(|o| o.status.success())?;
    title(&output.stdout, id)
}

fn title(list: &[u8], id: &str) -> Option<String> {
    let all: Vec<Value> = serde_json::from_slice(list).ok()?;
    all.iter().find(|e| e["id"] == id)?["showTitle"].as_str().map(str::to_owned)
}

/// Everything that themes ask about, by the names that they use.
pub fn facts(kind: Kind) -> Value {
    let system = Connection::system().inspect_err(|e| eprintln!("nobody knows what this computer can do: {e}")).ok();
    // Each of these asks for permissions, so all at once.
    let (possible, blocked, login) = thread::scope(|s| {
        let possible = ["CanPowerOff", "CanSuspend", "CanHibernate"].map(|method| {
            let system = &system;
            s.spawn(move || system.as_ref().and_then(|bus| ask::<String>(bus, LOGIN, method).ok()).is_some_and(|a| is_possible(&a)))
        });
        let blocked = s.spawn(|| system.as_ref().and_then(|bus| ask(bus, LOGIN, "ListInhibitors").ok()).map(blockers).unwrap_or_default());
        let login = s.spawn(|| {
            let bus = system.as_ref()?;
            let reply = bus.call_method(Some(LOGIN[0]), LOGIN[1], Some("org.freedesktop.DBus.Properties"), "GetAll", &LOGIN[2]).ok()?;
            reply.body().deserialize::<HashMap<String, OwnedValue>>().ok()
        });
        (possible.map(|t| t.join().unwrap_or_default()), blocked.join().unwrap_or_default(), login.join().ok().flatten().unwrap_or_default())
    });
    let [off, sleep, hibernate] = possible;
    let may = may_log_out();
    let id = login.get("RebootToBootLoaderEntry").and_then(|v| String::try_from(v.try_clone().ok()?).ok()).unwrap_or_default();
    let is_firmware = id.contains("reboot-to-firmware-setup");
    let name = if id.is_empty() || is_firmware { None } else { entry(&id) };
    json!({
        "sdtype": kind as i32,
        "ShutdownType": { "ShutdownTypeDefault": -1, "ShutdownTypeNone": 0, "ShutdownTypeReboot": 1, "ShutdownTypeHalt": 2, "ShutdownTypeLogout": 3 },
        "maysd": may && off,
        "canLogout": may,
        "spdMethods": { "StandbyState": sleep, "SuspendState": sleep, "HibernateState": hibernate },
        "isUefi": Path::new("/sys/firmware/efi").is_dir(),
        "rebootToFirmwareSetup": is_firmware || matches!(login.get("RebootToFirmwareSetup").map(|v| &**v), Some(zbus::zvariant::Value::Bool(true))),
        "rebootToBootLoaderMenu": matches!(login.get("RebootToBootLoaderMenu").map(|v| &**v), Some(zbus::zvariant::Value::U64(n)) if *n != u64::MAX),
        "rebootToBootLoaderEntry": name.unwrap_or_default(),
        "shutdownInhibitors": blocked.iter().map(|b| json!({ "who": b.who, "why": b.why })).collect::<Vec<_>>(),
        "shutdownInhibitorsText": describe(&blocked),
        // Updates are never installed while the computer shuts down.
        "softwareUpdatePending": false,
        // From KDE 4. Some themes may still look at these.
        "bootManager": "None",
        "choose": false,
        "rebootOptions": { "options": [], "default": 0 },
    })
}

pub fn fulfil(bus: &Connection, wish: &str) -> Result<()> {
    let tell = |bus: &Connection, [service, path, interface]: Place, method: &str| bus.call_method(Some(service), path, Some(interface), method, &()).map(drop);
    let allows = |method: &str| anyhow::Ok(is_possible(&ask::<String>(&Connection::system()?, LOGIN, method)?));
    let sleep = |method: &str| Connection::system()?.call_method(Some(LOGIN[0]), LOGIN[1], Some(LOGIN[2]), method, &true).map(drop);
    // The question may have changed since it was asked, and buttons that nobody can see still react to keys in some themes.
    let is_allowed = match wish {
        "logoutAndShutdown" => may_log_out() && allows("CanPowerOff")?,
        "logoutAndReboot" => may_log_out() && allows("CanReboot")?,
        "logout" => may_log_out(),
        "suspend" => allows("CanSuspend")?,
        "hibernate" => allows("CanHibernate")?,
        _ => true,
    };
    if !is_allowed {
        eprintln!("{wish} isn't allowed");
        return Ok(());
    }
    match wish {
        "logout" | "logoutAndReboot" | "logoutAndShutdown" => tell(bus, SHUTDOWN, wish),
        "lock" => tell(bus, LOCK, "Lock"),
        "suspend" => sleep("Suspend"),
        "hibernate" => sleep("Hibernate"),
        _ => return Ok(()),
    }
    .with_context(|| format!("{wish} doesn't work"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocker(who: &str, why: &str) -> Blocker { Blocker { who: who.into(), why: why.into() } }

    #[test]
    fn who_blocks() {
        let one = |what: &str, who: &str, mode: &str| (what.to_owned(), who.to_owned(), "busy".to_owned(), mode.to_owned(), 1000, 1);
        let all = vec![
            one("shutdown", "an update", "block"),
            one("sleep:shutdown:idle", "a backup", "block"),
            one("sleep", "music", "block"),
            one("shutdown:sleep", "a messenger", "delay"),
            one("handle-power-key:handle-lid-switch", "the desktop", "block"),
            one("shutdown", "somebody", "block-weak"),
        ];
        assert_eq!(blockers(all), [blocker("an update", "busy"), blocker("a backup", "busy")]);
    }

    #[test]
    fn words() {
        assert_eq!(describe(&[]), "");
        assert_eq!(describe(&[blocker("Updates", "Installing")]), "The computer can't shut down yet. Updates: Installing");
        assert_eq!(describe(&[blocker("a", ""), blocker("b", "c")]), "The computer can't shut down yet.\na\nb: c");
    }

    #[test]
    fn boot_entries() {
        let list = br#"[{"id":"arch.conf","showTitle":"Arch Linux"},{"id":"other","title":"x"}]"#;
        assert_eq!(title(list, "arch.conf").as_deref(), Some("Arch Linux"));
        assert_eq!(title(list, "other"), None);
        assert_eq!(title(b"nothing", "other"), None);
    }
}
