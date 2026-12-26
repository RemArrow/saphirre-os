// SPDX-FileCopyrightText: 2002-2004 George Staikos <staikos@kde.org>
// SPDX-FileCopyrightText: 2008 Michael Leupold <lemma@confuego.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Passwords that the user wants to have remembered. KDE's service keeps them in an encrypted file.
use crate::config::Config;
use crate::service::{Place, ask};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use zbus::Connection;
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Type};

const PLACE: Place = ["org.kde.kwalletd6", "/modules/kwalletd6", "org.kde.KWallet"];
const NETWORKS: &str = "networkWallet";
/// Who really keeps everything. KDE's wallets are collections there.
const SAFE: [&str; 2] = ["org.freedesktop.secrets", "/org/freedesktop/secrets"];

/// What we have open, by wallet and program. KDE's service remembers everybody who opens something until the user locks
/// it, even after `close`. So there's only one of each, and it stays.
static OPEN: Mutex<BTreeMap<(String, &str), i32>> = Mutex::new(BTreeMap::new());
/// Two questions for the same password would be one too many.
/// One for networks and one for everything else. Nobody has to wait for a question about the other one.
static OPENING: [async_lock::Mutex<()>; 2] = [const { async_lock::Mutex::new(()) }; 2];

fn known() -> MutexGuard<'static, BTreeMap<(String, &'static str), i32>> { OPEN.lock().unwrap_or_else(PoisonError::into_inner) }

/// The one that we have already. Nothing if somebody has locked it since then.
async fn opened(bus: &Connection, wallet: &str, program: &'static str) -> Result<Option<i32>> {
    let Some(handle) = known().get(&(wallet.to_owned(), program)).copied() else { return Ok(None) };
    let is_open: bool = ask(bus, PLACE, "isOpen", &handle).await?.body().deserialize()?;
    Ok(is_open.then_some(handle))
}

async fn name(bus: &Connection, which: &str) -> Result<String> {
    let name = match ask(bus, PLACE, which, &()).await {
        // There is no wallet yet. Whoever opens this one gets a new one.
        Err(zbus::Error::MethodError(..)) if which == NETWORKS => ask(bus, PLACE, "localWallet", &()).await,
        name => name,
    };
    Ok(name?.body().deserialize()?)
}

async fn begin(bus: &Connection, which: &str, program: &'static str) -> Result<i32> {
    let _turn = OPENING[usize::from(which == NETWORKS)].lock().await;
    let name = name(bus, which).await?;
    if let Some(handle) = opened(bus, &name, program).await? {
        return Ok(handle);
    }
    let handle = bus.call_method(Some(PLACE[0]), PLACE[1], Some(PLACE[2]), "open", &(&name, 0i64, program)).await?.body().deserialize()?;
    ensure!(handle >= 0, "the wallet stays closed");
    known().insert((name, program), handle);
    Ok(handle)
}

/// The user can switch wallets off.
pub fn is_on() -> bool { Config::open("kwalletrc").get("Wallet", "Enabled", true) }

/// Whether this surely isn't in the wallet for networks. Nobody has to unlock it for that.
pub async fn is_missing(bus: &Connection, folder: &str, key: &str) -> Result<bool> {
    Ok(!is_on() || ask(bus, PLACE, "keyDoesNotExist", &(name(bus, NETWORKS).await?, folder, key)).await?.body().deserialize()?)
}

/// Whether the wallet for networks opens without a question to the user
pub async fn is_ready_for_networks(bus: &Connection, program: &'static str) -> Result<bool> {
    if !is_on() {
        return Ok(false);
    }
    let name = name(bus, NETWORKS).await?;
    if opened(bus, &name, program).await?.is_some() {
        return Ok(true);
    }
    let [service, root] = SAFE;
    let get = async |path: &str, interface: &str, key: &str| -> Result<OwnedValue> { Ok(ask(bus, [service, path, "org.freedesktop.DBus.Properties"], "Get", &(interface, key)).await?.body().deserialize()?) };
    let all = get(root, "org.freedesktop.Secret.Service", "Collections").await?;
    for path in Vec::<OwnedObjectPath>::try_from(all)? {
        const ONE: &str = "org.freedesktop.Secret.Collection";
        if String::try_from(get(&path, ONE, "Label").await?).is_ok_and(|label| label == name) {
            return Ok(!bool::try_from(get(&path, ONE, "Locked").await?)?);
        }
    }
    Ok(false)
}

pub struct Wallet {
    bus: Connection,
    handle: i32,
    /// The user has to allow it for each program.
    program: &'static str,
}

impl Wallet {
    /// Waits for as long as the user needs to unlock it. Nothing if they have switched wallets off.
    pub async fn open(bus: &Connection, program: &'static str) -> Result<Option<Self>> { Self::open_the(bus, "localWallet", program).await }

    /// People can have two, one of them for what is about networks.
    pub async fn open_for_networks(bus: &Connection, program: &'static str) -> Result<Option<Self>> { Self::open_the(bus, NETWORKS, program).await }

    async fn open_the(bus: &Connection, which: &'static str, program: &'static str) -> Result<Option<Self>> {
        if !is_on() {
            return Ok(None);
        }
        let (sender, handle) = async_channel::bounded(1);
        let own = bus.clone();
        // It goes on without us. Otherwise it could be open at the end, and nobody would know that.
        bus.executor().spawn(async move { _ = sender.try_send(begin(&own, which, program).await) }, "opening the wallet").detach();
        Ok(Some(Self { bus: bus.clone(), handle: handle.recv().await??, program }))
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

    async fn ensure(&self, folder: &str) -> Result<()> {
        ensure!(self.has(folder).await? || self.call::<bool>("createFolder", &(self.handle, folder, self.program)).await?, "no new folder in the wallet");
        Ok(())
    }

    pub async fn write(&self, folder: &str, key: &str, password: &str) -> Result<()> {
        self.ensure(folder).await?;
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

    /// The way that KDE's programs do it
    pub async fn write_pairs(&self, folder: &str, key: &str, all: &BTreeMap<String, String>) -> Result<()> {
        self.ensure(folder).await?;
        ensure!(self.call::<i32>("writeMap", &(self.handle, folder, key, from_pairs(all), self.program)).await? == 0, "the wallet doesn't take the passwords");
        Ok(())
    }

    /// It may not be there.
    pub async fn remove(&self, folder: &str, key: &str) -> Result<()> {
        let what = &(self.handle, folder, key, self.program);
        if self.call::<bool>("hasEntry", what).await? {
            ensure!(self.call::<i32>("removeEntry", what).await? == 0, "the wallet doesn't forget the password");
        }
        Ok(())
    }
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
    let all = (0..count).map(|_| Some((text(&mut data)?, text(&mut data)?))).collect::<Option<_>>()?;
    data.is_empty().then_some(all)
}

fn from_pairs(all: &BTreeMap<String, String>) -> Vec<u8> {
    let size = |n: usize| u32::try_from(n).unwrap_or(0).to_be_bytes();
    let text = |t: &String| {
        let units: Vec<u8> = t.encode_utf16().flat_map(u16::to_be_bytes).collect();
        [&size(units.len())[..], &units].concat()
    };
    size(all.len()).into_iter().chain(all.iter().flat_map(|(k, v)| [text(k), text(v)].concat())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_for_qt() {
        let all = BTreeMap::from([("login", "ä€"), ("password", ""), ("x", "🦀")].map(|(k, v)| (k.into(), v.into())));
        assert_eq!(pairs(&from_pairs(&all)), Some(all));
        assert_eq!(from_pairs(&BTreeMap::new()), [0; 4]);
    }

    #[test]
    fn pairs_from_qt() {
        let data = b"\0\0\0\x02\0\0\0\x04\0a\0b\0\0\0\x04\0\xe4\x20\xac\0\0\0\x02\0c\xff\xff\xff\xff";
        assert_eq!(pairs(data).unwrap(), BTreeMap::from([("ab", "ä€"), ("c", "")].map(|(k, v)| (k.into(), v.into()))));
        assert_eq!(pairs(&data[..20]), None);
        assert_eq!(pairs(b""), None);
    }
}
