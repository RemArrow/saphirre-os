// SPDX-FileCopyrightText: 2020 Arjen Hiemstra <ahiemstra@heimr.nl>
// SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 Bernhard Friedreich <friesoft@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How busy, fast and hot the graphics cards are, and how full their memory is.
use crate::chips::{Chip, Meter};
use crate::hardware;
use crate::source::{Helper, Watched, line};
use crate::tree::{How, Id, New, Source, Tree, Unit, Value};
use crate::words::{card, fill, say, title, TITLE};
use rustix::ioctl::{Updater, ioctl, opcode};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::env;

/// What every card has, even if it doesn't tell.
struct Common {
    name: Id,
    usage: Id,
    total: Id,
    used: Id,
    core: Id,
    memory: Id,
    temperature: Id,
    power: Id,
}

impl Common {
    fn new(tree: &mut Tree, object: &str, name: &str) -> Self {
        let mut add = |id, text, brief: &str, unit, rest, max_of| {
            let short = if brief.is_empty() { String::new() } else { say(&format!("@title Short for {text}"), brief) };
            tree.add(object, New { id, name: title(text), short, prefix: true, unit, max: if id == "usage" { 100. } else { 0. }, max_of, rest, ..New::default() })
        };
        let zero = || Some(Value::Int(0));
        let total = add("totalVram", "Total Video Memory", "Total", Unit::Byte, None, None);
        let common = Self {
            name: add("name", "Name", "", Unit::Unknown, None, None),
            usage: add("usage", "Usage", "", Unit::Percent, zero(), None),
            total,
            used: add("usedVram", "Video Memory Used", "Used", Unit::Byte, None, Some(total)),
            core: add("coreFrequency", "Frequency", "", Unit::MegaHertz, zero(), None),
            memory: add("memoryFrequency", "Memory Frequency", "", Unit::MegaHertz, zero(), None),
            temperature: add("temperature", "Temperature", "", Unit::Celsius, zero(), None),
            power: add("power", "Power", "", Unit::Watt, zero(), None),
        };
        let short = say("@title Short for Video Memory Used", "Used");
        tree.add(object, New { id: "usedPercent", name: title("Video Memory Used Percentage"), short, prefix: true, unit: Unit::Percent, max: 100., source: Source::Percent(common.used), ..New::default() });
        tree.set(common.name, name.to_owned());
        common
    }
}

fn video(tree: &mut Tree, object: &str) -> Id {
    tree.add(object, New { id: "video", name: title("Video Usage"), prefix: true, unit: Unit::Percent, max: 100., rest: Some(Value::Int(0)), ..New::default() })
}

/// A program of KDE's that may look at the counters of an Intel card.
struct Counters {
    video: Id,
    program: PathBuf,
    card: String,
    /// The older driver counts nanoseconds, the newer one has percentages already.
    counts: bool,
    helper: Option<Helper>,
    before: BTreeMap<String, u64>,
}

impl Counters {
    fn update(&mut self, tree: &mut Tree, c: &Common) {
        if !tree.subscribed(&[c.usage, c.core, self.video]) {
            self.helper = None;
            return;
        }
        if self.helper.is_none() {
            self.before.clear();
            self.helper = Helper::start(&self.program, &[&self.card]);
        }
        for line in self.helper.as_mut().map(Helper::lines).unwrap_or_default() {
            let mut now: BTreeMap<String, u64> = BTreeMap::new();
            let mut parts = line.split('|');
            now.insert(String::new(), parts.next().and_then(|t| t.parse().ok()).unwrap_or(0));
            while let (Some(name), Some(Ok(value))) = (parts.next(), parts.next().map(str::parse)) {
                now.insert(name.into(), value);
            }
            let since = |name: &str| Some(now.get(name)?.saturating_sub(*self.before.get(name)?) as f64);
            for (id, name) in [(c.usage, "Render"), (self.video, "Video"), (c.core, "Frequency")] {
                let value = if self.counts {
                    // Of a frequency it's the sum of what it was in each second.
                    let scale = if name == "Frequency" { 1e9 } else { 100. };
                    since("").filter(|&time| time > 0.).and_then(|time| Some(since(name)? * scale / time))
                } else {
                    now.get(name).map(|&n| n as f64)
                };
                if let Some(value) = value {
                    tree.set(id, value);
                }
            }
            self.before = now;
        }
    }
}

/// A file of the driver's, and how to read it.
struct Read {
    id: Id,
    file: Watched,
    convert: fn(&str) -> Value,
}

impl Read {
    fn new(id: Id, path: impl AsRef<Path>, convert: fn(&str) -> Value) -> Self { Self { id, file: Watched::new(path), convert } }

    fn update(&mut self, tree: &mut Tree) {
        if tree.wanted(&[self.id]) {
            let text = self.file.read();
            if !text.is_empty() {
                tree.set(self.id, (self.convert)(text));
            }
        }
    }
}

fn whole(text: &str) -> Value { Value::Long(text.trim().parse().unwrap_or(0)) }

fn thousandth(text: &str) -> Value { Value::Double(text.trim().parse().unwrap_or(0.) / 1e3) }

fn millionth(text: &str) -> Value { Value::Double(text.trim().parse().unwrap_or(0.) / 1e6) }

/// A number at the start of the text, or after the colon in it.
fn leading(text: &str) -> i32 {
    let text = text.split_once(':').map_or(text, |(_, rest)| rest).trim_start();
    let end = text.char_indices().find(|&(i, c)| !(c.is_ascii_digit() || i == 0 && c == '-')).map_or(text.len(), |(i, _)| i);
    text[..end].parse().unwrap_or(0)
}

/// Of all speeds, the one with a star.
fn speed(table: &str) -> Value { Value::Int(table.lines().rfind(|l| l.contains('*')).map_or(0, leading)) }

/// The memory of a new Intel card. Its driver has no file for that.
struct Regions(File);

#[repr(C)]
#[derive(Default)]
struct Query {
    extensions: u64,
    query: u32,
    size: u32,
    data: u64,
    reserved: [u64; 2],
}

impl Regions {
    fn ask(&self, query: &mut Query) -> bool {
        const MEMORY: u32 = 1;
        const DEVICE_QUERY: rustix::ioctl::Opcode = opcode::read_write::<Query>(b'd', 0x40);
        query.query = MEMORY;
        // SAFETY: the driver fills in the size, and writes at most `size` bytes to `data`.
        unsafe { ioctl(&self.0, Updater::<DEVICE_QUERY, Query>::new(query)) }.is_ok()
    }

    /// Total and used.
    fn read(&self) -> Option<[u64; 2]> {
        let mut query = Query::default();
        if !self.ask(&mut query) || !(8..=65536).contains(&query.size) {
            return None;
        }
        let mut data = vec![0u64; (query.size as usize).div_ceil(8)];
        query.data = data.as_mut_ptr().cast::<c_void>().expose_provenance() as u64;
        self.ask(&mut query).then(|| regions(&data)).flatten()
    }
}

/// A count, and then 88 bytes for each: kind, number, size of a page, total, used, and more.
fn regions(data: &[u64]) -> Option<[u64; 2]> {
    const OWN: u64 = 1;
    let (count, all) = data.split_first()?;
    let mine = all.as_chunks::<11>().0.iter().take((count & 0xffff_ffff) as usize).filter(|r| r[0] & 0xffff == OWN);
    Some(mine.fold([0; 2], |[total, used], r| [total + r[1], used + r[2]])).filter(|r| r[0] > 0)
}

/// What nvidia-smi says about a card that doesn't change.
#[derive(Debug, Default, PartialEq)]
struct Facts {
    slot: String,
    name: String,
    /// In MiB.
    memory: i32,
    core: i32,
    memory_speed: i32,
    temperature: i32,
    power: i32,
}

fn facts(text: &str) -> Vec<Facts> {
    let mut all: Vec<Facts> = Vec::new();
    let (mut section, mut distance) = ("", None);
    for line in text.lines() {
        if let Some(slot) = line.strip_prefix("GPU 0000") {
            all.push(Facts { slot: slot.trim().to_lowercase(), ..Facts::default() });
            (section, distance) = ("", None);
        }
        let (Some(f), Some((key, value))) = (all.last_mut(), line.split_once(':').or(Some((line, "")))) else { continue };
        let (depth, key) = (key.len() - key.trim_start().len(), key.trim());
        match (depth, section, key) {
            (4, _, "Product Name") => f.name = value.trim().into(),
            (4, ..) => section = key,
            (8, "FB Memory Usage", "Total") => f.memory = leading(value),
            (8, "Max Clocks", "Graphics") => f.core = leading(value),
            (8, "Max Clocks", "Memory") => f.memory_speed = leading(value),
            (8, "Power Readings" | "GPU Power Readings", "Power Limit" | "Current Power Limit") => f.power = leading(value),
            (8, "Temperature", "GPU Shutdown Temp") => f.temperature = leading(value),
            // Newer cards say how far it is from the temperature they aim for.
            (8, "Temperature", "GPU Shutdown T.Limit Temp") => distance = Some(-leading(value)),
            (8, "Temperature", "GPU Target Temperature") => f.temperature = distance.map_or(f.temperature, |d| leading(value) + d),
            _ => {}
        }
    }
    all
}

/// All cards of NVIDIA's share one program.
struct Nvidia {
    program: PathBuf,
    /// Asks for the facts once, at the start. That can take seconds.
    query: Option<(Helper, String)>,
    facts: Vec<Facts>,
    monitor: Option<Helper>,
    columns: Vec<String>,
}

impl Nvidia {
    fn new() -> Option<Self> {
        let program = env::split_paths(&env::var_os("PATH")?).map(|p| p.join("nvidia-smi")).find(|p| p.exists())?;
        let query = Helper::start(&program, &["--query"]).map(|h| (h, String::new()));
        Some(Self { program, query, facts: Vec::new(), monitor: None, columns: Vec::new() })
    }

    fn update(&mut self, tree: &mut Tree, cards: &[&Card]) {
        if let Some((helper, text)) = &mut self.query {
            let done = helper.ended();
            for line in helper.lines() {
                text.push_str(&line);
                text.push('\n');
            }
            if done {
                self.facts = facts(text);
                self.query = None;
                for (f, c) in self.facts.iter().filter_map(|f| Some((f, cards.iter().find(|c| c.slot == f.slot)?))) {
                    tree.set(c.common.name, f.name.clone());
                    tree.set(c.common.total, Value::ULong(mebibytes(f.memory)));
                    for (id, max) in [(c.common.core, f.core), (c.common.memory, f.memory_speed), (c.common.temperature, f.temperature), (c.common.power, f.power)] {
                        tree.set_max(id, max.into());
                    }
                    tree.set_max(c.common.used, mebibytes(f.memory) as f64);
                }
            }
        }
        if !cards.iter().any(|Card { common: c, .. }| tree.subscribed(&[c.usage, c.used, c.core, c.memory, c.temperature, c.power])) {
            self.monitor = None;
            return;
        }
        if self.monitor.is_none() {
            // Every two seconds: power, usage, clocks and memory.
            self.monitor = Helper::start(&self.program, &["dmon", "-d", "2", "-s", "pucm"]);
        }
        for line in self.monitor.as_mut().map(Helper::lines).unwrap_or_default() {
            if let Some(names) = line.strip_prefix('#') {
                if names.contains("gpu") {
                    self.columns = names.split_whitespace().map(Into::into).collect();
                }
                continue;
            }
            let values: BTreeMap<&str, i32> = self.columns.iter().map(|c| &**c).zip(line.split_whitespace().map(leading)).collect();
            let of = |name| values.get(name).copied().unwrap_or(0);
            let slot = values.get("gpu").and_then(|&n| self.facts.get(usize::try_from(n).ok()?)).map(|f| &f.slot);
            let Some(c) = cards.iter().find(|c| Some(&c.slot) == slot).map(|c| &c.common) else { continue };
            tree.set(c.used, Value::ULong(mebibytes(of("fb"))));
            for (id, value) in [(c.usage, of("sm") + of("enc") + of("dec")), (c.core, of("pclk")), (c.memory, of("mclk")), (c.temperature, of("gtemp")), (c.power, of("pwr"))] {
                tree.set(id, Value::Int(value));
            }
        }
    }
}

fn mebibytes(n: i32) -> u64 { u64::try_from(n).unwrap_or(0) << 20 }

struct Card {
    /// Like 0000:01:00.0.
    slot: String,
    common: Common,
    counters: Option<Counters>,
    files: Vec<Read>,
    meters: Vec<(Id, Meter)>,
    regions: Option<Regions>,
    nvidia: bool,
}

/// From udev's database.
fn name(slot: &str, number: usize) -> String {
    let data = fs::read_to_string(format!("/run/udev/data/+pci:{slot}")).unwrap_or_default();
    let of = |key: &str| data.lines().find_map(|l| l.strip_prefix("E:")?.strip_prefix(key)?.strip_prefix('=')).filter(|n| !n.is_empty()).map(ToOwned::to_owned);
    of("ID_MODEL_FROM_DATABASE").or_else(|| of("ID_MODEL"))
        .or_else(|| Some(card("@title %1 is vendor name", "%1 GPU", &of("ID_VENDOR_FROM_DATABASE")?)))
        .unwrap_or_else(|| card("@title %1 is GPU number", "GPU %1", &(number + 1).to_string()))
}

/// As libsensors numbers them.
fn address(slot: &str) -> Option<i32> {
    let mut parts = slot.split([':', '.']).map(|p| i32::from_str_radix(p, 16).ok());
    let mut next = || parts.next().flatten();
    Some((next()? << 16) + (next()? << 8) + (next()? << 3 | next()?))
}

impl Card {
    fn new(tree: &mut Tree, chips: &[Chip], folder: &Path, number: usize) -> Option<Self> {
        let slot = folder.file_name()?.to_str()?.to_owned();
        let vendor = line(folder.join("vendor"))?;
        let driver = fs::read_link(folder.join("driver")).ok().and_then(|d| Some(d.file_name()?.to_str()?.to_owned())).unwrap_or_default();
        if !matches!(&*vendor, "0x1002" | "0x8086" | "0x10de") && driver != "xe" {
            return None;
        }
        let (object, name) = (format!("gpu/gpu{number}"), name(&slot, number));
        tree.object(&object, &name);
        let common = Common::new(tree, &object, &name);
        let mut c = Self { slot: slot.clone(), common, counters: None, files: Vec::new(), meters: Vec::new(), regions: None, nvidia: false };
        match (&*driver, &*vendor) {
            ("xe", _) => c.new_intel(tree, &object, folder),
            (_, "0x1002") => c.amd(tree, &object, folder, chips),
            (_, "0x8086") => {
                let program = "/usr/lib/ksystemstats_intel_helper".into();
                c.counters = Some(Counters { video: video(tree, &object), program, card: slot, counts: true, helper: None, before: BTreeMap::new() });
            }
            _ => c.nvidia = true,
        }
        Some(c)
    }

    fn amd(&mut self, tree: &mut Tree, object: &str, folder: &Path, chips: &[Chip]) {
        let c = &self.common;
        if let Some(total) = line(folder.join("mem_info_vram_total")) {
            tree.set(c.total, whole(&total));
        }
        for (id, file) in [(c.core, "pp_dpm_sclk"), (c.memory, "pp_dpm_mclk")] {
            let table = line(folder.join(file)).unwrap_or_default();
            tree.set_max(id, table.lines().last().map_or(0, leading).into());
            self.files.push(Read::new(id, folder.join(file), speed));
        }
        self.files.push(Read::new(c.usage, folder.join("gpu_busy_percent"), whole));
        self.files.push(Read::new(c.used, folder.join("mem_info_vram_used"), whole));
        let chip = chips.iter().find(|chip| chip.prefix == "amdgpu" && Some(chip.address) == address(&self.slot));
        for f in chip.into_iter().flat_map(|c| &c.features) {
            if f.id == "temp1" {
                tree.set_min(c.temperature, f.min);
                tree.set_max(c.temperature, f.max);
                self.meters.push((c.temperature, f.meter));
                continue;
            }
            // KDE only has this one under the name that the chip gives it.
            if f.id == "power1" {
                tree.set_max(c.power, f.max);
                self.meters.push((c.power, f.meter));
            }
            self.meters.push((hardware::add(tree, object, &f.id, f, true), f.meter));
        }
    }

    fn new_intel(&mut self, tree: &mut Tree, object: &str, folder: &Path) {
        let program = "/usr/lib/ksystemstats_xe_helper".into();
        self.counters = Some(Counters { video: video(tree, object), program, card: self.slot.clone(), counts: false, helper: None, before: BTreeMap::new() });
        let first = |folder: PathBuf, start: &str| {
            let names = fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
            names.filter(|n| n.strip_prefix(start).is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))).min().map(|n| folder.join(n))
        };
        let card = first(folder.join("drm"), "card").and_then(|c| File::open(Path::new("/dev/dri").join(c.file_name()?)).ok());
        self.regions = card.map(Regions);
        let Some(hwmon) = first(folder.join("hwmon"), "hwmon").filter(|h| line(h.join("name")).as_deref() == Some("xe")) else { return };
        if hwmon.join("temp2_label").exists() {
            self.files.push(Read::new(self.common.temperature, hwmon.join("temp2_input"), thousandth));
        }
        if hwmon.join("power1_input").exists() {
            self.files.push(Read::new(self.common.power, hwmon.join("power1_input"), millionth));
        }
        let mut add = |id: &str, name, unit, file: PathBuf, convert| {
            let id = tree.add(object, New { id, name, prefix: true, unit, rest: Some(Value::Int(0)), ..New::default() });
            self.files.push(Read::new(id, file, convert));
        };
        if hwmon.join("temp3_input").exists() {
            add("vramTemperature", title("VRAM Temperature"), Unit::Celsius, hwmon.join("temp3_input"), thousandth);
        }
        for (i, file) in (1..=16).map(|i| (i, hwmon.join(format!("fan{i}_input")))).take_while(|(_, f)| f.exists()) {
            add(&format!("fan{i}"), fill(TITLE, "Fan %1", i), Unit::Rpm, file, whole);
        }
    }

    fn update(&mut self, tree: &mut Tree) {
        if let Some(counters) = &mut self.counters {
            counters.update(tree, &self.common);
        }
        self.files.iter_mut().for_each(|f| f.update(tree));
        for (id, meter) in &self.meters {
            if tree.wanted(&[*id]) {
                tree.put(*id, meter.read().map(Value::Double));
            }
        }
        if tree.wanted(&[self.common.total, self.common.used]) && let Some([total, used]) = self.regions.as_ref().and_then(Regions::read) {
            tree.set(self.common.total, Value::ULong(total));
            tree.set(self.common.used, Value::ULong(used));
        }
    }
}

pub struct Gpus {
    cards: Vec<Card>,
    nvidia: Option<Nvidia>,
}

impl Gpus {
    pub fn new(tree: &mut Tree, chips: &[Chip]) -> Self {
        tree.container("gpu", title("GPU"));
        let mut folders: Vec<PathBuf> = fs::read_dir("/sys/bus/pci/devices").into_iter().flatten().flatten()
            .filter(|e| line(e.path().join("class")).is_some_and(|c| matches!(&*c, "0x030000" | "0x030200" | "0x038000")))
            .filter_map(|e| e.path().canonicalize().ok()).collect();
        folders.sort();
        let mut cards = Vec::new();
        for folder in folders {
            cards.extend(Card::new(tree, chips, &folder, cards.len()));
        }
        if !cards.is_empty() {
            tree.object("gpu/all", &title("All GPUs"));
            let mut add = |id, name: &str, brief, unit, how, max, max_of| tree.add("gpu/all", New {
                id, name: title(name), short: say(&format!("@title Short for '{name}'"), brief), unit, max, max_of, source: Source::All(how, id), ..New::default()
            });
            add("usage", "All GPUs Usage", "Usage", Unit::Percent, How::Average, 100., None);
            let total = add("totalVram", "All GPUs Total Memory", "Total", Unit::Byte, How::Add, 0., None);
            let used = add("usedVram", "All GPUs Used Memory", "Used", Unit::Byte, How::Add, 0., Some(total));
            let short = say("@title Short for 'All GPUs Used Memory'", "Used");
            tree.add("gpu/all", New { id: "usedPercent", name: title("All GPUs Used Memory Percentage"), short, unit: Unit::Percent, max: 100., source: Source::Percent(used), ..New::default() });
        }
        let nvidia = cards.iter().any(|c| c.nvidia).then(Nvidia::new).flatten();
        Self { cards, nvidia }
    }

    /// True as long as something is still to come, even if nobody wants it.
    pub fn busy(&self) -> bool { self.nvidia.as_ref().is_some_and(|n| n.query.is_some()) }

    pub fn update(&mut self, tree: &mut Tree) {
        self.cards.iter_mut().for_each(|c| c.update(tree));
        if let Some(nvidia) = &mut self.nvidia {
            nvidia.update(tree, &self.cards.iter().filter(|c| c.nvidia).collect::<Vec<_>>());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables() {
        let table = "0: 300Mhz \n1: 1200Mhz *\n2: 2100Mhz \n";
        assert_eq!((speed(table), table.trim().lines().last().map(leading)), (Value::Int(1200), Some(2100)));
        assert_eq!((leading("-12 C"), leading("N/A"), leading("70.50 W"), speed("")), (-12, 0, 70, Value::Int(0)));
        assert_eq!((address("0000:03:00.0"), address("0000:c1:02.1"), address("x")), (Some(0x300), Some(0xc111), None));
    }

    #[test]
    fn memory_of_a_new_card() {
        assert_eq!(size_of::<Query>(), 40);
        let region = |kind, total, used| [kind, total, used, 0, 0, 0, 0, 0, 0, 0, 0];
        let data = [vec![3], region(0, 1000, 10).into(), region(1, 500, 5).into(), region(1 | 1 << 16, 70, 7).into(), region(1, 9, 9).into()].concat();
        assert_eq!((regions(&data), regions(&data[..12]), regions(&[])), (Some([570, 12]), None, None));
    }

    #[test]
    fn nvidia() {
        let old = "\n==NVSMI LOG==\n\nAttached GPUs : 1\nGPU 00000000:0A:00.0\n    Product Name                          : NVIDIA GeForce GTX 1080\n    FB Memory Usage\n        Total                             : 8192 MiB\n        Used : 5 MiB\n    BAR1 Memory Usage\n        Total : 256 MiB\n    Temperature\n        GPU Current Temp : 40 C\n        GPU Shutdown Temp                 : 99 C\n        GPU Target Temperature : 83 C\n    Power Readings\n        Power Limit                       : 180.00 W\n    Clocks\n        Graphics : 139 MHz\n    Max Clocks\n        Graphics                          : 1911 MHz\n        SM : 1911 MHz\n        Memory                            : 5005 MHz\n";
        let first = Facts { slot: "0000:0a:00.0".into(), name: "NVIDIA GeForce GTX 1080".into(), memory: 8192, core: 1911, memory_speed: 5005, temperature: 99, power: 180 };
        let new = "GPU 00000000:0B:00.0\n    Product Name : NVIDIA GeForce RTX 5080\n    Temperature\n        GPU Shutdown T.Limit Temp : -7 C\n        GPU Target Temperature : 88 C\n    GPU Power Readings\n        Average Power Draw : 9 W\n        Current Power Limit : 360.00 W\n    Module Power Readings\n        Current Power Limit : N/A\n";
        let second = Facts { slot: "0000:0b:00.0".into(), name: "NVIDIA GeForce RTX 5080".into(), temperature: 95, power: 360, ..Facts::default() };
        assert_eq!(facts(&format!("{old}{new}")), [first, second]);
    }
}
