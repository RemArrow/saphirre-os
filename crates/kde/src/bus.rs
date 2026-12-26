// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Objects of other services, with their properties.
use crate::service;
use anyhow::{Context, Result};
use async_io::Timer;
use futures_lite::{StreamExt, future, stream};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use zbus::fdo::DBusProxy;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::names::{BusName, OwnedUniqueName};
use zbus::{Connection, MatchRule, Message, message};

pub type Properties = BTreeMap<String, OwnedValue>;
/// By path and interface.
pub type Objects = BTreeMap<String, BTreeMap<String, Properties>>;

pub fn text(p: &Properties, key: &str) -> String { p.get(key).and_then(|v| v.downcast_ref::<&str>().ok()).unwrap_or_default().into() }

pub fn number(p: &Properties, key: &str) -> f64 {
    p.get(key).and_then(|v| match &**v {
        Value::F64(n) => Some(*n),
        Value::I32(n) => Some((*n).into()),
        Value::U32(n) => Some((*n).into()),
        Value::I64(n) => Some(*n as f64),
        Value::U64(n) => Some(*n as f64),
        Value::U8(n) => Some((*n).into()),
        _ => None,
    }).unwrap_or(0.)
}

pub fn yes(p: &Properties, key: &str) -> bool { p.get(key).and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(false) }

/// The path of another object, if there is one.
pub fn path(p: &Properties, key: &str) -> Option<String> { p.get(key).and_then(|v| v.downcast_ref::<&ObjectPath>().ok()).map(|p| p.as_str().to_owned()).filter(|p| p != "/") }

pub fn list<T: TryFrom<OwnedValue>>(p: &Properties, key: &str) -> Vec<T>
where
    Vec<T>: TryFrom<OwnedValue>,
{
    p.get(key).and_then(|v| v.try_clone().ok()?.try_into().ok()).unwrap_or_default()
}

/// Texts that end with a zero.
pub fn bytes(b: &[u8]) -> String { String::from_utf8_lossy(b.strip_suffix(b"\0").unwrap_or(b)).into() }

pub async fn properties(bus: &Connection, service: &str, object: &str, interface: &str) -> Result<Properties> {
    Ok(bus.call_method(Some(service), object, Some("org.freedesktop.DBus.Properties"), "GetAll", &interface).await?.body().deserialize()?)
}

pub async fn objects(bus: &Connection, service: &str, root: &str) -> Result<Objects> {
    let reply = bus.call_method(Some(service), root, Some("org.freedesktop.DBus.ObjectManager"), "GetManagedObjects", &()).await?;
    let all: HashMap<OwnedObjectPath, BTreeMap<String, Properties>> = reply.body().deserialize()?;
    Ok(all.into_iter().map(|(path, interfaces)| (path.as_str().to_owned(), interfaces)).collect())
}

/// Tells that something is different now, but not what.
pub struct Changes(stream::Boxed<()>);

impl Changes {
    /// Of properties with one of these interfaces, and everything that the service itself says.
    pub async fn new(bus: &Connection, service: &'static str, interfaces: &[&str], root: &str) -> Result<Self> {
        let rule = || MatchRule::builder().msg_type(message::Type::Signal).sender(service);
        let mut rules = vec![rule()?.path(root)?.build()];
        for i in interfaces {
            rules.push(rule()?.interface("org.freedesktop.DBus.Properties")?.member("PropertiesChanged")?.arg(0, *i)?.build());
        }
        // After a new start, everything can be different.
        let owners = service::owners(bus, &[(0, service)]).await?;
        let mut all = owners.filter_map(|c| c.args().is_ok_and(|a| a.new_owner().is_some()).then_some(())).boxed();
        for rule in rules {
            all = stream::or(all, service::listen(bus, rule).await?.map(|_| ())).boxed();
        }
        Ok(Self(all))
    }

    /// Several of them within a moment count as one.
    pub async fn next(&mut self) {
        if self.0.next().await.is_none() {
            // The bus is gone, and so are we.
            future::pending::<()>().await;
        }
        Timer::after(Duration::from_millis(100)).await;
        while let Some(Some(())) = future::poll_once(self.0.next()).await {}
    }
}

/// Before a service is asked again that didn't answer
const SHORT: Duration = Duration::from_secs(1);
const LONG: Duration = Duration::from_mins(1);

#[derive(Default)]
pub struct Known {
    /// Whether the service runs, and has said what it has
    pub is_there: bool,
    /// Which one that was. After a new start, it's another one.
    pub owner: Option<OwnedUniqueName>,
    pub objects: Objects,
}

/// All objects of a service, which we follow without asking again.
pub struct Tree {
    bus: Connection,
    service: &'static str,
    root: &'static str,
    /// How long it takes from its name to its objects
    pause: Duration,
    owner: Option<OwnedUniqueName>,
    is_new: bool,
    /// It didn't say what it has. When to ask again, and how long to wait after that.
    again: Option<(Instant, Duration)>,
    owners: service::Owners,
    signals: stream::Boxed<zbus::Result<Message>>,
    known: Arc<Mutex<Known>>,
}

impl Tree {
    /// Knows nothing before the first `next`.
    pub async fn new(bus: &Connection, service: &'static str, root: &'static str, pause: Duration) -> Result<Self> {
        let daemon = DBusProxy::new(bus).await?;
        let owners = service::owners(bus, &[(0, service)]).await?;
        // With one rule for each kind, an object could come after what is new about it.
        let signals = service::listen(bus, MatchRule::builder().msg_type(message::Type::Signal).sender(service)?.build()).await?.boxed();
        let owner = daemon.get_name_owner(BusName::try_from(service)?).await.ok();
        Ok(Self { bus: bus.clone(), service, root, pause, owner, is_new: true, again: None, owners, signals, known: Arc::default() })
    }

    pub fn known(&self) -> Arc<Mutex<Known>> { self.known.clone() }

    fn change(&self) -> MutexGuard<'_, Known> { self.known.lock().unwrap_or_else(PoisonError::into_inner) }

    /// Waits until something is different. Whoever stops waiting doesn't miss anything.
    pub async fn next(&mut self) -> Result<()> {
        loop {
            if self.is_new {
                let mut new = Known::default();
                let wait = self.again.map_or(SHORT, |(_, wait)| wait);
                if self.owner.is_some() {
                    Timer::after(self.pause).await;
                    match objects(&self.bus, self.service, self.root).await {
                        Ok(objects) => (new, self.again) = (Known { is_there: true, owner: self.owner.clone(), objects }, None),
                        Err(e) => {
                            eprintln!("{} doesn't say what it has: {e:#}", self.service);
                            self.again = Some((Instant::now() + wait, (wait * 2).min(LONG)));
                        }
                    }
                }
                self.is_new = false;
                *self.change() = new;
                return Ok(());
            }
            let owner = async { self.owners.next().await.map(Ok) };
            let signal = async { self.signals.next().await.map(Err) };
            let news = async { future::or(owner, signal).await.context("the bus is gone").map(Some) };
            let late = async {
                _ = self.again.map_or_else(Timer::never, |(at, _)| Timer::at(at)).await;
                Ok(None)
            };
            let Some(news) = future::or(news, late).await? else {
                self.is_new = true;
                continue;
            };
            match news {
                Ok(change) => {
                    self.owner = change.args()?.new_owner().as_ref().map(|o| o.to_owned().into());
                    (self.is_new, self.again) = (true, None);
                }
                Err(message) => {
                    let message = message?;
                    let is_ours = message.header().sender().is_some_and(|s| self.owner.as_ref().is_some_and(|o| o == s));
                    if is_ours && self.apply(&message).unwrap_or(false) {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// Whether that made a difference
    fn apply(&self, message: &Message) -> Result<bool> {
        let (header, body) = (message.header(), message.body());
        let mut known = self.change();
        let is_root = header.path().is_some_and(|p| p == self.root);
        match (header.interface().map_or("", |i| i.as_str()), header.member().map_or("", |m| m.as_str())) {
            ("org.freedesktop.DBus.Properties", "PropertiesChanged") => {
                let (interface, new, gone): (String, Properties, Vec<String>) = body.deserialize()?;
                let Some(all) = header.path().and_then(|p| known.objects.get_mut(p.as_str())?.get_mut(&interface)) else { return Ok(false) };
                all.retain(|k, _| !gone.contains(k));
                all.extend(new);
            }
            ("org.freedesktop.DBus.ObjectManager", "InterfacesAdded") if is_root => {
                let (path, interfaces): (OwnedObjectPath, BTreeMap<String, Properties>) = body.deserialize()?;
                known.objects.entry(path.as_str().into()).or_default().extend(interfaces);
            }
            ("org.freedesktop.DBus.ObjectManager", "InterfacesRemoved") if is_root => {
                let (path, interfaces): (OwnedObjectPath, Vec<String>) = body.deserialize()?;
                let Some(object) = known.objects.get_mut(path.as_str()) else { return Ok(false) };
                object.retain(|k, _| !interfaces.contains(k));
                if object.is_empty() {
                    known.objects.remove(path.as_str());
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
