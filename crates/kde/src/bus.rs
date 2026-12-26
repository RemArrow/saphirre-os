// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Objects of other services, with their properties.
use anyhow::Result;
use async_io::Timer;
use futures_lite::{StreamExt, future, stream};
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;
use zbus::fdo::DBusProxy;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream, message};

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
        let owners = DBusProxy::new(bus).await?.receive_name_owner_changed_with_args(&[(0, service)]).await?;
        let mut all = owners.filter_map(|c| c.args().is_ok_and(|a| a.new_owner().is_some()).then_some(())).boxed();
        for rule in rules {
            all = stream::or(all, MessageStream::for_match_rule(rule, bus, None).await?.map(|_| ())).boxed();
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
