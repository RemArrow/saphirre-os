// SPDX-FileCopyrightText: 2011 Lamarque Souza <lamarque@kde.org>
// SPDX-FileCopyrightText: 2013 Lukas Tinkl <ltinkl@redhat.com>
// SPDX-FileCopyrightText: 2013-2014 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2015 David Rosca <nowrep@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (LGPL-2.1-only OR LGPL-3.0-only) AND GPL-3.0-or-later

//! Connections through a phone, over Bluetooth.
use crate::networks::NETWORKS;
use crate::passwords::Settings;
use crate::secrets::Turn;
use anyhow::{Result, ensure};
use saphirre_kde::ask::{Ask, Field, Window};
use saphirre_kde::bus::{self, Objects};
use saphirre_kde::service::{self, Place};
use saphirre_kde::text::Texts;
use std::collections::BTreeMap;
use std::fs;
use zbus::Connection;
use zbus::zvariant::Value;

const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ALL: Place = [NETWORKS, "/org/freedesktop/NetworkManager/Settings", "org.freedesktop.NetworkManager.Settings"];
/// The computer is a part of the phone's network, or dials with it.
const NETWORK: &str = "nap";
const MODEM: &str = "dun";

fn address(text: &str) -> Option<Vec<u8>> { text.split(':').map(|b| u8::from_str_radix(b, 16).ok()).collect::<Option<Vec<_>>>().filter(|a| a.len() == 6) }

/// What NetworkManager calls it
fn kind(service: &str) -> Option<&'static str> {
    match service {
        NETWORK => Some("panu"),
        MODEM => Some("dun"),
        _ => None,
    }
}

/// `known` are all objects of NetworkManager.
pub async fn is_there(system: &Connection, known: &Objects, phone: &str, service: &str) -> bool {
    let (Some(address), Some(kind)) = (address(phone), kind(service)) else { return false };
    for path in known.iter().filter(|(_, o)| o.contains_key(CONNECTION)).map(|(path, _)| path) {
        let Ok(reply) = service::ask(system, [NETWORKS, path, CONNECTION], "GetSettings", &()).await else { continue };
        let all: Settings = reply.body().deserialize().unwrap_or_default();
        if all.get("bluetooth").is_some_and(|b| bus::text(b, "type") == kind && bus::list::<u8>(b, "bdaddr") == address) {
            return true;
        }
    }
    false
}

pub async fn add(system: &Connection, turn: &Turn, phone: &str, service: &str, name: &str) -> Result<()> {
    let (Some(address), Some(kind)) = (address(phone), kind(service)) else { return Ok(()) };
    let uuid = fs::read_to_string("/proc/sys/kernel/random/uuid")?;
    let mut all = BTreeMap::from([
        ("connection", BTreeMap::from([("id", Value::from(name)), ("uuid", uuid.trim().into()), ("type", "bluetooth".into())])),
        ("bluetooth", BTreeMap::from([("bdaddr", address.into()), ("type", kind.into())])),
    ]);
    if service == MODEM {
        let texts = Texts::load("plasmanetworkmanagement-libs");
        let field = |label: &str, pattern: &str| Field { label: texts.get("", label), pattern: pattern.into(), ..Field::default() };
        // Few providers want a name and a password.
        let fields = vec![Field { open: true, ..field("APN:", "[A-Za-z0-9._-]{1,64}") }, Field { open: true, ..field("Username:", "") }, field("Password:", "")];
        let ask = Ask {
            title: texts.get("Mobile Connection Wizard", "New Mobile Broadband Connection"),
            text: name.into(),
            icon: "smartphone".into(),
            fields,
            ..Ask::default()
        };
        let _turn = turn.lock().await;
        let Some(reply) = Window::open(&ask, None).await?.reply().await else { return Ok(()) };
        ensure!(!reply.text().is_empty(), "no access point");
        let words = ["apn", "username", "password"].into_iter().zip(reply.texts).filter(|(_, text)| !text.is_empty());
        all.insert("gsm", words.map(|(key, text)| (key, text.into())).collect());
    }
    service::ask(system, ALL, "AddConnection", &all).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(address("00:1A:7d:DA:71:13").unwrap(), [0, 0x1a, 0x7d, 0xda, 0x71, 0x13]);
        assert!(["", "00:1A:7d:DA:71", "00:1A:7d:DA:71:1G", "00:1A:7d:DA:71:13:01"].iter().all(|a| address(a).is_none()));
    }
}
