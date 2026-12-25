// SPDX-FileCopyrightText: 2020 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2010-2012 Lukáš Tinkl <ltinkl@redhat.com>, and the authors of Solid
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How full the disks are, and how fast they read and write. UDisks knows what they are.
use crate::source::Watched;
use crate::tree::{DOUBLE, How, Id, New, Source, TEXT, Tree, ULONG, Unit, Value};
use crate::words::{TITLE, say, title};
use anyhow::Result;
use saphirre_kde::bus::{Changes, Objects, list};
use saphirre_kde::disks::{self, Names, Object};
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;
use std::fs;
use zbus::Connection;

/// A part of a disk, or all of it.
#[derive(Clone, Debug, PartialEq)]
struct Volume {
    id: String,
    name: String,
    /// Like /dev/sda1.
    device: String,
    size: u64,
    /// Where its files are.
    place: Option<String>,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Files,
    /// Encrypted, or part of a group of disks. The files are in another volume.
    Container,
    /// Divided into others.
    Table,
}

/// Everything worth watching, in the order of the paths. Discs, sticks for cameras and images of them don't count.
fn volumes(all: &Objects, names: &Names, mounts: &str, home: &str) -> Vec<Volume> {
    let mut found: Vec<Volume> = Vec::new();
    let object = |path: Option<&str>| Object::new(all, path);
    for path in disks::blocks(all) {
        let block = object(Some(path));
        let (files, table, locked) = (block.is("Filesystem"), block.is("PartitionTable"), block.is("Encrypted"));
        let usage = block.text("IdUsage");
        let kind = if files { Kind::Files } else if table { Kind::Table } else if usage == "raid" || locked { Kind::Container } else { continue };
        if !(files || table || locked || block.is("Partition")) {
            continue;
        }
        let device = block.file("Device");
        let place = if locked { block.path("CleartextDevice").and_then(|p| object(Some(&p)).place(mounts)) } else { block.place(mounts) };
        if kind == Kind::Files {
            let file = block.file("BackingFile");
            let options: Vec<String> = list(block.with("UserspaceMountOptions"), "UserspaceMountOptions");
            let hidden = block.yes("HintIgnore") || options.iter().any(|o| o == "x-gdu.hide") || block.is("Swapspace") || (!file.is_empty() && !file.starts_with(home));
            if hidden || place.is_none() || found.iter().any(|v| v.place == place) {
                continue;
            }
        }
        let drive = object(block.path("Drive").as_deref());
        let media: Vec<String> = list(drive.with("MediaCompatibility"), "MediaCompatibility");
        if media.iter().any(|m| m.starts_with("optical_") || matches!(&**m, "floppy" | "flash_cf" | "flash_ms" | "flash_sm" | "flash_sd" | "flash_sdhc" | "flash_mmc" | "flash_sdxc")) {
            continue;
        }
        let first = |keys: [&str; 4]| keys.iter().map(|k| block.text(k)).find(|t| !t.is_empty());
        let id = first(["IdUUID", "HintName", "IdLabel", "Name"]).unwrap_or_else(|| device.rsplit('/').next().unwrap_or_default().into());
        found.push(Volume { id, name: names.name(&block, &drive), device, size: block.size(), place, kind });
    }
    found
}

struct Disk {
    volume: Volume,
    object: String,
    read: Id,
    write: Id,
    /// Total, used and free.
    space: Option<[Id; 3]>,
    before: Option<[u64; 2]>,
}

/// The short name is for places where the long one doesn't fit.
fn short(name: &str, short: &str) -> String { say(&format!("@title Short for '{name}'"), short) }

impl Disk {
    fn new(tree: &mut Tree, object: String, volume: Volume) -> Self {
        tree.add(&object, New { id: "name", name: title("Name"), short: say(TITLE, "Name"), kind: TEXT, rest: Some(volume.name.clone().into()), ..New::default() });
        let mut add = |id, name, brief, unit, kind| tree.add(&object, New {
            id, name: title(name), short: short(name, brief), prefix: true, unit, kind, rest: (kind == DOUBLE).then_some(Value::Int(0)),
            max: if matches!(id, "used" | "free") { volume.size as f64 } else { 0. }, ..New::default()
        });
        let total = add("total", "Total Space", "Total", Unit::Byte, ULONG);
        let read = add("read", "Read Rate", "Read", Unit::ByteRate, DOUBLE);
        let write = add("write", "Write Rate", "Write", Unit::ByteRate, DOUBLE);
        let space = (volume.kind != Kind::Table).then(|| [total, add("used", "Used Space", "Used", Unit::Byte, ULONG), add("free", "Free Space", "Free", Unit::Byte, ULONG)]);
        tree.set(total, Value::ULong(volume.size));
        for (id, name, of) in space.into_iter().flat_map(|[_, used, free]| [("usedPercent", "Percentage Used", used), ("freePercent", "Percentage Free", free)]) {
            tree.add(&object, New { id, name: title(name), prefix: true, unit: Unit::Percent, max: 100., source: Source::Percent(of), ..New::default() });
        }
        if volume.kind != Kind::Files {
            // What is inside counts already.
            tree.set_apart(&object);
        }
        Self { volume, object, read, write, space, before: None }
    }

    fn look(&self, tree: &mut Tree) {
        let (Some(ids), Some(place)) = (self.space, &self.volume.place) else { return };
        if !tree.wanted(&ids) {
            return;
        }
        // Some file systems don't say how big they are.
        if let Ok(s) = rustix::fs::statvfs(&**place) && s.f_blocks > 0 {
            let (all, free) = (s.f_blocks * s.f_frsize, s.f_bavail * s.f_frsize);
            for (id, n) in ids.into_iter().zip([all, all.saturating_sub(free), free]) {
                tree.set(id, Value::ULong(n));
            }
            tree.set_max(ids[1], all as f64);
            tree.set_max(ids[2], all as f64);
        }
    }
}

pub struct Disks {
    all: BTreeMap<String, Disk>,
    stats: Watched,
    last: Option<Instant>,
    names: Names,
}

impl Disks {
    pub fn new(tree: &mut Tree) -> Self {
        tree.container("disk", say("", "Disks"));
        tree.object("disk/all", &title("All Disks"));
        let mut add = |id, name, brief, unit, kind, max_of| tree.add("disk/all", New { id, name: title(name), short: short(name, brief), unit, kind, max_of, source: Source::All(How::Add, id), ..New::default() });
        let total = add("total", "Total Space", "Total", Unit::Byte, ULONG, None);
        let free = add("free", "Free Space", "Free", Unit::Byte, ULONG, Some(total));
        let used = add("used", "Used Space", "Used", Unit::Byte, ULONG, Some(total));
        add("read", "Read Rate", "Read", Unit::ByteRate, DOUBLE, None);
        add("write", "Write Rate", "Write", Unit::ByteRate, DOUBLE, None);
        for (id, name, brief, of) in [("freePercent", "Percentage Free", "Free", free), ("usedPercent", "Percentage Used", "Used", used)] {
            let short = say(&format!("@title, Short for `{name}"), brief);
            tree.add("disk/all", New { id, name: title(name), short, unit: Unit::Percent, max: 100., source: Source::Percent(of), ..New::default() });
        }
        Self { all: BTreeMap::new(), stats: Watched::new("/proc/diskstats"), last: None, names: Names::new() }
    }

    pub async fn changes(bus: &Connection) -> Result<Changes> { disks::changes(bus).await }

    pub async fn read(bus: &Connection) -> Result<Objects> { disks::objects(bus).await }

    pub fn change(&mut self, tree: &mut Tree, objects: &Objects) {
        let home = std::env::var("HOME").unwrap_or_default();
        let volumes = volumes(objects, &self.names, &fs::read_to_string("/proc/self/mountinfo").unwrap_or_default(), &home);
        // Only what is the same in every way stays.
        self.all.retain(|_, d| volumes.contains(&d.volume) || { tree.remove(&d.object); false });
        for volume in volumes {
            let object = format!("disk/{}", volume.id);
            // Two disks can have the same id, when files are on both.
            if !self.all.contains_key(&volume.device) && tree.object(&object, &volume.name) {
                self.all.insert(volume.device.clone(), Disk::new(tree, object, volume));
            }
        }
    }

    pub fn update(&mut self, tree: &mut Tree) {
        for d in self.all.values() {
            d.look(tree);
        }
        if !self.all.values().any(|d| tree.wanted(&[d.read, d.write])) {
            self.last = None;
            return;
        }
        let now = Instant::now();
        let time = self.last.replace(now).map(|last| (now - last).as_secs_f64());
        let counters: HashMap<&str, [u64; 2]> = self.stats.read().lines().filter_map(|l| {
            let mut fields = l.split_whitespace().skip(2);
            let name = fields.next()?;
            let mut sectors = |skip| fields.nth(skip)?.parse::<u64>().ok();
            Some((name, [sectors(2)? * 512, sectors(3)? * 512]))
        }).collect();
        for d in self.all.values_mut() {
            let Some(&new) = d.volume.device.strip_prefix("/dev/").and_then(|name| counters.get(name)) else { continue };
            if let (Some(time), Some(old)) = (time, d.before.replace(new)) {
                tree.set(d.read, new[0].saturating_sub(old[0]) as f64 / time);
                tree.set(d.write, new[1].saturating_sub(old[1]) as f64 / time);
            }
        }
    }
}
