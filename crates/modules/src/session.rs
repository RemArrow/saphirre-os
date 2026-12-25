// SPDX-FileCopyrightText: 2018, 2023 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! The keys to log out, shut down and restart.
use anyhow::{Result, bail};
use futures_lite::{StreamExt, stream};
use saphirre_kde::config::Config;
use saphirre_kde::keys::{self, Action};
use saphirre_kde::service::{self, Place};
use saphirre_kde::text::Texts;
use zbus::Connection;

/// KDE's session server had these keys once, and people's own choices are still under its name.
const COMPONENT: &str = "ksmserver";
const SCREEN: Place = ["org.kde.LogoutPrompt", "/LogoutPrompt", "org.kde.LogoutPrompt"];
const SHUTDOWN: Place = ["org.kde.Shutdown", "/Shutdown", "org.kde.Shutdown"];
const LOCK: Place = ["org.freedesktop.ScreenSaver", "/ScreenSaver", "org.freedesktop.ScreenSaver"];
const LOGIN: Place = ["org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager"];
/// In Qt's numbers.
const CTRL_ALT_DELETE: i32 = 0x0c00_0000 | 0x0100_0007;

struct Key {
    id: &'static str,
    context: &'static str,
    name: &'static str,
    key: i32,
    /// What it calls, and what the login service has to allow for it.
    call: (Place<'static>, &'static str),
    needs: Option<&'static str>,
}

const fn key(id: &'static str, name: &'static str, place: Place<'static>, method: &'static str, needs: Option<&'static str>) -> Key { Key { id, context: "", name, key: 0, call: (place, method), needs } }

const KEYS: [Key; 7] = [
    Key { id: "Log Out", context: "@action", name: "Show Logout Screen", key: CTRL_ALT_DELETE, call: (SCREEN, "promptAll"), needs: None },
    key("LogOut", "Log Out", SCREEN, "promptLogout", None),
    key("Shut Down", "Shut Down", SCREEN, "promptShutDown", Some("CanPowerOff")),
    key("Reboot", "Reboot", SCREEN, "promptReboot", Some("CanReboot")),
    key("Log Out Without Confirmation", "Log Out Without Confirmation", SHUTDOWN, "logout", None),
    key("Halt Without Confirmation", "Shut Down Without Confirmation", SHUTDOWN, "logoutAndShutdown", Some("CanPowerOff")),
    key("Reboot Without Confirmation", "Reboot Without Confirmation", SHUTDOWN, "logoutAndReboot", Some("CanReboot")),
];

/// Whoever looks after the computer can forbid it.
fn may_log_out() -> bool {
    let config = Config::open("kdeglobals");
    ["action/logout", "logout"].iter().all(|k| config.get("KDE Action Restrictions", k, true))
}

async fn login_allows(what: &str) -> Result<bool> {
    let system = service::system().await?;
    let reply = service::drive(&system, service::ask(&system, LOGIN, what, &())).await?;
    let answer: String = reply.body().deserialize()?;
    // Somebody may still have to give a password, or to close a program that has something against it.
    Ok(matches!(&*answer, "yes" | "challenge" | "inhibited" | "inhibited-blocked" | "challenge-inhibitor-blocked"))
}

async fn press(bus: &Connection, key: &Key) -> Result<()> {
    let (place, method) = key.call;
    let allowed = if method == "promptAll" {
        // Not over the lock screen, and not if nobody knows whether it is there.
        let locked = service::ask(bus, LOCK, "GetActive", &()).await.ok().and_then(|r| r.body().deserialize().ok());
        !locked.unwrap_or(true)
    } else {
        may_log_out() && match key.needs {
            Some(what) => login_allows(what).await?,
            None => true,
        }
    };
    if allowed {
        service::tell(bus, place, method, &()).await?;
    }
    Ok(())
}

async fn register(bus: &Connection, first_time: bool) {
    let texts = Texts::load("session-shortcuts-kded");
    for key in &KEYS {
        let action: Action = [COMPONENT.into(), key.id.into(), texts.get("", "Session Management"), texts.get(key.context, key.name)];
        if let Err(e) = keys::register(bus, &action, &[key.key], first_time).await {
            return eprintln!("no keys to log out: {e}");
        }
    }
}

pub async fn run(bus: Connection) -> Result<()> {
    let pressed = keys::pressed(&bus, COMPONENT).await?;
    let forgotten = keys::forgotten(&bus).await?;
    // Holding them down changes nothing.
    let mut news = std::pin::pin!(stream::or(pressed.filter_map(|(key, held)| (!held).then_some(Some(key))), forgotten.map(|()| None)));
    register(&bus, true).await;
    while let Some(key) = news.next().await {
        let Some(id) = key else {
            register(&bus, false).await;
            continue;
        };
        if let Some(key) = KEYS.iter().find(|k| k.id == id) && let Err(e) = press(&bus, key).await {
            eprintln!("{id}: {e:#}");
        }
    }
    bail!("the bus is gone")
}
