// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A service that only has objects with properties, all of them made up.
use super::Bus;
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use zbus::Message;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::zvariant::{DynamicType, ObjectPath, StructureBuilder, Value};

pub type Properties = BTreeMap<String, Value<'static>>;
/// By path and interface.
pub type Objects = BTreeMap<String, BTreeMap<String, Properties>>;

/// Properties, from pairs.
pub fn properties<const N: usize>(all: [(&str, Value<'static>); N]) -> Properties { all.into_iter().map(|(k, v)| (k.into(), v)).collect() }

pub struct Pretend {
    pub bus: Connection,
    root: String,
    objects: Arc<Mutex<Objects>>,
}

impl Pretend {
    /// `getters` are methods that return a property: names of both.
    pub fn new(bus: &Bus, service: &str, root: &str, getters: &'static [(&str, &str)], objects: Objects) -> Result<Self> { Self::with(bus, service, root, getters, objects, |_| false) }

    /// `other` says whether somebody else answers this.
    pub fn with(bus: &Bus, service: &str, root: &str, getters: &'static [(&str, &str)], objects: Objects, other: impl Fn(&Message) -> bool + Send + 'static) -> Result<Self> {
        let (bus, objects) = (bus.connect()?, Arc::new(Mutex::new(objects)));
        let messages = MessageIterator::from(&bus);
        let (me, all, root) = (bus.clone(), objects.clone(), root.to_owned());
        let answers = root.clone();
        thread::spawn(move || {
            for message in messages.flatten().filter(|m| m.message_type() == Type::MethodCall && !other(m)) {
                let objects = all.lock().unwrap_or_else(PoisonError::into_inner);
                if answer(&me, &message, &objects, &answers, getters).is_err() {
                    let _ = me.reply_error(&message.header(), "org.freedesktop.DBus.Error.UnknownMethod", &"there is no such thing");
                }
            }
        });
        bus.request_name(service)?;
        Ok(Self { bus, root, objects })
    }

    pub fn objects(&self) -> MutexGuard<'_, Objects> { self.objects.lock().unwrap_or_else(PoisonError::into_inner) }

    pub fn signal(&self, path: &str, interface: &str, member: &str, body: &(impl serde::Serialize + DynamicType)) -> Result<()> {
        Ok(self.bus.emit_signal(None::<&str>, path, interface, member, body)?)
    }

    pub fn set(&self, path: &str, interface: &str, key: &str, value: impl Into<Value<'static>>) -> Result<()> {
        let value = value.into();
        let changes = BTreeMap::from([(key, value.try_clone()?)]);
        self.objects().get_mut(path).and_then(|o| o.get_mut(interface)).context("no such object")?.insert(key.into(), value);
        self.signal(path, "org.freedesktop.DBus.Properties", "PropertiesChanged", &(interface, changes, Vec::<String>::new()))
    }

    /// A new object, or more interfaces for an old one.
    pub fn add(&self, path: &str, interfaces: BTreeMap<String, Properties>) -> Result<()> {
        self.signal(&self.root, "org.freedesktop.DBus.ObjectManager", "InterfacesAdded", &{
            self.objects().entry(path.into()).or_default().extend(copy(&interfaces)?);
            (ObjectPath::try_from(path)?, interfaces)
        })
    }

    pub fn remove(&self, path: &str) -> Result<()> {
        let interfaces: Vec<String> = self.objects().remove(path).context("no such object")?.into_keys().collect();
        self.signal(&self.root, "org.freedesktop.DBus.ObjectManager", "InterfacesRemoved", &(ObjectPath::try_from(path)?, interfaces))
    }
}

fn copy(all: &BTreeMap<String, Properties>) -> Result<BTreeMap<String, Properties>> {
    all.iter().map(|(i, p)| Ok((i.clone(), p.iter().map(|(k, v)| Ok((k.clone(), v.try_clone()?))).collect::<Result<_>>()?))).collect()
}

fn answer(bus: &Connection, message: &Message, objects: &Objects, root: &str, getters: &[(&str, &str)]) -> Result<()> {
    let (header, body) = (message.header(), message.body());
    let (path, member) = (header.path().context("no path")?.as_str(), header.member().context("no member")?.as_str());
    let object = objects.get(path);
    // Qt leaves the interface empty when any of them will do.
    let find = |interface: &str, key: &str| object?.iter().filter(|(i, _)| interface.is_empty() || *i == interface).find_map(|(_, p)| p.get(key));
    match member {
        "Introspect" => {
            let interfaces: String = object.into_iter().flat_map(|o| o.keys()).map(|i| format!("<interface name=\"{i}\"></interface>")).collect();
            let start = format!("{}/", path.trim_end_matches('/'));
            let mut inside: Vec<&str> = objects.keys().filter_map(|p| p.strip_prefix(&start)?.split('/').next()).collect();
            inside.dedup();
            let inside: String = inside.into_iter().map(|n| format!("<node name=\"{n}\"/>")).collect();
            bus.reply(&header, &format!("<node>{interfaces}{inside}</node>"))?;
        }
        "GetManagedObjects" if path == root => {
            let all = objects.iter().filter(|(p, _)| p.starts_with(root)).map(|(p, o)| Ok((ObjectPath::try_from(&**p)?, o))).collect::<Result<BTreeMap<_, _>>>()?;
            bus.reply(&header, &(all,))?;
        }
        "GetAll" => {
            let interface: String = body.deserialize()?;
            bus.reply(&header, &object.and_then(|o| o.get(&interface)).context("no such interface")?)?;
        }
        "Get" => {
            let (interface, key): (String, String) = body.deserialize()?;
            bus.reply(&header, &find(&interface, &key).context("no such property")?)?;
        }
        "Set" => bus.reply(&header, &())?,
        _ => {
            let key = getters.iter().find(|(name, _)| *name == member).context("no such method")?.1;
            let value = find("", key).context("nothing to return")?.try_clone()?;
            bus.reply(&header, &StructureBuilder::new().append_field(value).build()?)?;
        }
    }
    Ok(())
}
