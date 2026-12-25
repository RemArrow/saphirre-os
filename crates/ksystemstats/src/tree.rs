// SPDX-FileCopyrightText: 2019 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2019-2020 Arjen Hiemstra <ahiemstra@heimr.nl>
// SPDX-FileCopyrightText: 2020 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! All sensors, and who wants to know which of them.
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::mem::take;
use zbus::zvariant::{self, Type};

/// Kinds of values, in Qt's numbers. Not every sensor says.
pub const ULONG: u32 = 5;
pub const DOUBLE: u32 = 6;
pub const INT: u32 = 2;
pub const TEXT: u32 = 10;

#[derive(Clone, Copy, Default)]
pub enum Unit {
    #[default]
    Unknown = -1,
    Number = 0,
    Byte = 100,
    ByteRate = 200,
    MegaHertz = 302,
    Time = 402,
    BitRate = 500,
    Volt = 600,
    Watt = 700,
    WattHour = 800,
    Ampere = 900,
    Celsius = 1000,
    Percent = 1002,
    Rpm = 1004,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i32),
    UInt(u32),
    Long(i64),
    ULong(u64),
    Double(f64),
    Text(String),
}

impl Value {
    pub fn number(&self) -> f64 {
        match self {
            Self::Int(n) => (*n).into(),
            Self::UInt(n) => (*n).into(),
            Self::Long(n) => *n as f64,
            Self::ULong(n) => *n as f64,
            Self::Double(n) => *n,
            Self::Text(_) => 0.,
        }
    }

    pub fn send(self) -> zvariant::Value<'static> {
        match self {
            Self::Int(n) => n.into(),
            Self::UInt(n) => n.into(),
            Self::Long(n) => n.into(),
            Self::ULong(n) => n.into(),
            Self::Double(n) => n.into(),
            Self::Text(t) => t.into(),
        }
    }

    /// Of the same kind as this one.
    fn plus(self, other: &Self) -> Self {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => Self::Int(a.wrapping_add(*b)),
            (Self::Long(a), Self::Long(b)) => Self::Long(a.wrapping_add(*b)),
            (Self::ULong(a), Self::ULong(b)) => Self::ULong(a.wrapping_add(*b)),
            (a, b) => Self::Double(a.number() + b.number()),
        }
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self { Self::Text(text) }
}

impl From<f64> for Value {
    fn from(number: f64) -> Self { Self::Double(number) }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Type)]
pub struct Info {
    pub name: String,
    pub short: String,
    pub description: String,
    pub kind: u32,
    pub unit: i32,
    pub min: f64,
    pub max: f64,
}

pub type Id = usize;

#[derive(Clone, Copy)]
pub enum How {
    Add,
    Average,
    Least,
    Most,
}

/// Where a value comes from.
#[derive(Clone, Copy, Default)]
pub enum Source {
    #[default]
    Measured,
    /// How much of its maximum another sensor has.
    Percent(Id),
    /// The same sensor of all other objects next to this one.
    All(How, &'static str),
}

#[derive(Default)]
pub struct New<'a> {
    pub id: &'a str,
    pub name: String,
    pub short: String,
    pub description: String,
    /// The name of the object comes before that of the sensor.
    pub prefix: bool,
    pub kind: u32,
    pub unit: Unit,
    pub min: f64,
    pub max: f64,
    /// The maximum is the value of another one.
    pub max_of: Option<Id>,
    /// The value while nobody looks.
    pub rest: Option<Value>,
    pub source: Source,
}

struct Sensor {
    path: String,
    name: String,
    prefix: bool,
    info: Info,
    max_of: Option<Id>,
    rest: Option<Value>,
    source: Source,
    value: Option<Value>,
    wanted: bool,
    /// Measured or described anew since the last frame.
    fresh: bool,
    changed: bool,
}

struct Object {
    name: String,
    /// Not part of the sum of all.
    apart: bool,
    sensors: BTreeMap<String, Id>,
}

/// What one client gets.
pub struct Frame {
    pub client: String,
    pub values: Vec<(String, zvariant::Value<'static>)>,
    pub infos: BTreeMap<String, Info>,
}

#[derive(Default)]
pub struct Tree {
    containers: BTreeMap<String, String>,
    objects: BTreeMap<String, Object>,
    sensors: Vec<Option<Sensor>>,
    clients: BTreeMap<String, BTreeSet<String>>,
    /// Sensors that came (true) or went.
    news: Vec<(bool, String)>,
    /// Everything is wanted, as long as it doesn't take a program.
    pub first: bool,
}

impl Tree {
    pub fn container(&mut self, id: &str, name: String) { self.containers.insert(id.into(), name); }

    /// False if there is one already.
    pub fn object(&mut self, path: &str, name: &str) -> bool {
        if self.objects.contains_key(path) {
            return false;
        }
        self.objects.insert(path.into(), Object { name: name.into(), apart: false, sensors: BTreeMap::new() });
        true
    }

    /// Leave it out of the sum of all.
    pub fn set_apart(&mut self, path: &str) {
        if let Some(o) = self.objects.get_mut(path) {
            o.apart = true;
        }
    }

    pub fn add(&mut self, object: &str, new: New) -> Id {
        let id = self.sensors.iter().position(Option::is_none).unwrap_or(self.sensors.len());
        let path = format!("{object}/{}", new.id);
        let o = self.objects.get_mut(object).expect("sensors belong to an object");
        let info = Info {
            name: if new.prefix { format!("{} {}", o.name, new.name) } else { new.name.clone() },
            short: new.short, description: new.description, kind: new.kind, unit: new.unit as i32, min: new.min, max: new.max,
        };
        o.sensors.insert(new.id.into(), id);
        self.news.push((true, path.clone()));
        let sensor = Sensor {
            path, name: new.name, prefix: new.prefix, info, max_of: new.max_of, value: new.rest.clone(), rest: new.rest, source: new.source,
            wanted: false, fresh: false, changed: false,
        };
        if id == self.sensors.len() {
            self.sensors.push(None);
        }
        self.sensors[id] = Some(sensor);
        id
    }

    pub fn remove(&mut self, object: &str) {
        for (_, id) in self.objects.remove(object).map(|o| o.sensors).unwrap_or_default() {
            if let Some(s) = self.sensors[id].take() {
                self.news.push((false, s.path));
            }
        }
    }

    pub fn rename(&mut self, object: &str, name: &str) {
        let Some(o) = self.objects.get_mut(object).filter(|o| o.name != name) else { return };
        o.name = name.into();
        for &id in o.sensors.values() {
            if let Some(s) = self.sensors[id].as_mut().filter(|s| s.prefix) {
                s.info.name = format!("{name} {}", s.name);
                s.changed = true;
            }
        }
    }

    fn sensor(&self, id: Id) -> Option<&Sensor> { self.sensors.get(id)?.as_ref() }

    pub fn put(&mut self, id: Id, value: Option<Value>) {
        if let Some(s) = self.sensors.get_mut(id).and_then(Option::as_mut) {
            s.fresh = true;
            s.value = value;
        }
    }

    pub fn set(&mut self, id: Id, value: impl Into<Value>) { self.put(id, Some(value.into())); }

    pub fn set_max(&mut self, id: Id, max: f64) {
        if let Some(s) = self.sensors.get_mut(id).and_then(Option::as_mut).filter(|s| s.info.max != max) {
            s.info.max = max;
            s.changed = true;
        }
    }

    pub fn set_min(&mut self, id: Id, min: f64) {
        if let Some(s) = self.sensors.get_mut(id).and_then(Option::as_mut).filter(|s| s.info.min != min) {
            s.info.min = min;
            s.changed = true;
        }
    }

    pub fn wanted(&self, ids: &[Id]) -> bool { self.first || self.subscribed(ids) }

    pub fn subscribed(&self, ids: &[Id]) -> bool { ids.iter().any(|&id| self.sensor(id).is_some_and(|s| s.wanted)) }

    pub fn idle(&self) -> bool { !self.sensors.iter().flatten().any(|s| s.wanted) }

    pub fn find(&self, path: &str) -> Option<Id> {
        let (object, sensor) = path.rsplit_once('/')?;
        self.objects.get(object)?.sensors.get(sensor).copied()
    }

    /// The same sensor of the other objects.
    fn parts(&self, id: Id, name: &str) -> impl Iterator<Item = Id> {
        let place = self.sensor(id).and_then(|s| s.path.split_once('/')).map_or("", |(container, _)| container);
        let inside = move |path: &str| path.strip_prefix(place).is_some_and(|rest| rest.starts_with('/') && rest != "/all");
        self.objects.iter().filter(move |(path, o)| !o.apart && inside(path)).filter_map(move |(_, o)| o.sensors.get(name).copied())
    }

    pub fn value(&self, id: Id) -> Option<Value> {
        let s = self.sensor(id)?;
        match s.source {
            Source::Measured => s.value.clone(),
            Source::Percent(of) => {
                let (value, max) = (self.value(of)?.number(), self.sensor(of)?.info.max);
                Some(Value::Double(if max > 0. { value / max * 100. } else { 0. }))
            }
            Source::All(how, name) => {
                let mut count = 0;
                let all = self.parts(id, name).inspect(|_| count += 1).filter_map(|p| self.value(p));
                match how {
                    How::Add => all.reduce(|a, b| a.plus(&b)),
                    How::Least => all.map(|v| v.number()).reduce(f64::min).map(Value::Double),
                    How::Most => all.map(|v| v.number()).reduce(f64::max).map(Value::Double),
                    How::Average => {
                        let sum: f64 = all.map(|v| v.number()).sum();
                        (count > 0).then(|| Value::Double(sum / f64::from(count)))
                    }
                }
            }
        }
    }

    fn info(&self, id: Id) -> Option<Info> { self.sensor(id).map(|s| s.info.clone()) }

    /// Everything there is. Containers and objects only have a name.
    pub fn all(&self) -> BTreeMap<String, Info> {
        let named = |(path, name): (&String, &String)| (path.clone(), Info { name: name.clone(), unit: Unit::Unknown as i32, ..Info::default() });
        let mut all: BTreeMap<_, _> = self.containers.iter().chain(self.objects.iter().map(|(p, o)| (p, &o.name))).map(named).collect();
        all.extend(self.sensors.iter().flatten().map(|s| (s.path.clone(), s.info.clone())));
        all
    }

    pub fn infos(&self, paths: Vec<String>) -> BTreeMap<String, Info> { paths.into_iter().filter_map(|p| Some((self.info(self.find(&p)?)?, p))).map(|(i, p)| (p, i)).collect() }

    pub fn values(&self, paths: Vec<String>) -> Vec<(String, zvariant::Value<'static>)> {
        paths.into_iter().filter_map(|p| Some((self.value(self.find(&p)?)?.send(), p))).map(|(v, p)| (p, v)).collect()
    }

    /// The clients stay until they are gone, even when they want nothing. Their wishes also hold for sensors that come later.
    pub fn subscribe(&mut self, client: &str, paths: Vec<String>) {
        self.clients.entry(client.into()).or_default().extend(paths);
        self.settle();
    }

    pub fn unsubscribe(&mut self, client: &str, paths: &[String]) {
        if let Some(c) = self.clients.get_mut(client) {
            c.retain(|p| !paths.contains(p));
        }
        self.settle();
    }

    /// True if it was the last one.
    pub fn leave(&mut self, client: &str) -> bool {
        self.clients.remove(client);
        self.settle();
        self.clients.is_empty()
    }

    /// Find out what is wanted, and what of that depends on others.
    pub fn settle(&mut self) {
        let mut open: Vec<Id> = self.clients.values().flatten().filter_map(|p| self.find(p)).collect();
        let mut wanted = vec![false; self.sensors.len()];
        while let Some(id) = open.pop() {
            let Some(s) = self.sensor(id).filter(|_| !wanted[id]) else { continue };
            wanted[id] = true;
            open.extend(s.max_of);
            match s.source {
                Source::Measured => {}
                Source::Percent(of) => open.push(of),
                Source::All(_, name) => open.extend(self.parts(id, name)),
            }
        }
        for (s, wanted) in self.sensors.iter_mut().zip(wanted) {
            let Some(s) = s else { continue };
            if s.wanted && !wanted && s.rest.is_some() {
                s.value = s.rest.clone();
            }
            s.wanted = wanted;
        }
    }

    pub fn news(&mut self) -> Vec<(bool, String)> { take(&mut self.news) }

    fn fresh(&self, id: Id) -> bool {
        self.sensor(id).is_some_and(|s| match s.source {
            Source::Measured => s.fresh,
            Source::Percent(of) => self.fresh(of) || self.sensor(of).is_some_and(|s| s.changed),
            Source::All(_, name) => self.parts(id, name).any(|p| self.fresh(p)),
        })
    }

    /// What is new for whom.
    pub fn frame(&mut self) -> Vec<Frame> {
        for id in 0..self.sensors.len() {
            if let Some(max) = self.sensor(id).and_then(|s| self.value(s.max_of?)) {
                self.set_max(id, max.number());
            }
        }
        let frames = self.clients.iter().map(|(client, paths)| {
            let mut frame = Frame { client: client.clone(), values: Vec::new(), infos: BTreeMap::new() };
            for (path, id) in paths.iter().filter_map(|p| Some((p, self.find(p)?))) {
                if let Some(value) = Some(id).filter(|&id| self.fresh(id)).and_then(|id| self.value(id)) {
                    frame.values.push((path.clone(), value.send()));
                }
                if let Some(s) = self.sensor(id).filter(|s| s.changed) {
                    frame.infos.insert(path.clone(), s.info.clone());
                }
            }
            frame
        }).collect();
        for s in self.sensors.iter_mut().flatten() {
            (s.fresh, s.changed) = (false, false);
        }
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(paths: &[&str]) -> Vec<String> { paths.iter().map(ToString::to_string).collect() }

    fn values(t: &mut Tree) -> Vec<(String, f64)> {
        t.frame().into_iter().flat_map(|f| f.values).map(|(p, v)| (p, f64::try_from(&v).or_else(|_| u64::try_from(&v).map(|n| n as f64)).unwrap_or(-1.))).collect()
    }

    /// Two disks, one that doesn't count, and all of them.
    fn disks() -> (Tree, [Id; 6]) {
        let mut t = Tree::default();
        t.container("disk", "Disks".into());
        let mut ids = Vec::new();
        for name in ["a", "b", "c"] {
            let path = format!("disk/{name}");
            assert!(t.object(&path, name) && !t.object(&path, "again"));
            let total = t.add(&path, New { id: "total", unit: Unit::Byte, ..New::default() });
            let used = t.add(&path, New { id: "used", name: "Used".into(), prefix: true, max_of: Some(total), rest: Some(Value::ULong(0)), ..New::default() });
            t.add(&path, New { id: "percent", source: Source::Percent(used), max: 100., ..New::default() });
            ids.extend([total, used]);
        }
        t.set_apart("disk/c");
        t.object("disk/all", "All");
        let total = t.add("disk/all", New { id: "total", source: Source::All(How::Add, "total"), ..New::default() });
        let used = t.add("disk/all", New { id: "used", source: Source::All(How::Add, "used"), max_of: Some(total), ..New::default() });
        t.add("disk/all", New { id: "percent", source: Source::Percent(used), ..New::default() });
        t.add("disk/all", New { id: "most", source: Source::All(How::Most, "used"), ..New::default() });
        t.add("disk/all", New { id: "average", source: Source::All(How::Average, "used"), ..New::default() });
        (t, ids.try_into().unwrap())
    }

    #[test]
    fn sums_and_what_they_need() {
        let (mut t, [ta, ua, tb, ub, tc, uc]) = disks();
        assert!(t.idle());
        t.subscribe(":1", paths(&["disk/all/percent", "disk/all/most", "disk/all/average", "nothing", "disk/nothing/used"]));
        assert_eq!([ta, ua, tb, ub, tc, uc].map(|id| t.wanted(&[id])), [true, true, true, true, false, false]);
        for (id, n) in [(ta, 100), (ua, 10), (tb, 300), (ub, 30), (tc, 9000), (uc, 9000)] {
            t.set(id, Value::ULong(n));
        }
        assert_eq!(values(&mut t), [("disk/all/average".into(), 20.), ("disk/all/most".into(), 30.), ("disk/all/percent".into(), 10.)]);
        assert!(values(&mut t).is_empty(), "nothing new");
        t.set(tb, Value::ULong(100));
        assert_eq!(values(&mut t), [("disk/all/percent".into(), 20.)], "a new maximum is a new share");
    }

    #[test]
    fn nobody_looks() {
        let (mut t, [_, ua, ..]) = disks();
        t.subscribe(":1", paths(&["disk/a/used"]));
        t.subscribe(":2", paths(&["disk/a/used", "disk/a/used"]));
        t.set(ua, Value::ULong(5));
        assert!(!t.leave(":1") && t.value(ua) == Some(Value::ULong(5)));
        t.unsubscribe(":2", &paths(&["disk/a/used"]));
        assert!(t.idle() && t.value(ua) == Some(Value::ULong(0)));
        assert!(!t.leave(":3") && t.leave(":2"));
    }

    #[test]
    fn come_and_go() {
        let (mut t, _) = disks();
        assert_eq!(t.news().len(), 14);
        t.subscribe(":1", paths(&["disk/a/used", "disk/all/used"]));
        t.rename("disk/a", "New");
        let frame = t.frame().remove(0);
        assert_eq!(frame.infos["disk/a/used"].name, "New Used");
        t.remove("disk/a");
        assert_eq!(t.news(), ["total", "used", "percent"].map(|n| (false, format!("disk/a/{n}"))).into_iter().collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>());
        assert!(t.find("disk/a/used").is_none() && t.value(t.find("disk/all/used").unwrap()) == Some(Value::ULong(0)));
        // The same disk again. The client didn't stop wanting it.
        t.object("disk/a", "a");
        let used = t.add("disk/a", New { id: "used", ..New::default() });
        t.settle();
        t.set(used, Value::ULong(7));
        assert_eq!(values(&mut t), [("disk/a/used".into(), 7.), ("disk/all/used".into(), 7.)]);
    }

    #[test]
    fn everything() {
        let (t, _) = disks();
        let all = t.all();
        assert_eq!((all.len(), all["disk"].name.as_str(), all["disk/a"].name.as_str(), all["disk/a/used"].name.as_str()), (19, "Disks", "a", "a Used"));
        assert_eq!((all["disk"].unit, t.infos(paths(&["disk/a/used", "disk/a", "x"])).len()), (-1, 1));
    }
}
