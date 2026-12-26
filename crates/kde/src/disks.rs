// SPDX-FileCopyrightText: 2010-2012 Lukáš Tinkl <ltinkl@redhat.com>, and the authors of Solid
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Disks as UDisks knows them, with the names that KDE's Solid gives them.
use crate::bus::{self, Changes, Objects, Properties, bytes, list, number, path, text, yes};
use crate::config::Config;
use crate::text::{QtTexts, separators};
use anyhow::Result;
use std::collections::BTreeMap;
use zbus::Connection;

const SERVICE: &str = "org.freedesktop.UDisks2";
const ROOT: &str = "/org/freedesktop/UDisks2";

pub async fn changes(bus: &Connection) -> Result<Changes> {
    Changes::new(bus, SERVICE, &["Block", "Filesystem", "Encrypted", "Partition", "Swapspace"].map(|i| format!("{SERVICE}.{i}")).each_ref().map(|i| &**i), ROOT).await
}

/// Disks, their parts, and what they are in
pub async fn objects(bus: &Connection) -> Result<Objects> { bus::objects(bus, SERVICE, ROOT).await }

/// The parts, in the order of their paths
pub fn blocks(all: &Objects) -> impl Iterator<Item = &String> { all.keys().filter(|p| p.starts_with("/org/freedesktop/UDisks2/block_devices/")) }

/// One object of UDisks'. Its interfaces have no properties with the same name that matter.
pub struct Object<'a>(Option<&'a BTreeMap<String, Properties>>);

impl<'a> Object<'a> {
    pub fn new(all: &'a Objects, path: Option<&str>) -> Self { Self(path.and_then(|p| all.get(p))) }

    pub fn is(&self, interface: &str) -> bool { self.0.is_some_and(|o| o.contains_key(&format!("{SERVICE}.{interface}"))) }

    pub fn with(&self, key: &str) -> &Properties {
        static NOTHING: Properties = Properties::new();
        self.0.and_then(|o| o.values().find(|p| p.contains_key(key))).unwrap_or(&NOTHING)
    }

    pub fn text(&self, key: &str) -> String { text(self.with(key), key) }

    pub fn yes(&self, key: &str) -> bool { yes(self.with(key), key) }

    pub fn path(&self, key: &str) -> Option<String> { path(self.with(key), key) }

    pub fn size(&self) -> u64 { number(self.with("Size"), "Size") as u64 }

    /// A path, or the name of a device
    pub fn file(&self, key: &str) -> String { bytes(&list(self.with(key), key)) }

    /// Where its files are. `mounts` is `/proc/self/mountinfo`.
    pub fn place(&self, mounts: &str) -> Option<String> {
        let places: Vec<Vec<u8>> = list(self.with("MountPoints"), "MountPoints");
        let mut all = places.iter().map(|p| bytes(p));
        if all.len() > 1 && all.clone().any(|p| p == "/") {
            return Some("/".into());
        }
        (all.len() > 1).then(|| main_place(&self.file("Device"), mounts)).flatten().or_else(|| all.next())
    }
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

/// What disks are called, and how sizes are written
pub struct Names {
    words: QtTexts,
    /// 0 for KiB, 1 for KB and 2 for kB.
    dialect: usize,
    /// Before the digit after the comma, and between thousands.
    point: String,
    group: String,
}

impl Names {
    #[expect(clippy::new_without_default, reason = "it reads files")]
    pub fn new() -> Self {
        let (point, group) = separators();
        Self { words: QtTexts::load("solid6_qt"), dialect: Config::open("kdeglobals").get("Locale", "BinaryUnitDialect", 0i32).try_into().unwrap_or(0), point, group }
    }

    pub fn size(&self, size: u64) -> String {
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

    /// What KDE calls a volume. Its code also asks for `HintName`, but in the wrong place, so no program ever shows that.
    pub fn name(&self, block: &Object, drive: &Object) -> String {
        const PLACES: &str = "%1 is the size, %2 is the block device name e.g. sda, sda1";
        let first = |keys: &[&str]| keys.iter().map(|k| block.text(k)).find(|t| !t.is_empty());
        if block.is("Loop") {
            let file = block.file("BackingFile");
            return first(&["IdLabel"]).or_else(|| file.rsplit('/').next().filter(|f| !f.is_empty()).map(Into::into)).unwrap_or_else(|| self.words.get("", "Loop Device"));
        }
        if block.is("Swapspace") {
            return self.words.get("", "Swap Space");
        }
        if let Some(name) = first(&["IdLabel", "Name"]) {
            return name;
        }
        let (device, size) = (block.file("Device"), block.size());
        let device = device.strip_prefix("/dev/").unwrap_or(&device);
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
