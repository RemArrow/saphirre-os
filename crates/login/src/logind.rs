// SPDX-FileCopyrightText: 2014-2015 Pier Luigi Fiorini <pierluigi.fiorini@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! What systemd knows about seats and sessions
use anyhow::Result;
use saphirre_kde::bus::{Properties, text, yes};
use saphirre_kde::login::LOGIN;
use saphirre_kde::service::ask;
use std::collections::BTreeMap;
use zbus::Connection;
use zbus::zvariant::OwnedObjectPath;

pub struct Session {
    pub id: String,
    pub user: String,
    pub seat: String,
    /// What opened it, by PAM's name
    pub service: String,
    pub state: String,
    pub terminal: Option<u32>,
}

async fn properties(bus: &Connection, service: &str, path: &str, interface: &str) -> Result<Properties> {
    Ok(ask(bus, [service, path, "org.freedesktop.DBus.Properties"], "GetAll", &interface).await?.body().deserialize()?)
}

fn terminal(more: &Properties) -> Option<u32> {
    let number = more.get("VTNr").and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0);
    number.or_else(|| text(more, "TTY").strip_prefix("tty")?.parse().ok().filter(|n| *n > 0))
}

/// All sessions. Those that end while we ask are not in it.
pub async fn sessions(bus: &Connection) -> Result<Vec<Session>> {
    let all: Vec<(String, u32, String, String, OwnedObjectPath)> = ask(bus, LOGIN, "ListSessions", &()).await?.body().deserialize()?;
    let mut sessions = Vec::new();
    for (id, _, user, seat, path) in all {
        if let Ok(more) = properties(bus, LOGIN[0], &path, "org.freedesktop.login1.Session").await {
            let terminal = terminal(&more);
            sessions.push(Session { id, user, seat, service: text(&more, "Service"), state: text(&more, "State"), terminal });
        }
    }
    Ok(sessions)
}

/// The seats with a screen, and whether they have terminals
pub async fn seats(bus: &Connection) -> Result<BTreeMap<String, bool>> {
    let all: Vec<(String, OwnedObjectPath)> = ask(bus, LOGIN, "ListSeats", &()).await?.body().deserialize()?;
    let mut seats = BTreeMap::new();
    for (name, path) in all {
        let more = properties(bus, LOGIN[0], &path, "org.freedesktop.login1.Seat").await?;
        if yes(&more, "CanGraphical") {
            seats.insert(name, yes(&more, "CanTTY"));
        }
    }
    Ok(seats)
}

pub async fn is_shutting_down(bus: &Connection) -> bool {
    let [service, path, interface] = LOGIN;
    properties(bus, service, path, interface).await.is_ok_and(|all| yes(&all, "PreparingForShutdown"))
}

/// Brings a session back to the screen, and opens its lock.
pub async fn go_back_to(bus: &Connection, session: &str) -> Result<()> {
    ask(bus, LOGIN, "UnlockSession", &session).await?;
    show(bus, session).await
}

pub async fn show(bus: &Connection, session: &str) -> Result<()> { Ok(ask(bus, LOGIN, "ActivateSession", &session).await.map(drop)?) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_without_a_tty_name() {
        let all = BTreeMap::from([("VTNr".into(), 4u32.into())]);
        assert_eq!(terminal(&all), Some(4));
        assert_eq!(terminal(&BTreeMap::from([("VTNr".into(), 0u32.into())])), None);
    }
}
