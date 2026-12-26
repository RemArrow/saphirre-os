// SPDX-FileCopyrightText: 2014-2015 Pier Luigi Fiorini <pierluigi.fiorini@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! What systemd knows about seats and sessions
use anyhow::Result;
use saphirre_kde::bus::{properties, text, yes};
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

/// All sessions. Those that end while we ask are not in it.
pub async fn sessions(bus: &Connection) -> Result<Vec<Session>> {
    let all: Vec<(String, u32, String, String, OwnedObjectPath)> = ask(bus, LOGIN, "ListSessions", &()).await?.body().deserialize()?;
    let mut sessions = Vec::new();
    for (id, _, user, seat, path) in all {
        if let Ok(more) = properties(bus, LOGIN[0], &path, "org.freedesktop.login1.Session").await {
            let terminal = text(&more, "TTY").strip_prefix("tty").and_then(|n| n.parse().ok());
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
        if let Ok(more) = properties(bus, LOGIN[0], &path, "org.freedesktop.login1.Seat").await
            && yes(&more, "CanGraphical")
        {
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
