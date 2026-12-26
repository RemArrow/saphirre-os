// SPDX-FileCopyrightText: 2002-2004 George Staikos <staikos@kde.org>
// SPDX-FileCopyrightText: 2008 Michael Leupold <lemma@confuego.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Passwords that the user wants to have remembered. KDE's service keeps them in an encrypted file.
use crate::config::Config;
use crate::service::{Place, ask};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use zbus::Connection;
use zbus::zvariant::{DynamicType, Type};

const PLACE: Place = ["org.kde.kwalletd6", "/modules/kwalletd6", "org.kde.KWallet"];

pub struct Wallet {
    bus: Connection,
    handle: i32,
    /// The user has to allow it for each program.
    program: &'static str,
}

impl Wallet {
    /// Waits for as long as the user needs to unlock it. Nothing if they don't want to, or don't have one.
    pub async fn open(bus: &Connection, program: &'static str) -> Result<Option<Self>> {
        if !Config::open("kwalletrc").get("Wallet", "Enabled", true) {
            return Ok(None);
        }
        let name: String = ask(bus, PLACE, "localWallet", &()).await?.body().deserialize()?;
        let handle = bus.call_method(Some(PLACE[0]), PLACE[1], Some(PLACE[2]), "open", &(name, 0i64, program)).await?.body().deserialize()?;
        Ok((handle >= 0).then(|| Self { bus: bus.clone(), handle, program }))
    }

    async fn call<T: Type + for<'a> Deserialize<'a>>(&self, method: &str, what: &(impl Serialize + DynamicType)) -> Result<T> {
        Ok(ask(&self.bus, PLACE, method, what).await?.body().deserialize()?)
    }

    async fn has(&self, folder: &str) -> Result<bool> { self.call("hasFolder", &(self.handle, folder, self.program)).await }

    /// Nothing if there is no such folder. In one without this key, it's empty.
    pub async fn read(&self, folder: &str, key: &str) -> Result<Option<String>> {
        if !self.has(folder).await? {
            return Ok(None);
        }
        self.call("readPassword", &(self.handle, folder, key, self.program)).await.map(Some)
    }

    pub async fn write(&self, folder: &str, key: &str, password: &str) -> Result<()> {
        if !self.has(folder).await? {
            ensure!(self.call::<bool>("createFolder", &(self.handle, folder, self.program)).await?, "no new folder in the wallet");
        }
        ensure!(self.call::<i32>("writePassword", &(self.handle, folder, key, password, self.program)).await? == 0, "the wallet doesn't take the password");
        Ok(())
    }

    /// It stays open for other programs.
    pub async fn close(self) -> Result<()> { self.call::<i32>("close", &(self.handle, false, self.program)).await.map(|_| ()) }
}
