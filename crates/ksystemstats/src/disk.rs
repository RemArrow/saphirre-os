// SPDX-FileCopyrightText: 2020 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2010-2012 Lukáš Tinkl <ltinkl@redhat.com>, and the authors of Solid
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How full the disks are, and how fast they read and write. UDisks knows what they are.
use crate::bus::{self, Changes, Objects, Properties, bytes, list, number, path, text, yes};
use crate::chips::separators;
use crate::source::Watched;
use crate::tree::{DOUBLE, How, Id, New, Source, TEXT, Tree, ULONG, Unit, Value};
use crate::words::{TITLE, say, title};
use anyhow::Result;
use saphirre_kde::config::Config;
use saphirre_kde::text::QtTexts;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;
use std::fs;
use zbus::Connection;

pub const SERVICE: &str = "org.freedesktop.UDisks2";
const ROOT: &str = "/org/freedesktop/UDisks2";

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

/// One object of UDisks'. Its interfaces have no properties with the same name that matter.
struct Object<'a>(Option<&'a BTreeMap<String, Properties>>);

impl Object<'_> {
    fn is(&self, interface: &str) -> bool { self.0.is_some_and(|o| o.contains_key(&format!("{SERVICE}.{interface}"))) }

    fn with(&self, key: &str) -> &Properties {
        static NOTHING: Properties = Properties::new();
        self.0.and_then(|o| o.values().find(|p| p.contains_key(key))).unwrap_or(&NOTHING)
    }

    fn text(&self, key: &str) -> String { text(self.with(key), key) }

    fn yes(&self, key: &str) -> bool { yes(self.with(key), key) }

    fn path(&self, key: &str) -> Option<String> { path(self.with(key), key) }

    fn places(&self) -> Vec<Vec<u8>> { list(self.with("MountPoints"), "MountPoints") }
}

/// Of a file system that is mounted at several places, the one that shows all of it.
fn main_place(device: &str, mounts: &str) -> Option<String> {
    let decode = |t: &str| ["\\040 ", "\\011\t", "\\012\n", "\\134\\"].iter().fold(t.to_owned(), |t, code| t.replace(&code[..4], &code[4..]));
    mounts.lines().rev().find_map(|l| {
        let (first, second) = l.split_once(" - ")?;
        let mut first = first.split(' ').skip(3);
        (first.next()? == "/" && second.split(' ').nth(1)? == device).then(|| decode(first.next().unwrap_or_default()))
    })
}

/// How sizes are written.
struct Style {
    words: QtTexts,
    /// 0 for KiB, 1 for KB and 2 for kB.
    dialect: usize,
    /// Before the digit after the comma, and between thousands.
    point: String,
    group: String,
}

impl Style {
    fn new() -> Self {
        let (point, group) = separators();
        Self { words: QtTexts::load("solid6_qt"), dialect: Config::open("kdeglobals").get("Locale", "BinaryUnitDialect", 0i32).try_into().unwrap_or(0), point, group }
    }

    fn size(&self, size: u64) -> String {
        const UNITS: [[&str; 7]; 3] = [["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"], ["B", "KB", "MB", "GB", "TB", "PB", "EB"], ["B", "kB", "MB", "GB", "TB", "PB", "EB"]];
        let (step, units) = (if self.dialect == 2 { 1000. } else { 1024. }, UNITS[if self.dialect > 2 { 0 } else { self.dialect }]);
        let (mut size, mut unit) = (size as f64, 0);
        while size >= step && unit < units.len() - 1 {
            size /= step;
            unit += 1;
        }
        let mut number = format!("{size:.1}").replace('.', &self.point);
        if size >= 999.95 {
            number.insert_str(1, &self.group);
        }
        self.words.get("", &format!("%1 {}", units[unit])).replace("%1", &number)
    }

    fn fill(&self, comment: &str, text: &str, size: u64, name: &str) -> String {
        self.words.get(comment, text).replace("%1", &if size > 0 { self.size(size) } else { name.into() }).replace("%2", name)
    }

    /// What KDE calls a volume.
    fn name(&self, block: &Object, drive: &Object, device: &str, size: u64) -> String {
        const PLACES: &str = "%1 is the size, %2 is the block device name e.g. sda, sda1";
        let first = |keys: &[&str]| keys.iter().map(|k| block.text(k)).find(|t| !t.is_empty());
        if let Some(name) = first(&["HintName"]) {
            return name;
        }
        if block.is("Loop") {
            let file = list::<u8>(block.with("BackingFile"), "BackingFile");
            return first(&["IdLabel"]).or_else(|| bytes(&file).rsplit('/').next().filter(|f| !f.is_empty()).map(Into::into)).unwrap_or_else(|| self.words.get("", "Loop Device"));
        }
        if block.is("Swapspace") {
            return self.words.get("", "Swap Space");
        }
        if let Some(name) = first(&["IdLabel", "Name"]) {
            return name;
        }
        let device = device.strip_prefix("/dev/").unwrap_or(device);
        if block.is("Encrypted") {
            return if size > 0 { self.fill("%1 is the size", "%1 Encrypted Drive", size, "") } else { self.words.get("", "Encrypted Drive") };
        }
        if drive.yes("MediaRemovable") || drive.yes("Removable") {
            return if size > 0 { self.fill("%1 is the size", "%1 Removable Media", size, "") } else { self.words.get("", "Removable Media") };
        }
        let outside = matches!(&*drive.text("ConnectionBus"), "usb" | "ieee1394");
        match (size > 0, outside) {
            (true, true) => self.fill(PLACES, "%1 External Drive (%2)", size, device),
            (true, false) => self.fill(PLACES, "%1 Internal Drive (%2)", size, device),
            (false, true) => self.fill("%1 is the block device name e.g. sda, sda1", "External Drive (%1)", 0, device),
            (false, false) => self.fill("%1 is the block device name e.g. sda, sda1", "Internal Drive (%1)", 0, device),
        }
    }
}

/// Everything worth watching, in the order of the paths. Discs, sticks for cameras and images of them don't count.
fn volumes(all: &Objects, style: &Style, mounts: &str, home: &str) -> Vec<Volume> {
    let mut found: Vec<Volume> = Vec::new();
    let object = |path: Option<&str>| Object(path.and_then(|p| all.get(p)));
    for path in all.keys().filter(|p| p.starts_with(&format!("{ROOT}/block_devices/"))) {
        let block = object(Some(path));
        let (files, table, locked) = (block.is("Filesystem"), block.is("PartitionTable"), block.is("Encrypted"));
        let usage = block.text("IdUsage");
        let kind = if files { Kind::Files } else if table { Kind::Table } else if usage == "raid" || locked { Kind::Container } else { continue };
        if !(files || table || locked || block.is("Partition")) {
            continue;
        }
        let device = bytes(&list(block.with("Device"), "Device"));
        let place = |o: &Object| {
            let all: Vec<_> = o.places().iter().map(|p| bytes(p)).collect();
            if all.len() > 1 && all.iter().any(|p| p == "/") {
                return Some("/".into());
            }
            let own = bytes(&list(o.with("Device"), "Device"));
            (all.len() > 1).then(|| main_place(&own, mounts)).flatten().or_else(|| all.first().cloned())
        };
        let place = if locked { block.path("CleartextDevice").and_then(|p| place(&object(Some(&p)))) } else { place(&block) };
        if kind == Kind::Files {
            let file = bytes(&list(block.with("BackingFile"), "BackingFile"));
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
        let size = number(block.with("Size"), "Size") as u64;
        found.push(Volume { id, name: style.name(&block, &drive, &device, size), device, size, place, kind });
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
        if let Ok(s) = rustix::fs::statvfs(&**place) {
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
    style: Style,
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
        Self { all: BTreeMap::new(), stats: Watched::new("/proc/diskstats"), last: None, style: Style::new() }
    }

    pub async fn changes(bus: &Connection) -> Result<Changes> {
        Changes::new(bus, SERVICE, &["Block", "Filesystem", "Encrypted", "Partition", "Swapspace"].map(|i| format!("{SERVICE}.{i}")).each_ref().map(|i| &**i), ROOT).await
    }

    pub async fn read(bus: &Connection) -> Result<Objects> { bus::objects(bus, SERVICE, ROOT).await }

    pub fn change(&mut self, tree: &mut Tree, objects: &Objects) {
        let home = std::env::var("HOME").unwrap_or_default();
        let volumes = volumes(objects, &self.style, &fs::read_to_string("/proc/self/mountinfo").unwrap_or_default(), &home);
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
