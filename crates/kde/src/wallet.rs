// SPDX-FileCopyrightText: 2002-2004 George Staikos <staikos@kde.org>
// SPDX-FileCopyrightText: 2008 Michael Leupold <lemma@confuego.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Passwords that the user wants to have remembered. KDE's service keeps them in an encrypted file.
use crate::config::Config;
use std::collections::BTreeMap;
use crate::service::{Place, ask};
use anyhow::{Context, Result, ensure};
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
    pub async fn open(bus: &Connection, program: &'static str) -> Result<Option<Self>> { Self::open_the(bus, "localWallet", program).await }

    /// People can have two, one of them for what is about networks.
    pub async fn open_for_networks(bus: &Connection, program: &'static str) -> Result<Option<Self>> { Self::open_the(bus, "networkWallet", program).await }

    async fn open_the(bus: &Connection, which: &str, program: &'static str) -> Result<Option<Self>> {
        if !Config::open("kwalletrc").get("Wallet", "Enabled", true) {
            return Ok(None);
        }
        let name: String = ask(bus, PLACE, which, &()).await?.body().deserialize()?;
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

    /// Several texts with names. Whoever writes them as JSON finds those of older programs, too.
    pub async fn pairs(&self, folder: &str, key: &str) -> Result<BTreeMap<String, String>> {
        const TEXT: i32 = 1;
        const PAIRS: i32 = 3;
        let what = &(self.handle, folder, key, self.program);
        Ok(match self.call::<i32>("entryType", what).await? {
            TEXT => serde_json::from_str(&self.call::<String>("readPassword", what).await?)?,
            PAIRS => pairs(&self.call::<Vec<u8>>("readMap", what).await?).context("not the way Qt writes pairs")?,
            _ => BTreeMap::new(),
        })
    }

    /// It may not be there.
    pub async fn remove(&self, folder: &str, key: &str) -> Result<()> { self.call::<i32>("removeEntry", &(self.handle, folder, key, self.program)).await.map(drop) }

    /// It stays open for other programs.
    pub async fn close(self) -> Result<()> { self.call::<i32>("close", &(self.handle, false, self.program)).await.map(|_| ()) }
}

fn number(rest: &mut &[u8]) -> Option<usize> {
    let (start, end) = rest.split_first_chunk::<4>()?;
    *rest = end;
    Some(u32::from_be_bytes(*start) as usize)
}

fn text(rest: &mut &[u8]) -> Option<String> {
    const NONE: usize = u32::MAX as usize;
    let len = number(rest)?;
    if len == NONE {
        return Some(String::new());
    }
    let (text, end) = rest.split_at_checked(len)?;
    *rest = end;
    Some(char::decode_utf16(text.as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b))).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect())
}

/// As a `QDataStream` has them
fn pairs(mut data: &[u8]) -> Option<BTreeMap<String, String>> {
    let count = number(&mut data)?;
    (0..count).map(|_| Some((text(&mut data)?, text(&mut data)?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_from_qt() {
        let data = b"\0\0\0\x02\0\0\0\x04\0a\0b\0\0\0\x04\0\xe4\x20\xac\0\0\0\x02\0c\xff\xff\xff\xff";
        assert_eq!(pairs(data).unwrap(), BTreeMap::from([("ab", "ä€"), ("c", "")].map(|(k, v)| (k.into(), v.into()))));
        assert_eq!(pairs(&data[..20]), None);
        assert_eq!(pairs(b""), None);
    }
}
