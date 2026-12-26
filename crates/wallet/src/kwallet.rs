// SPDX-FileCopyrightText: 2002-2004 George Staikos <staikos@kde.org>
// SPDX-FileCopyrightText: 2008 Michael Leupold <lemma@confuego.org>
// SPDX-FileCopyrightText: 2024 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What KDE's own programs keep their passwords with. They have folders in wallets, and entries in those. Everybody who
//! opens a wallet gets a number for it (a handle).
use crate::file::{DATA, Entry, PAIRS, PASSWORD};
use crate::house::{self, Home, House, locked};
use crate::notes::About;
use crate::safe::{self, FOLDER, KIND, NAME, News, SCHEMA, Wallet};
use anyhow::Result;
use async_trait::async_trait;
use saphirre_kde::base64;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;
use zbus::message::Header;
use zbus::names::{InterfaceName, MemberName, OwnedUniqueName};
use zbus::object_server::{DispatchResult2, Interface, ResponseDispatchNotifier, SignalEmitter};
use zbus::zvariant::{DynamicType, OwnedValue, Value};
use zbus::{Connection, Message, ObjectServer, fdo, interface};

/// Older programs still use the first one.
pub const PATHS: [&str; 2] = ["/modules/kwalletd5", "/modules/kwalletd6"];
const INTERFACE: &str = "org.kde.KWallet";
/// Scripts use numbers after the program that has got them is gone. So many stay for each name.
const OLD: usize = 8;
/// Some programs open one for each password and never close any. After so many they get the last one again.
const ENOUGH: usize = 100;
const MOST: usize = 5000;

struct Handle {
    app: String,
    wallet: String,
    /// As long as it is there
    owner: Option<OwnedUniqueName>,
    /// The program wants us to forget it when it ends.
    is_bound: bool,
    age: u64,
}

/// Who has opened what
#[derive(Default)]
pub struct Users {
    handles: BTreeMap<i32, Handle>,
    /// Empty ones, by wallet. They are only in the file once there's something in them.
    folders: BTreeMap<String, BTreeSet<String>>,
    last: u64,
    requests: i32,
}

impl Users {
    fn add(&mut self, app: &str, wallet: &str, owner: Option<OwnedUniqueName>, is_bound: bool) -> Option<i32> {
        let is_same = |h: &&Handle| h.app == app && h.wallet == wallet && h.owner == owner && h.is_bound == is_bound;
        if self.handles.values().filter(is_same).count() >= ENOUGH {
            return self.handles.iter().filter(|(_, h)| is_same(h)).max_by_key(|(_, h)| h.age).map(|(n, _)| *n);
        }
        if self.handles.len() >= MOST {
            return None;
        }
        let mut handle = 0;
        while handle <= 0 || self.handles.contains_key(&handle) {
            let mut bytes = [0; 4];
            getrandom::fill(&mut bytes).ok()?;
            handle = i32::from_ne_bytes(bytes) & i32::MAX;
        }
        self.last += 1;
        self.handles.insert(handle, Handle { app: app.into(), wallet: wallet.into(), owner, is_bound, age: self.last });
        Some(handle)
    }

    fn wallet(&self, handle: i32, app: &str) -> Option<&str> { self.handles.get(&handle).filter(|h| h.app == app).map(|h| &*h.wallet) }

    fn apps(&self, wallet: &str) -> BTreeSet<String> { self.handles.values().filter(|h| h.wallet == wallet).map(|h| h.app.clone()).collect() }

    fn take(&mut self, which: impl Fn(&i32, &Handle) -> bool) -> Vec<i32> { self.handles.extract_if(.., |n, h| which(n, h)).map(|(n, _)| n).collect() }

    pub fn rename(&mut self, old: &str, new: &str) {
        self.handles.values_mut().filter(|h| h.wallet == old).for_each(|h| h.wallet = new.into());
        if let Some(folders) = self.folders.remove(old) {
            self.folders.insert(new.into(), folders);
        }
    }

    /// This program has ended.
    pub fn left(&mut self, who: &OwnedUniqueName) {
        self.take(|_, h| h.is_bound && h.owner.as_ref() == Some(who));
        let mut old = BTreeMap::<_, Vec<_>>::new();
        for (number, handle) in &mut self.handles {
            if handle.owner.as_ref() == Some(who) {
                handle.owner = None;
            }
            if handle.owner.is_none() {
                old.entry((handle.app.clone(), handle.wallet.clone())).or_default().push((handle.age, *number));
            }
        }
        for mut all in old.into_values() {
            all.sort_unstable();
            for (_, number) in &all[..all.len().saturating_sub(OLD)] {
                self.handles.remove(number);
            }
        }
    }
}

async fn emit(home: &House, name: &str, what: &(impl serde::Serialize + DynamicType)) {
    for path in PATHS {
        if let Err(e) = home.bus.emit_signal(None::<&str>, path, INTERFACE, name, what).await {
            eprintln!("nobody hears {name}: {e}");
        }
    }
}

/// These numbers don't count any more.
async fn closed(home: &House, wallet: &str, handles: &[i32], apps: &BTreeSet<String>) {
    for handle in handles {
        emit(home, "walletClosed", handle).await;
        emit(home, "walletClosedId", handle).await;
    }
    let left = locked(&home.users).apps(wallet);
    for app in apps.difference(&left) {
        emit(home, "applicationDisconnected", &(wallet, app)).await;
    }
}

pub async fn tell(home: &Home, news: &[News]) -> Result<()> {
    let name = |path: &str| home.safe().all.get(path).map(|w| w.name.clone());
    // All entries are news when a wallet has just been opened. Nobody has asked for them.
    let is_new = |path: &str| news.iter().any(|n| matches!(n, News::Open(p) if p == path));
    let (mut folder_lists, mut folders, mut entries) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut lists = false;
    for one in news {
        match one {
            News::Wallet(path) => {
                lists = true;
                if let Some(name) = name(path) {
                    emit(home, "walletCreated", &name).await;
                }
            }
            News::NoWallet(_, name) => {
                lists = true;
                let (handles, apps) = {
                    let mut users = locked(&home.users);
                    users.folders.remove(name);
                    let apps = users.apps(name);
                    (users.take(|_, h| h.wallet == *name), apps)
                };
                closed(home, name, &handles, &apps).await;
                emit(home, "walletDeleted", name).await;
            }
            News::Open(path) => if let Some(name) = name(path) {
                emit(home, "walletOpened", &name).await;
            },
            News::Locked(path) => if let Some(name) = name(path) {
                let (handles, apps) = {
                    let mut users = locked(&home.users);
                    let apps = users.apps(&name);
                    (users.take(|_, h| h.wallet == name), apps)
                };
                emit(home, "walletClosed", &name).await;
                closed(home, &name, &handles, &apps).await;
                if !home.safe().all.values().any(|w| w.open.is_some()) {
                    emit(home, "allWalletsClosed", &()).await;
                }
            },
            News::Entry(path, _, Some((folder, _)), other) | News::NoEntry(path, _, Some((folder, _)), other) if !is_new(path) => {
                if *other {
                    folder_lists.insert(path);
                }
                folders.insert((path, folder));
            }
            News::Changed(path, _, Some((folder, entry))) if !is_new(path) => _ = entries.insert((path, folder, entry)),
            _ => {}
        }
    }
    for path in folder_lists {
        if let Some(name) = name(path) {
            emit(home, "folderListUpdated", &name).await;
        }
    }
    for (path, folder) in folders {
        if let Some(name) = name(path) {
            emit(home, "folderUpdated", &(name, folder)).await;
        }
    }
    for (path, folder, entry) in entries {
        if let Some(name) = name(path) {
            emit(home, "entryUpdated", &(name, folder, entry)).await;
        }
    }
    if lists {
        emit(home, "walletListDirty", &()).await;
    }
    Ok(())
}

/// What a program has put there, in KDE's numbers
fn kind(wallet: &Wallet, number: u32) -> i32 {
    let Ok(place) = wallet.place(number) else { return 0 };
    match wallet.notes.one(place, KIND) {
        Some("map") => PAIRS,
        Some("base64" | "binary") => DATA,
        _ => PASSWORD,
    }
}

fn text(entry: &Entry) -> String {
    let bytes = safe::from_entry(entry);
    str::from_utf8(&bytes).map(Into::into).unwrap_or_default()
}

/// Bytes are kept as a text, the way that KDE's does it.
fn data(wallet: &mut Wallet, number: u32) -> Option<Vec<u8>> {
    let is_text = wallet.place(number).is_ok_and(|p| wallet.notes.one(p, KIND) == Some("base64"));
    let entry = wallet.read(number).ok()?;
    Some(if is_text { base64::decode(&text(entry)) } else { safe::from_entry(entry).to_vec() })
}

fn pairs(wallet: &mut Wallet, number: u32) -> Option<BTreeMap<String, String>> {
    let entry = wallet.read(number).ok()?;
    entry.as_pairs().or_else(|| serde_json::from_str(&text(entry)).ok())
}

/// In the form that programs expect for its type
fn bytes(wallet: &mut Wallet, number: u32) -> Option<Vec<u8>> {
    match kind(wallet, number) {
        DATA => data(wallet, number),
        PAIRS => Some(Entry::pairs(&pairs(wallet, number).unwrap_or_default()).value.to_vec()),
        _ => Some(text(wallet.read(number).ok()?).into_bytes()),
    }
}

type Values = HashMap<String, Value<'static>>;

fn pair_values(wallet: &mut Wallet, number: u32) -> Values { pairs(wallet, number).unwrap_or_default().into_iter().map(|(k, v)| (k, v.into())).collect() }

struct Api(Home);

impl Api {
    /// Something about a wallet that this program has opened
    fn with<T>(&self, handle: i32, app: &str, what: impl FnOnce(&str, &mut Wallet) -> T) -> Option<T> {
        let name = locked(&self.0.users).wallet(handle, app)?.to_owned();
        let mut safe = self.0.safe();
        let path = safe.path(&name)?.to_owned();
        let wallet = safe.all.get_mut(&path).filter(|w| w.open.is_some())?;
        Some(what(&path, wallet))
    }

    /// Browsers that hear about an empty password make a new one, and then nobody can read what the old one was for. KDE's says
    /// that about a wallet that has been closed since then.
    fn check(&self, handle: i32, app: &str) -> fdo::Result<()> { self.with(handle, app, |_, _| ()).ok_or_else(|| fdo::Error::Failed("this wallet isn't open".into())) }

    /// Something about one entry
    fn entry<T>(&self, handle: i32, folder: &str, key: &str, app: &str, what: impl FnOnce(&mut Wallet, u32) -> T) -> Option<T> {
        self.with(handle, app, |_, wallet| {
            let number = *wallet.all_called(folder, key).first()?;
            Some(what(wallet, number))
        })?
    }

    /// All in a folder that have something for this
    fn all(&self, handle: i32, folder: &str, app: &str, what: impl Fn(&mut Wallet, u32) -> Option<Value<'static>>) -> Values {
        self.with(handle, app, |_, wallet| {
            let names: Vec<String> = wallet.names(folder).into_iter().map(Into::into).collect();
            names.into_iter().filter_map(|name| Some((name.clone(), what(wallet, *wallet.all_called(folder, &name).first()?)?))).collect()
        }).unwrap_or_default()
    }

    async fn put(&self, handle: i32, folder: &str, key: &str, kind: &str, entry: Entry, app: &str) -> i32 {
        let done = self.with(handle, app, |path, wallet| {
            let mut about = About::from([(FOLDER, folder), (NAME, key), (KIND, kind), (SCHEMA, "org.qt.keychain")].map(|(k, v)| (k.into(), v.into())));
            // KDE's leaves those of another type.
            let mut same = wallet.all_called(folder, key).into_iter();
            let first = same.next();
            if let Some(number) = first.filter(|n| !wallet.is_kdes(*n)) {
                // Its own program still has to find it.
                about = wallet.notes.about(wallet.place(number)?);
                about.insert(KIND.into(), kind.into());
            }
            let mut news = vec![wallet.put(path, first, &format!("{folder}/{key}"), Some("text/plain"), &about, entry)?.1];
            for other in same {
                news.push(wallet.remove(path, other)?);
            }
            anyhow::Ok(news)
        });
        match done {
            Some(Ok(news)) => {
                self.0.tell(news).await;
                0
            }
            Some(Err(e)) => {
                eprintln!("{app} can't keep something: {e:#}");
                -1
            }
            None => -1,
        }
    }

    async fn put_bytes(&self, handle: i32, folder: &str, key: &str, value: &[u8], kind: i32, app: &str) -> i32 {
        let (name, entry) = match kind {
            PASSWORD => ("plaintext", Entry::password(&String::from_utf8_lossy(value))),
            DATA => ("base64", Entry::password(&base64::encode(value))),
            PAIRS => match crate::file::pairs(value) {
                Some(pairs) => ("map", Entry::pairs(&pairs)),
                None => return -1,
            },
            _ => return -1,
        };
        self.put(handle, folder, key, name, entry, app).await
    }

    async fn open_for(home: &Home, wallet: &str, app: &str, owner: Option<OwnedUniqueName>, is_bound: bool) -> i32 {
        if !home.open(wallet).await {
            return -1;
        }
        let handle = locked(&home.users).add(app, wallet, owner.clone(), is_bound);
        if let Some(owner) = owner {
            home.look_after(owner);
        }
        handle.unwrap_or(-1)
    }

    /// Only for this number, or for a program. The wallet stays open.
    async fn forget(&self, wallet: &str, which: impl Fn(&i32, &Handle) -> bool) -> bool {
        let (handles, apps) = {
            let mut users = locked(&self.0.users);
            let apps = users.apps(wallet);
            (users.take(|n, h| h.wallet == wallet && which(n, h)), apps)
        };
        closed(&self.0, wallet, &handles, &apps).await;
        !handles.is_empty()
    }

    async fn lock(&self, wallet: &str) -> i32 {
        match self.0.lock(wallet).await {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{wallet} stays open: {e:#}");
                -1
            }
        }
    }
}

fn owner(header: &Header<'_>) -> Option<OwnedUniqueName> { Some(header.sender()?.to_owned().into()) }

/// The names begin with a capital here, and some have another one than on the bus (see below).
#[interface(name = "org.kde.KWallet")]
impl Api {
    fn is_enabled(&self) -> bool { house::is_on() }

    async fn open(&self, wallet: &str, window: i64, app: &str, #[zbus(header)] header: Header<'_>) -> i32 {
        if window < 0 { -1 } else { Self::open_for(&self.0, wallet, app, owner(&header), false).await }
    }

    /// The number comes with a signal.
    async fn open_async(&self, wallet: String, window: i64, app: String, is_bound: bool, #[zbus(header)] header: Header<'_>) -> ResponseDispatchNotifier<i32> {
        if window < 0 {
            return ResponseDispatchNotifier::new(-1).0;
        }
        let request = {
            let mut users = locked(&self.0.users);
            users.requests = users.requests % i32::MAX + 1;
            users.requests
        };
        let (home, owner) = (self.0.clone(), owner(&header));
        let (reply, sent) = ResponseDispatchNotifier::new(request);
        self.0.bus.executor().spawn(async move {
            // Before that, the program doesn't know what it waits for.
            sent.await;
            let handle = Self::open_for(&home, &wallet, &app, owner, is_bound).await;
            // Unlike with KDE's, nobody waits for good if the user doesn't want to open it.
            emit(&home, "walletAsyncOpened", &(request, handle)).await;
        }, "opening a wallet").detach();
        reply
    }

    async fn close_wallet(&self, wallet: &str, force: bool) -> i32 {
        if self.0.safe().path(wallet).is_none() {
            return -1;
        }
        if !force && !locked(&self.0.users).apps(wallet).is_empty() { 1 } else { self.lock(wallet).await }
    }

    async fn close_handle(&self, handle: i32, force: bool, app: &str) -> i32 {
        let Some(wallet) = locked(&self.0.users).wallet(handle, app).map(str::to_owned) else { return 1 };
        if force {
            self.forget(&wallet, |n, _| *n == handle).await;
            return 0;
        }
        // The program doesn't need it any more. KDE's remembers it for good.
        locked(&self.0.users).handles.remove(&handle);
        1
    }

    async fn sync(&self, handle: i32, app: &str) {
        let name = locked(&self.0.users).wallet(handle, app).map(str::to_owned);
        if let Some(name) = name && let Err(e) = self.0.write(&name).await {
            eprintln!("{name} isn't written: {e:#}");
        }
    }

    async fn delete_wallet(&self, wallet: &str) -> i32 {
        let path = self.0.safe().path(wallet).map(str::to_owned);
        let Some(path) = path else { return -1 };
        match self.0.delete(&path).await {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{wallet} can't be deleted: {e:#}");
                -1
            }
        }
    }

    fn is_wallet_open(&self, wallet: &str) -> bool { self.0.safe().is_open(wallet) }

    fn is_handle_open(&self, handle: i32) -> bool { locked(&self.0.users).handles.contains_key(&handle) }

    fn users(&self, wallet: &str) -> Vec<String> { locked(&self.0.users).apps(wallet).into_iter().collect() }

    fn change_password(&self, wallet: String, _window: i64, _app: &str) { change_password(&self.0, wallet); }

    fn wallets(&self) -> Vec<String> { self.0.safe().names() }

    fn folder_list(&self, handle: i32, app: &str) -> Vec<String> {
        self.with(handle, app, |_, wallet| {
            let mut all: BTreeSet<String> = wallet.folders().into_iter().map(Into::into).collect();
            all.extend(locked(&self.0.users).folders.get(&wallet.name).into_iter().flatten().cloned());
            all.into_iter().collect()
        }).unwrap_or_default()
    }

    fn has_folder(&self, handle: i32, folder: &str, app: &str) -> fdo::Result<bool> {
        self.check(handle, app)?;
        Ok(self.folder_list(handle, app).iter().any(|f| f == folder))
    }

    async fn create_folder(&self, handle: i32, folder: String, app: &str) -> bool {
        let Some(name) = self.with(handle, app, |_, wallet| wallet.name.clone()) else { return false };
        locked(&self.0.users).folders.entry(name).or_default().insert(folder);
        true
    }

    async fn remove_folder(&self, handle: i32, folder: &str, app: &str) -> bool {
        let news = self.with(handle, app, |path, wallet| {
            if let Some(folders) = locked(&self.0.users).folders.get_mut(&wallet.name) {
                folders.remove(folder);
            }
            let names: Vec<String> = wallet.names(folder).into_iter().map(Into::into).collect();
            let all: Vec<u32> = names.iter().flat_map(|n| wallet.all_called(folder, n)).collect();
            all.into_iter().map(|n| wallet.remove(path, n)).collect::<Result<Vec<_>>>()
        });
        let Some(Ok(news)) = news else { return false };
        self.0.tell(news).await;
        true
    }

    fn entry_list(&self, handle: i32, folder: &str, app: &str) -> Vec<String> {
        self.with(handle, app, |_, wallet| wallet.names(folder).into_iter().map(Into::into).collect()).unwrap_or_default()
    }

    fn read_entry(&self, handle: i32, folder: &str, key: &str, app: &str) -> fdo::Result<Vec<u8>> {
        self.check(handle, app)?;
        Ok(self.entry(handle, folder, key, app, bytes).flatten().unwrap_or_default())
    }

    fn read_map(&self, handle: i32, folder: &str, key: &str, app: &str) -> fdo::Result<Vec<u8>> {
        self.check(handle, app)?;
        Ok(self.entry(handle, folder, key, app, |wallet, number| Entry::pairs(&pairs(wallet, number).unwrap_or_default()).value.to_vec()).unwrap_or_default())
    }

    fn read_password(&self, handle: i32, folder: &str, key: &str, app: &str) -> fdo::Result<String> {
        self.check(handle, app)?;
        Ok(self.entry(handle, folder, key, app, |wallet, number| Some(text(wallet.read(number).ok()?))).flatten().unwrap_or_default())
    }

    fn read_entry_list(&self, handle: i32, folder: &str, key: &str, app: &str) -> Values {
        let value = self.with(handle, app, |_, wallet| {
            let value = wallet.all_called(folder, key).first().and_then(|n| if kind(wallet, *n) == PAIRS { Some(Value::new(pair_values(wallet, *n))) } else { bytes(wallet, *n).map(Value::new) });
            // KDE's says the same about an empty one and none.
            value.unwrap_or_else(|| Value::new(Vec::<u8>::new()))
        });
        value.map(|v| (key.into(), v)).into_iter().collect()
    }

    fn entries_list(&self, handle: i32, folder: &str, app: &str) -> Values { self.all(handle, folder, app, |wallet, number| bytes(wallet, number).map(Value::new)) }

    fn read_map_list(&self, handle: i32, folder: &str, key: &str, app: &str) -> Values {
        self.entry(handle, folder, key, app, |wallet, number| if kind(wallet, number) == PAIRS { pair_values(wallet, number) } else { Values::new() }).unwrap_or_default()
    }

    fn map_list(&self, handle: i32, folder: &str, app: &str) -> Values {
        self.all(handle, folder, app, |wallet, number| (kind(wallet, number) == PAIRS).then(|| bytes(wallet, number).map(Value::new))?)
    }

    fn read_password_list(&self, handle: i32, folder: &str, key: &str, app: &str) -> Values {
        let value = self.entry(handle, folder, key, app, |wallet, number| (kind(wallet, number) == PASSWORD).then(|| Some(text(wallet.read(number).ok()?)))?);
        value.flatten().map(|v| (key.into(), v.into())).into_iter().collect()
    }

    fn password_list(&self, handle: i32, folder: &str, app: &str) -> Values {
        self.all(handle, folder, app, |wallet, number| (kind(wallet, number) == PASSWORD).then(|| Some(text(wallet.read(number).ok()?).into()))?)
    }

    async fn rename_entry(&self, handle: i32, folder: &str, old: &str, new: &str, app: &str) -> i32 {
        let news = self.with(handle, app, |path, wallet| {
            let number = *wallet.all_called(folder, old).first()?;
            if !wallet.all_called(folder, new).is_empty() {
                return None;
            }
            let mut about = wallet.notes.about(wallet.place(number).ok()?);
            about.insert(NAME.into(), new.into());
            wallet.set_label(path, number, &format!("{folder}/{new}"), Some(&about)).ok()
        });
        let Some(Some(news)) = news else { return -1 };
        // Programs only look at the list again.
        let News::Changed(path, number, called) = news else { return -1 };
        self.0.tell(vec![News::Changed(path, number, called)]).await;
        let name = locked(&self.0.users).wallet(handle, app).map(str::to_owned);
        if let Some(name) = name {
            emit(&self.0, "folderUpdated", &(name, folder)).await;
        }
        0
    }

    async fn write_typed(&self, handle: i32, folder: &str, key: &str, value: Vec<u8>, kind: i32, app: &str) -> i32 { self.put_bytes(handle, folder, key, &value, kind, app).await }

    async fn write_data(&self, handle: i32, folder: &str, key: &str, value: Vec<u8>, app: &str) -> i32 { self.put_bytes(handle, folder, key, &value, DATA, app).await }

    async fn write_map(&self, handle: i32, folder: &str, key: &str, value: Vec<u8>, app: &str) -> i32 { self.put_bytes(handle, folder, key, &value, PAIRS, app).await }

    async fn write_password(&self, handle: i32, folder: &str, key: &str, value: &str, app: &str) -> i32 { self.put(handle, folder, key, "plaintext", Entry::password(value), app).await }

    fn has_entry(&self, handle: i32, folder: &str, key: &str, app: &str) -> fdo::Result<bool> {
        self.check(handle, app)?;
        Ok(self.entry(handle, folder, key, app, |_, _| ()).is_some())
    }

    fn entry_type(&self, handle: i32, folder: &str, key: &str, app: &str) -> i32 { self.entry(handle, folder, key, app, |wallet, number| kind(wallet, number)).unwrap_or(0) }

    async fn remove_entry(&self, handle: i32, folder: &str, key: &str, app: &str) -> i32 {
        let news = self.with(handle, app, |path, wallet| wallet.all_called(folder, key).into_iter().map(|n| wallet.remove(path, n)).collect::<Result<Vec<_>>>());
        match news {
            Some(Ok(news)) if !news.is_empty() => {
                self.0.tell(news).await;
                0
            }
            _ => -1,
        }
    }

    async fn disconnect_application(&self, wallet: &str, app: &str) -> bool { self.forget(wallet, |_, h| h.app == app).await }

    async fn reconfigure(&self) {
        if !house::is_on() {
            self.0.lock_all().await;
        }
        self.0.look_again();
        emit(&self.0, "walletListDirty", &()).await;
    }

    fn folder_does_not_exist(&self, wallet: &str, folder: &str) -> bool {
        let is_new = locked(&self.0.users).folders.get(wallet).is_some_and(|all| all.contains(folder));
        !is_new && !self.0.safe().all.values().any(|w| w.name == wallet && w.folders().contains(folder))
    }

    fn key_does_not_exist(&self, wallet: &str, folder: &str, key: &str) -> bool { !self.0.safe().all.values().any(|w| w.name == wallet && !w.all_called(folder, key).is_empty()) }

    async fn close_all_wallets(&self) { self.0.lock_all().await; }

    fn network_wallet(&self) -> String { house::default_wallet() }

    fn local_wallet(&self) -> String { house::local_wallet() }

    #[zbus(signal)]
    async fn wallet_list_dirty(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn wallet_created(emitter: &SignalEmitter<'_>, wallet: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn wallet_opened(emitter: &SignalEmitter<'_>, wallet: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn wallet_async_opened(emitter: &SignalEmitter<'_>, request: i32, handle: i32) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn wallet_deleted(emitter: &SignalEmitter<'_>, wallet: &str) -> zbus::Result<()>;
    #[zbus(signal, name = "WalletClosed")]
    async fn name_closed(emitter: &SignalEmitter<'_>, wallet: &str) -> zbus::Result<()>;
    #[zbus(signal, name = "WalletClosed")]
    async fn handle_closed(emitter: &SignalEmitter<'_>, handle: i32) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn wallet_closed_id(emitter: &SignalEmitter<'_>, handle: i32) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn all_wallets_closed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn folder_list_updated(emitter: &SignalEmitter<'_>, wallet: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn folder_updated(emitter: &SignalEmitter<'_>, wallet: &str, folder: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn entry_updated(emitter: &SignalEmitter<'_>, wallet: &str, folder: &str, key: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn application_disconnected(emitter: &SignalEmitter<'_>, wallet: &str, application: &str) -> zbus::Result<()>;
}

pub fn change_password(home: &Home, wallet: String) {
    let home2 = home.clone();
    home.bus.executor().spawn(async move {
        if let Err(e) = home2.change_password(&wallet).await {
            eprintln!("no new password for {wallet}: {e:#}");
        }
    }, "a new password").detach();
}

/// Methods with the same name and other arguments
const SAME: [(&str, &str, &str); 6] = [
    ("close", "sb", "CloseWallet"),
    ("close", "ibs", "CloseHandle"),
    ("isOpen", "s", "IsWalletOpen"),
    ("isOpen", "i", "IsHandleOpen"),
    ("writeEntry", "issayis", "WriteTyped"),
    ("writeEntry", "issays", "WriteData"),
];

/// What we call it here
fn own_name(name: &str, arguments: &str) -> Option<String> {
    if SAME.iter().any(|(n, ..)| *n == name) {
        return SAME.iter().find(|(n, a, _)| (*n, *a) == (name, arguments)).map(|(.., own)| (*own).into());
    }
    let mut letters = name.chars();
    let first = letters.next().filter(char::is_ascii_lowercase)?;
    let own = format!("{}{}", first.to_ascii_uppercase(), letters.as_str());
    (!SAME.iter().any(|(.., n)| *n == own)).then_some(own)
}

/// What others call it
fn bus_names(text: &str) -> String {
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let start = ["<method name=\"", "<signal name=\""].iter().find_map(|s| Some(line.find(s)? + s.len()));
        let Some((start, len)) = start.and_then(|s| Some((s, line[s..].find('"')?))) else {
            out.push_str(line);
            continue;
        };
        let own = &line[start..start + len];
        let name = SAME.iter().find(|(.., n)| *n == own).map_or_else(|| format!("{}{}", own[..1].to_ascii_lowercase(), &own[1..]), |(n, ..)| (*n).into());
        out.extend([&line[..start], &*name, &line[start + len..]]);
    }
    out
}

/// The same with the right names
struct KWallet(Api);

#[async_trait]
impl Interface for KWallet {
    fn name() -> InterfaceName<'static> { Api::name() }

    async fn get(&self, _: &str, _: &ObjectServer, _: &Connection, _: Option<&Header<'_>>, _: &SignalEmitter<'_>) -> Option<fdo::Result<OwnedValue>> { None }

    async fn get_all(&self, _: &ObjectServer, _: &Connection, _: Option<&Header<'_>>, _: &SignalEmitter<'_>) -> fdo::Result<HashMap<String, OwnedValue>> { Ok(HashMap::new()) }

    async fn set_mut(&mut self, _: &str, _: &Value<'_>, _: &ObjectServer, _: &Connection, _: Option<&Header<'_>>, _: &SignalEmitter<'_>) -> Option<fdo::Result<()>> { None }

    fn call<'call>(&'call self, server: &'call ObjectServer, bus: &'call Connection, message: &'call Message, name: MemberName<'call>) -> DispatchResult2<'call> {
        let arguments = message.body().signature().to_string_no_parens();
        let own = own_name(&name, &arguments).and_then(|n| MemberName::try_from(n).ok());
        own.map_or(DispatchResult2::NotFound, |own| self.0.call(server, bus, message, own))
    }

    fn call_mut<'call>(&'call mut self, _: &'call ObjectServer, _: &'call Connection, _: &'call Message, _: MemberName<'call>) -> DispatchResult2<'call> { DispatchResult2::NotFound }

    fn introspect_to_writer(&self, writer: &mut dyn Write, level: usize) {
        let mut text = String::new();
        self.0.introspect_to_writer(&mut text, level);
        let _ = writer.write_str(&bus_names(&text));
    }
}

pub async fn offer(home: &Home) -> Result<()> {
    for path in PATHS {
        home.bus.object_server().at(path, KWallet(Api(home.clone()))).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_on_the_bus() {
        assert_eq!(own_name("close", "sb").as_deref(), Some("CloseWallet"));
        assert_eq!(own_name("close", "s"), None);
        assert_eq!(own_name("writeEntry", "issays").as_deref(), Some("WriteData"));
        assert_eq!(own_name("folderList", "is").as_deref(), Some("FolderList"));
        for name in ["FolderList", "writeData", "closeWallet", ""] {
            assert_eq!(own_name(name, "sb"), None);
        }
        let text = "  <method name=\"IsHandleOpen\">\n    <arg name=\"Handle\" type=\"i\"/>\n  <signal name=\"WalletClosed\">\n";
        assert_eq!(bus_names(text), "  <method name=\"isOpen\">\n    <arg name=\"Handle\" type=\"i\"/>\n  <signal name=\"walletClosed\">\n");
    }

    #[test]
    fn who_has_it_open() {
        let who = |n: &str| OwnedUniqueName::try_from(n).ok();
        let mut users = Users::default();
        let (a, b) = (users.add("a", "w", who(":1.1"), true).unwrap(), users.add("b", "w", who(":1.1"), false).unwrap());
        assert!(a > 0 && b > 0 && a != b);
        assert_eq!((users.wallet(a, "a"), users.wallet(a, "b"), users.apps("w").len()), (Some("w"), None, 2));
        users.rename("w", "v");
        users.left(&who(":1.2").unwrap());
        assert_eq!((users.wallet(a, "a"), users.wallet(b, "b")), (Some("v"), Some("v")));
        // A script can go on with its number, but not with all that it has ever had.
        users.left(&who(":1.1").unwrap());
        assert_eq!((users.wallet(a, "a"), users.wallet(b, "b")), (None, Some("v")));
        for n in 0..20 {
            users.add("b", "v", who(&format!(":2.{n}")), false).unwrap();
            users.left(&who(&format!(":2.{n}")).unwrap());
        }
        assert_eq!((users.handles.len(), users.wallet(b, "b")), (OLD, None));
        assert_eq!((users.take(|_, h| h.app == "b").len(), users.apps("v").len()), (OLD, 0));
    }
}
