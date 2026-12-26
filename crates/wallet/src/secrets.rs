// SPDX-FileCopyrightText: 2021 Slava Aseev <nullptrnine@basealt.ru>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What most programs keep their passwords with: the Secret Service of freedesktop.org. Wallets are collections there,
//! and entries are items. Browsers, mail programs, git and many others know this.
use crate::house::{self, Home, House, locked, settings};
use crate::names;
use crate::notes::About;
use crate::safe::{self, News, SCHEMA, Wallet};
use crate::session::{self, Key};
use anyhow::Context;
use async_channel::{Receiver, Sender};
use futures_lite::future;
use saphirre_kde::config::Config;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use zbus::message::Header;
use zbus::names::{ErrorName, OwnedUniqueName};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{DBusError, Message, fdo, interface};

pub const PATH: &str = "/org/freedesktop/secrets";
const COLLECTIONS: &str = "/org/freedesktop/secrets/collection/";
const ALIASES: &str = "/org/freedesktop/secrets/aliases/";
const SESSIONS: &str = "/org/freedesktop/secrets/session/";
const PROMPTS: &str = "/org/freedesktop/secrets/prompt/p";

const SERVICE: &str = "org.freedesktop.Secret.Service";
const COLLECTION: &str = "org.freedesktop.Secret.Collection";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// Other names for wallets, in the settings
const OTHER_NAMES: &str = "org.freedesktop.secrets.aliases";
const DEFAULT: &str = "default";
const UNKNOWN_KIND: &str = "application/octet-stream";
/// A program that needs more has forgotten to close them.
const MOST: usize = 1000;

/// The session, what is needed to read it, the secret itself, and what it is
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);
type Paths = Vec<OwnedObjectPath>;
type Pairs = HashMap<String, String>;

/// With one of the names that programs know
#[derive(Debug)]
pub struct Refusal(&'static str, String);

const IS_LOCKED: &str = "org.freedesktop.Secret.Error.IsLocked";
const NO_SESSION: &str = "org.freedesktop.Secret.Error.NoSession";
const NO_OBJECT: &str = "org.freedesktop.Secret.Error.NoSuchObject";
const FAILED: &str = "org.freedesktop.DBus.Error.Failed";
const WRONG: &str = "org.freedesktop.DBus.Error.InvalidArgs";
const NOT_SUPPORTED: &str = "org.freedesktop.DBus.Error.NotSupported";

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.1) }
}

impl std::error::Error for Refusal {}

impl DBusError for Refusal {
    fn create_reply(&self, call: &Header<'_>) -> zbus::Result<Message> { Message::error(call, self.0)?.build(&self.1) }

    fn name(&self) -> ErrorName<'_> { ErrorName::from_static_str_unchecked(self.0) }

    fn description(&self) -> Option<&str> { Some(&self.1) }
}

impl From<anyhow::Error> for Refusal {
    fn from(e: anyhow::Error) -> Self { Self(FAILED, format!("{e:#}")) }
}

impl From<Refusal> for fdo::Error {
    fn from(e: Refusal) -> Self {
        match e.0 {
            IS_LOCKED => Self::AccessDenied(e.1),
            // Python's library makes a first wallet if it hears this about the default one.
            NO_OBJECT => Self::UnknownObject(e.1),
            _ => Self::Failed(e.1),
        }
    }
}

/// The bus only knows it by this name.
type Result<T, E = Refusal> = std::result::Result<T, E>;

fn no_object(path: &str) -> Refusal { Refusal(NO_OBJECT, format!("there is no {path}")) }

fn is_locked(what: &str) -> Refusal { Refusal(IS_LOCKED, format!("{what} is locked")) }

/// Only for paths that we have made
fn object(path: String) -> OwnedObjectPath { OwnedObjectPath::try_from(path).unwrap_or_default() }

fn nothing() -> OwnedObjectPath { OwnedObjectPath::default() }

fn collection(path: &str) -> OwnedObjectPath { object(format!("{COLLECTIONS}{path}")) }

fn item(path: &str, number: u32) -> OwnedObjectPath { object(format!("{COLLECTIONS}{path}/{number}")) }

fn sender(header: &Header<'_>) -> Result<OwnedUniqueName> { header.sender().map(|s| s.to_owned().into()).ok_or_else(|| Refusal(FAILED, "nobody asks".into())) }

#[derive(Clone)]
enum Task {
    /// These objects, and the wallets that have to be open for them
    Unlock(Paths, BTreeSet<String>),
    /// A new wallet, and another name for it
    Create(String, String),
}

/// What programs have here for as long as they are on the bus
#[derive(Default)]
pub struct Guests {
    sessions: HashMap<String, (OwnedUniqueName, Key)>,
    prompts: HashMap<String, OwnedUniqueName>,
    /// The wallets and entries that are on the bus, by path and number
    offered: BTreeMap<String, BTreeSet<u32>>,
    aliases: BTreeSet<String>,
    last: u64,
}

impl Guests {
    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }
}

/// The key of this session. Others can't use it.
fn key(home: &House, session: &str, caller: &OwnedUniqueName) -> Result<Key> {
    let guests = locked(&home.guests);
    let own = guests.sessions.get(session).filter(|(owner, _)| owner == caller);
    own.map(|(_, key)| key.clone()).ok_or_else(|| Refusal(NO_SESSION, format!("there is no session {session}")))
}

pub fn alias(settings: &Config, name: &str) -> Option<String> {
    if name == DEFAULT { Some(house::default_wallet()) } else { settings.text(OTHER_NAMES, name) }.filter(|n| !n.is_empty())
}

/// The wallet with this other name, if it's there: what it's called, and its path
fn known_as(home: &House, name: &str) -> Option<(String, OwnedObjectPath)> {
    let wallet = alias(&settings(), name)?;
    let path = home.safe().path(&wallet).map(collection)?;
    Some((wallet, path))
}

/// The names that people can't choose freely. Others wouldn't be a path.
fn is_name(name: &str) -> bool { !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') }

fn set_alias(settings: &mut Config, name: &str, wallet: &str) {
    if name == DEFAULT { settings.set("Wallet", "Default Wallet", &wallet.to_owned()) } else { settings.set(OTHER_NAMES, name, &wallet.to_owned()) }
}

async fn keep_alias(home: &Home, name: &str, wallet: &str) -> anyhow::Result<()> {
    let mut settings = settings();
    set_alias(&mut settings, name, wallet);
    settings.saved().await?;
    offer_alias(home, name).await
}

async fn offer_alias(home: &Home, name: &str) -> anyhow::Result<()> {
    if is_name(name) && locked(&home.guests).aliases.insert(name.into()) {
        let alias = Collection { home: home.clone(), place: Place::Alias(name.into()) };
        home.bus.object_server().at(format!("{ALIASES}{name}"), alias).await?;
    }
    Ok(())
}

/// The wallet is gone. The one for everything stays in the settings.
pub async fn forget_aliases(home: &House, wallet: &str) -> anyhow::Result<()> {
    let mut settings = settings();
    let gone: Vec<_> = settings.keys(OTHER_NAMES).into_iter().filter(|k| settings.text(OTHER_NAMES, k).as_deref() == Some(wallet)).collect();
    if gone.is_empty() {
        return Ok(());
    }
    for name in &gone {
        forget_alias(home, &mut settings, name).await?;
    }
    settings.saved().await
}

async fn forget_alias(home: &House, settings: &mut Config, name: &str) -> anyhow::Result<()> {
    settings.delete(OTHER_NAMES, name);
    if locked(&home.guests).aliases.remove(name) {
        home.bus.object_server().remove::<Collection, _>(format!("{ALIASES}{name}")).await?;
    }
    Ok(())
}

pub async fn rename_aliases(old: &str, new: &str) -> anyhow::Result<()> {
    let mut settings = settings();
    let mut names: Vec<_> = settings.keys(OTHER_NAMES).into_iter().filter(|k| settings.text(OTHER_NAMES, k).as_deref() == Some(old)).collect();
    names.extend((house::default_wallet() == old).then(|| DEFAULT.into()));
    if names.is_empty() {
        return Ok(());
    }
    for name in names {
        set_alias(&mut settings, &name, new);
    }
    settings.saved().await
}

/// Everything that is there at the start
pub async fn offer(home: &Home) -> anyhow::Result<()> {
    home.bus.object_server().at(PATH, Service(home.clone())).await?;
    let all: Vec<_> = home.safe().all.iter().map(|(path, wallet)| (path.clone(), wallet.entries.keys().copied().collect::<Vec<_>>())).collect();
    for (path, numbers) in all {
        offer_wallet(home, &path).await?;
        for number in numbers {
            offer_item(home, &path, number).await?;
        }
    }
    let settings = settings();
    for name in settings.keys(OTHER_NAMES).iter().map(String::as_str).chain([DEFAULT]) {
        offer_alias(home, name).await?;
    }
    Ok(())
}

async fn offer_wallet(home: &Home, path: &str) -> anyhow::Result<()> {
    if locked(&home.guests).offered.contains_key(path) {
        return Ok(());
    }
    locked(&home.guests).offered.insert(path.into(), BTreeSet::new());
    home.bus.object_server().at(collection(path), Collection { home: home.clone(), place: Place::Path(path.into()) }).await?;
    Ok(())
}

async fn offer_item(home: &Home, path: &str, number: u32) -> anyhow::Result<()> {
    if locked(&home.guests).offered.get_mut(path).is_some_and(|all| all.insert(number)) {
        home.bus.object_server().at(item(path, number), Item { home: home.clone(), path: path.into(), number }).await?;
    }
    Ok(())
}

async fn take_item(home: &Home, path: &str, number: u32) -> anyhow::Result<()> {
    if locked(&home.guests).offered.get_mut(path).is_some_and(|all| all.remove(&number)) {
        home.bus.object_server().remove::<Item, _>(item(path, number)).await?;
    }
    Ok(())
}

/// Puts new things on the bus, takes old ones away, and says so.
pub async fn tell(home: &Home, news: &[News]) -> anyhow::Result<()> {
    let bus = &home.bus;
    let service = async |signal: &str, path: &str| bus.emit_signal(None::<&str>, PATH, SERVICE, signal, &collection(path)).await;
    let of_wallet = async |signal: &str, path: &str, number: u32| bus.emit_signal(None::<&str>, collection(path), COLLECTION, signal, &item(path, number)).await;
    let changed = async |at: OwnedObjectPath, interface: &str, name: &str, value: Value<'_>| {
        bus.emit_signal(None::<&str>, at, PROPERTIES, "PropertiesChanged", &(interface, HashMap::from([(name, value)]), Vec::<&str>::new())).await
    };
    let (mut other_wallets, mut other_items) = (false, BTreeSet::new());
    for one in news {
        match one {
            News::Wallet(path) => {
                offer_wallet(home, path).await?;
                let numbers: Vec<_> = home.safe().all.get(path).map(|w| w.entries.keys().copied().collect()).unwrap_or_default();
                for number in numbers {
                    offer_item(home, path, number).await?;
                }
                other_wallets = true;
                service("CollectionCreated", path).await?;
            }
            News::NoWallet(path, _) => {
                let numbers = locked(&home.guests).offered.get(path).cloned().unwrap_or_default();
                for number in numbers {
                    take_item(home, path, number).await?;
                }
                if locked(&home.guests).offered.remove(path).is_some() {
                    bus.object_server().remove::<Collection, _>(collection(path)).await?;
                }
                other_items.remove(path);
                other_wallets = true;
                service("CollectionDeleted", path).await?;
            }
            News::Open(path) | News::Locked(path) => {
                service("CollectionChanged", path).await?;
                changed(collection(path), COLLECTION, "Locked", matches!(one, News::Locked(_)).into()).await?;
            }
            News::Entry(path, number, ..) => {
                offer_item(home, path, *number).await?;
                other_items.insert(path);
                of_wallet("ItemCreated", path, *number).await?;
            }
            News::Changed(path, number, _) => of_wallet("ItemChanged", path, *number).await?,
            News::NoEntry(path, number, ..) => {
                take_item(home, path, *number).await?;
                other_items.insert(path);
                of_wallet("ItemDeleted", path, *number).await?;
            }
        }
    }
    for path in other_items {
        let all = home.safe().all.get(path).map(|w| items(path, w)).unwrap_or_default();
        changed(collection(path), COLLECTION, "Items", Value::new(all)).await?;
    }
    if other_wallets {
        changed(object(PATH.into()), SERVICE, "Collections", Value::new(collections(home))).await?;
    }
    Ok(())
}

fn items(path: &str, wallet: &Wallet) -> Paths { wallet.entries.keys().map(|n| item(path, *n)).collect() }

fn collections(home: &House) -> Paths { home.safe().all.keys().map(|p| collection(p)).collect() }

/// This program isn't on the bus any more.
pub async fn left(home: &House, who: &OwnedUniqueName) {
    let (sessions, prompts): (Vec<_>, Vec<_>) = {
        let mut guests = locked(&home.guests);
        (guests.sessions.extract_if(|_, (owner, _)| owner == who).map(|(path, _)| path).collect(), guests.prompts.extract_if(|_, owner| owner == who).map(|(path, _)| path).collect())
    };
    let all = home.bus.object_server();
    for path in sessions {
        let _ = all.remove::<Session, _>(path).await;
    }
    for path in prompts {
        let _ = all.remove::<Prompt, _>(path).await;
    }
}

struct Service(Home);

impl Service {
    /// The wallet that this path belongs to: its path and its name
    fn wallet_of(&self, object: &str) -> Result<(String, String)> {
        let rest = object.strip_prefix(COLLECTIONS);
        let (path, number) = match (rest, object.strip_prefix(ALIASES)) {
            (Some(rest), _) => rest.split_once('/').map_or((rest.to_owned(), None), |(path, number)| (path.to_owned(), Some(number))),
            (_, Some(name)) => (Place::Alias(name.into()).path(&self.0)?, None),
            _ => return Err(no_object(object)),
        };
        let safe = self.0.safe();
        let wallet = safe.all.get(&path).ok_or_else(|| no_object(object))?;
        if number.is_some_and(|n| n.parse().ok().is_none_or(|n: u32| !wallet.entries.contains_key(&n))) {
            return Err(no_object(object));
        }
        Ok((path, wallet.name.clone()))
    }

    async fn prompt(&self, task: Task, header: &Header<'_>) -> Result<OwnedObjectPath> {
        let owner = sender(header)?;
        let path = {
            let mut guests = locked(&self.0.guests);
            if guests.prompts.values().filter(|o| **o == owner).count() >= MOST {
                return Err(Refusal(FAILED, "too many questions".into()));
            }
            let path = format!("{PROMPTS}{}", guests.next());
            guests.prompts.insert(path.clone(), owner.clone());
            path
        };
        let (wanted, over) = async_channel::bounded(1);
        let prompt = Prompt { home: self.0.clone(), path: path.clone(), owner: owner.clone(), task, has_started: AtomicBool::new(false), _wanted: wanted, over };
        self.0.bus.object_server().at(&*path, prompt).await.context("no prompt")?;
        self.0.look_after(owner);
        Ok(object(path))
    }
}

#[interface(name = "org.freedesktop.Secret.Service")]
impl Service {
    #[zbus(property)]
    fn collections(&self) -> Paths { collections(&self.0) }

    async fn open_session(&self, algorithm: &str, input: Value<'_>, #[zbus(header)] header: Header<'_>) -> Result<(OwnedValue, OwnedObjectPath)> {
        let (key, output) = match algorithm {
            // Those who use this don't expect anything.
            "plain" => (Key::default(), Value::from("")),
            "dh-ietf1024-sha256-aes128-cbc-pkcs7" => {
                let theirs = Vec::<u8>::try_from(input).map_err(|_| Refusal(WRONG, "the key has to be bytes".into()))?;
                let (key, ours) = blocking::unblock(move || session::agree(&theirs)).await.map_err(|e| Refusal(WRONG, format!("{e:#}")))?;
                (key, Value::from(ours))
            }
            _ => return Err(Refusal(NOT_SUPPORTED, format!("{algorithm} isn't supported"))),
        };
        let owner = sender(&header)?;
        let path = {
            let mut guests = locked(&self.0.guests);
            if guests.sessions.values().filter(|(o, _)| *o == owner).count() >= MOST {
                return Err(Refusal(FAILED, "too many sessions".into()));
            }
            let path = format!("{SESSIONS}{}", guests.next());
            guests.sessions.insert(path.clone(), (owner.clone(), key));
            path
        };
        self.0.bus.object_server().at(&*path, Session { home: self.0.clone(), path: path.clone() }).await.context("no session")?;
        self.0.look_after(owner);
        Ok((output.try_into().context("no output")?, object(path)))
    }

    /// Always asks the user for a password first, unless there is one with this alias.
    async fn create_collection(&self, properties: HashMap<String, Value<'_>>, alias: String, #[zbus(header)] header: Header<'_>) -> Result<(OwnedObjectPath, OwnedObjectPath)> {
        let label = label(&properties, COLLECTION)?;
        if let Some((_, path)) = known_as(&self.0, &alias) {
            return Ok((path, nothing()));
        }
        Ok((nothing(), self.prompt(Task::Create(label, alias), &header).await?))
    }

    /// First those that can be read now, then the others
    fn search_items(&self, attributes: About) -> (Paths, Paths) {
        let (mut unlocked, mut locked) = (Vec::new(), Vec::new());
        for (path, wallet) in &self.0.safe().all {
            let list = if wallet.open.is_some() { &mut unlocked } else { &mut locked };
            list.extend(search(path, wallet, &attributes));
        }
        (unlocked, locked)
    }

    async fn unlock(&self, objects: Paths, #[zbus(header)] header: Header<'_>) -> Result<(Paths, OwnedObjectPath)> {
        let (mut open, mut closed, mut wallets) = (Vec::new(), Vec::new(), BTreeSet::new());
        for object in objects {
            let (_, name) = self.wallet_of(&object)?;
            if self.0.safe().is_open(&name) {
                open.push(object);
            } else {
                closed.push(object);
                wallets.insert(name);
            }
        }
        let prompt = if closed.is_empty() { nothing() } else { self.prompt(Task::Unlock(closed, wallets), &header).await? };
        Ok((open, prompt))
    }

    async fn lock(&self, objects: Paths) -> Result<(Paths, OwnedObjectPath)> {
        for object in &objects {
            let (_, name) = self.wallet_of(object)?;
            self.0.lock(&name).await?;
        }
        Ok((objects, nothing()))
    }

    /// Those that are locked are left out.
    fn get_secrets(&self, items: Paths, session: ObjectPath<'_>, #[zbus(header)] header: Header<'_>) -> Result<HashMap<OwnedObjectPath, Secret>> {
        let key = key(&self.0, &session, &sender(&header)?)?;
        let mut all = HashMap::new();
        for object in items {
            let (path, _) = self.wallet_of(&object)?;
            let number = object.rsplit('/').next().and_then(|n| n.parse().ok()).ok_or_else(|| no_object(&object))?;
            let mut safe = self.0.safe();
            let wallet = safe.wallet(&path)?;
            if wallet.open.is_some() {
                all.insert(object, secret(wallet, number, &key, &session)?);
            }
        }
        Ok(all)
    }

    fn read_alias(&self, name: &str) -> OwnedObjectPath { known_as(&self.0, name).map(|(_, path)| path).unwrap_or_default() }

    async fn set_alias(&self, name: &str, path: ObjectPath<'_>) -> Result<()> {
        if path == **nothing() {
            if name == DEFAULT {
                return Err(Refusal(NOT_SUPPORTED, "there's always a default one".into()));
            }
            let mut settings = settings();
            forget_alias(&self.0, &mut settings, name).await?;
            return Ok(settings.saved().await?);
        }
        let (_, wallet) = self.wallet_of(&path)?;
        Ok(keep_alias(&self.0, name, &wallet).await?)
    }

    #[zbus(signal)]
    async fn collection_created(emitter: &SignalEmitter<'_>, collection: ObjectPath<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn collection_deleted(emitter: &SignalEmitter<'_>, collection: ObjectPath<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn collection_changed(emitter: &SignalEmitter<'_>, collection: ObjectPath<'_>) -> zbus::Result<()>;
}

fn label(properties: &HashMap<String, Value<'_>>, interface: &str) -> Result<String> {
    let label = properties.get(&format!("{interface}.Label")).and_then(|v| v.downcast_ref::<&str>().ok());
    label.filter(|l| !l.is_empty()).map(Into::into).ok_or_else(|| Refusal(WRONG, format!("there's no {interface}.Label")))
}

fn search(path: &str, wallet: &Wallet, about: &About) -> Paths {
    let numbers: HashMap<&str, u32> = wallet.entries.iter().map(|(number, place)| (&**place, *number)).collect();
    wallet.notes.find(about).filter_map(|place| Some(item(path, *numbers.get(place)?))).collect()
}

fn secret(wallet: &mut Wallet, number: u32, key: &Key, session: &ObjectPath<'_>) -> Result<Secret> {
    let place = wallet.place(number)?.to_owned();
    if wallet.open.is_none() {
        return Err(is_locked(&place));
    }
    let bytes = safe::from_entry(wallet.read(number)?);
    let (start, hidden) = key.hide(&bytes)?;
    Ok((session.to_owned().into(), start, hidden, wallet.notes.kind(&place).unwrap_or(UNKNOWN_KIND).into()))
}

struct Session {
    home: Home,
    path: String,
}

#[interface(name = "org.freedesktop.Secret.Session")]
impl Session {
    async fn close(&self, #[zbus(header)] header: Header<'_>) -> Result<()> {
        key(&self.home, &self.path, &sender(&header)?)?;
        locked(&self.home.guests).sessions.remove(&self.path);
        let _ = self.home.bus.object_server().remove::<Self, _>(&*self.path).await;
        Ok(())
    }
}

enum Place {
    Path(String),
    Alias(String),
}

impl Place {
    /// It can be another one every time.
    fn path(&self, home: &House) -> Result<String> {
        match self {
            Self::Path(path) => Ok(path.clone()),
            Self::Alias(name) => {
                let wallet = alias(&settings(), name);
                wallet.and_then(|w| Some(home.safe().path(&w)?.to_owned())).ok_or_else(|| no_object(&format!("{ALIASES}{name}")))
            }
        }
    }
}

struct Collection {
    home: Home,
    place: Place,
}

impl Collection {
    fn with<T>(&self, what: impl FnOnce(&str, &mut Wallet) -> T) -> Result<T> {
        let path = self.place.path(&self.home)?;
        Ok(what(&path, self.home.safe().wallet(&path).map_err(|_| no_object(&path))?))
    }
}

#[interface(name = "org.freedesktop.Secret.Collection")]
impl Collection {
    #[zbus(property(emits_changed_signal = "false"))]
    fn items(&self) -> fdo::Result<Paths> { Ok(self.with(|path, wallet| items(path, wallet))?) }

    #[zbus(property)]
    fn label(&self) -> fdo::Result<String> { Ok(self.with(|_, wallet| names::label(&wallet.name).to_owned())?) }

    #[zbus(property)]
    async fn set_label(&self, label: &str) -> fdo::Result<()> {
        if label.is_empty() {
            return Err(fdo::Error::InvalidArgs("it has to have a name".into()));
        }
        let path = self.place.path(&self.home)?;
        if self.with(|_, wallet| names::label(&wallet.name) == label)? {
            return Ok(());
        }
        self.home.rename(&path, label).await.map_err(Refusal::from)?;
        Ok(self.home.bus.emit_signal(None::<&str>, PATH, SERVICE, "CollectionChanged", &collection(&path)).await?)
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn locked(&self) -> fdo::Result<bool> { Ok(self.with(|_, wallet| wallet.open.is_none())?) }

    #[zbus(property(emits_changed_signal = "false"))]
    fn created(&self) -> fdo::Result<u64> { Ok(self.with(|_, wallet| wallet.notes.created())?) }

    #[zbus(property(emits_changed_signal = "false"))]
    fn modified(&self) -> fdo::Result<u64> { Ok(self.with(|_, wallet| wallet.notes.modified())?) }

    async fn delete(&self) -> Result<OwnedObjectPath> {
        let path = self.place.path(&self.home)?;
        self.home.delete(&path).await?;
        Ok(nothing())
    }

    fn search_items(&self, attributes: About) -> Result<Paths> { self.with(|path, wallet| search(path, wallet, &attributes)) }

    async fn create_item(&self, properties: HashMap<String, Value<'_>>, secret: Secret, replace: bool, #[zbus(header)] header: Header<'_>) -> Result<(OwnedObjectPath, OwnedObjectPath)> {
        let label = label(&properties, "org.freedesktop.Secret.Item")?;
        let about: About = properties.get("org.freedesktop.Secret.Item.Attributes").and_then(|v| Pairs::try_from(v.try_clone().ok()?).ok()).unwrap_or_default().into_iter().collect();
        let (session, start, hidden, kind) = secret;
        let bytes = key(&self.home, &session, &sender(&header)?)?.show(&start, &hidden).map_err(|e| Refusal(WRONG, format!("{e:#}")))?;
        let entry = safe::to_entry(&bytes, &kind, &about).map_err(|e| Refusal(WRONG, format!("{e:#}")))?;
        let (made, news) = self.with(|path, wallet| {
            if wallet.open.is_none() {
                return Err(is_locked(path));
            }
            let same = if replace { wallet.same(&about) } else { None };
            let (number, news) = wallet.put(path, same, &label, Some(&kind), &about, entry)?;
            Ok((item(path, number), news))
        })??;
        self.home.tell(vec![news]).await;
        Ok((made, nothing()))
    }

    #[zbus(signal)]
    async fn item_created(emitter: &SignalEmitter<'_>, item: ObjectPath<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn item_deleted(emitter: &SignalEmitter<'_>, item: ObjectPath<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn item_changed(emitter: &SignalEmitter<'_>, item: ObjectPath<'_>) -> zbus::Result<()>;
}

struct Item {
    home: Home,
    /// Of the wallet
    path: String,
    number: u32,
}

impl Item {
    /// Whatever it is about. It gets the place, too.
    fn with<T>(&self, what: impl FnOnce(&str, &mut Wallet) -> T) -> Result<T> {
        let mut safe = self.home.safe();
        let gone = |_| no_object(&item(&self.path, self.number));
        let wallet = safe.wallet(&self.path).map_err(gone)?;
        let place = wallet.place(self.number).map_err(gone)?.to_owned();
        Ok(what(&place, wallet))
    }

    /// Something that needs an open wallet
    fn change(&self, what: impl FnOnce(&str, &mut Wallet) -> anyhow::Result<News>) -> Result<Vec<News>> {
        Ok(vec![self.with(|place, wallet| if wallet.open.is_none() { Err(is_locked(place)) } else { Ok(what(place, wallet)?) })??])
    }

    fn set(&self, what: impl FnOnce(&str, &mut Wallet) -> anyhow::Result<News>) -> fdo::Result<()> {
        self.home.tell_later(self.change(what)?);
        Ok(())
    }
}

#[interface(name = "org.freedesktop.Secret.Item")]
impl Item {
    #[zbus(property(emits_changed_signal = "false"))]
    fn locked(&self) -> fdo::Result<bool> { Ok(self.with(|_, wallet| wallet.open.is_none())?) }

    #[zbus(property)]
    fn attributes(&self) -> fdo::Result<Pairs> { Ok(self.with(|place, wallet| wallet.notes.about(place))?.into_iter().collect()) }

    #[zbus(property)]
    async fn set_attributes(&self, about: Pairs) -> fdo::Result<()> { self.set(|_, wallet| wallet.set_about(&self.path, self.number, &about.into_iter().collect())) }

    #[zbus(property)]
    fn label(&self) -> fdo::Result<String> { Ok(self.with(|place, _| names::entry_label(place).to_owned())?) }

    #[zbus(property)]
    async fn set_label(&self, label: &str) -> fdo::Result<()> { self.set(|_, wallet| wallet.set_label(&self.path, self.number, label, None)) }

    #[zbus(property, name = "Type")]
    fn kind(&self) -> fdo::Result<String> { Ok(self.with(|place, wallet| wallet.notes.one(place, SCHEMA).unwrap_or("org.freedesktop.Secret.Generic").to_owned())?) }

    #[zbus(property, name = "Type")]
    async fn set_kind(&self, kind: &str) -> fdo::Result<()> {
        self.set(|place, wallet| {
            let mut about = wallet.notes.about(place);
            about.insert(SCHEMA.into(), kind.into());
            wallet.set_about(&self.path, self.number, &about)
        })
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn created(&self) -> fdo::Result<u64> { Ok(self.with(|place, wallet| wallet.notes.entry_created(place))?) }

    #[zbus(property(emits_changed_signal = "false"))]
    fn modified(&self) -> fdo::Result<u64> { Ok(self.with(|place, wallet| wallet.notes.entry_modified(place))?) }

    async fn delete(&self) -> Result<OwnedObjectPath> {
        self.home.tell(self.change(|_, wallet| wallet.remove(&self.path, self.number))?).await;
        Ok(nothing())
    }

    fn get_secret(&self, session: ObjectPath<'_>, #[zbus(header)] header: Header<'_>) -> Result<(Secret,)> {
        let key = key(&self.home, &session, &sender(&header)?)?;
        Ok((self.with(|_, wallet| secret(wallet, self.number, &key, &session))??,))
    }

    async fn set_secret(&self, secret: Secret, #[zbus(header)] header: Header<'_>) -> Result<()> {
        let (session, start, hidden, kind) = secret;
        let bytes = key(&self.home, &session, &sender(&header)?)?.show(&start, &hidden).map_err(|e| Refusal(WRONG, format!("{e:#}")))?;
        let about = self.with(|place, wallet| wallet.notes.about(place))?;
        let entry = safe::to_entry(&bytes, &kind, &about).map_err(|e| Refusal(WRONG, format!("{e:#}")))?;
        self.home.tell(self.change(|_, wallet| Ok(wallet.put(&self.path, Some(self.number), "", Some(&kind), &about, entry)?.1))?).await;
        Ok(())
    }
}

/// A question that comes when the program is ready for it
struct Prompt {
    home: Home,
    path: String,
    owner: OwnedUniqueName,
    task: Task,
    has_started: AtomicBool,
    /// When we are off the bus, because the program doesn't want to know any more or is gone, the other one hears it.
    _wanted: Sender<()>,
    over: Receiver<()>,
}

impl Prompt {
    fn check(&self, header: &Header<'_>) -> Result<()> { if sender(header)? == self.owner { Ok(()) } else { Err(no_object(&self.path)) } }

    async fn complete(home: &Home, path: &str, owner: &OwnedUniqueName, is_dismissed: bool, result: Value<'_>) {
        // Only once
        if locked(&home.guests).prompts.remove(path).is_none() {
            return;
        }
        if let Err(e) = home.bus.emit_signal(Some(owner), path, "org.freedesktop.Secret.Prompt", "Completed", &(is_dismissed, result)).await {
            eprintln!("{owner} doesn't hear the answer: {e}");
        }
        let _ = home.bus.object_server().remove::<Self, _>(path).await;
    }

    /// Some programs wait for good if there's no path in it.
    fn no(task: &Task) -> Value<'static> { if matches!(task, Task::Create(..)) { Value::new(nothing()) } else { Value::new(vec![nothing()]) } }

    async fn work(home: &Home, task: &Task) -> anyhow::Result<Option<Value<'static>>> {
        match task {
            Task::Unlock(objects, wallets) => {
                for name in wallets {
                    if !home.open(name).await {
                        return Ok(None);
                    }
                }
                Ok(Some(Value::new(objects.clone())))
            }
            Task::Create(label, alias) => {
                let there: BTreeSet<String> = home.safe().names().into_iter().collect();
                let default = house::default_wallet();
                // Somebody else could have asked for it at the same time.
                if let Some((wallet, path)) = known_as(home, alias) {
                    return Ok(home.open(&wallet).await.then(|| Value::new(path)));
                }
                // Programs have many names for the first one, but the login only opens the one that it knows.
                let name = if alias == DEFAULT && !there.contains(&default) { default } else { names::free(label, |n| there.contains(n)) };
                if !home.open(&name).await {
                    return Ok(None);
                }
                if !alias.is_empty() {
                    keep_alias(home, alias, &name).await?;
                }
                let path = home.safe().path(&name).map(collection).context("it's gone again")?;
                Ok(Some(Value::new(path)))
            }
        }
    }
}

#[interface(name = "org.freedesktop.Secret.Prompt")]
impl Prompt {
    async fn prompt(&self, _window: &str, #[zbus(header)] header: Header<'_>) -> Result<()> {
        self.check(&header)?;
        if self.has_started.swap(true, Ordering::Relaxed) {
            return Ok(());
        }
        let (home, path, owner, task) = (self.home.clone(), self.path.clone(), self.owner.clone(), self.task.clone());
        let over = self.over.clone();
        self.home.bus.executor().spawn(async move {
            let work = async {
                Self::work(&home, &task).await.unwrap_or_else(|e| {
                    eprintln!("no answer for {owner}: {e:#}");
                    None
                })
            };
            let over = async {
                let _ = over.recv().await;
                None
            };
            let result = future::or(work, over).await;
            let is_dismissed = result.is_none();
            Self::complete(&home, &path, &owner, is_dismissed, result.unwrap_or_else(|| Self::no(&task))).await;
        }, "a question").detach();
        Ok(())
    }

    async fn dismiss(&self, #[zbus(header)] header: Header<'_>) -> Result<()> {
        self.check(&header)?;
        Self::complete(&self.home, &self.path, &self.owner, true, Self::no(&self.task)).await;
        Ok(())
    }

    #[zbus(signal)]
    async fn completed(emitter: &SignalEmitter<'_>, dismissed: bool, result: Value<'_>) -> zbus::Result<()>;
}
