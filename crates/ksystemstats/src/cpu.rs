// SPDX-FileCopyrightText: 2020 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2022 Arjen Hiemstra <ahiemstra@heimr.nl>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How busy, fast and hot the processors are.
use crate::chips::{Chip, Feature};
use crate::source::{Watched, line};
use crate::tree::{DOUBLE, How, Id, New, Source, TEXT, Tree, Unit, Value};
use crate::words::{TITLE, fill, info, say, title};
use std::collections::{BTreeMap, HashMap};
use std::fs;

/// One of those in /proc/cpuinfo.
#[derive(Clone, Default)]
struct Core {
    number: i32,
    package: Option<i32>,
    id: Option<i32>,
    frequency: f64,
}

fn cores(cpuinfo: &str) -> Vec<Core> {
    let mut all = Vec::new();
    // Other things may stand there as well, but they have no number.
    for block in cpuinfo.split("\n\n") {
        let (mut core, mut number) = (Core::default(), None);
        for (key, value) in block.lines().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim(), v.trim())) {
            match key {
                "processor" => number = value.parse().ok(),
                "physical id" => core.package = value.parse().ok(),
                "core id" => core.id = value.parse().ok(),
                "cpu MHz" => core.frequency = value.parse().unwrap_or(0.),
                _ => {}
            }
        }
        all.extend(number.map(|number| Core { number, ..core }));
    }
    all
}

/// With several processors, the cores count for each of them. Some may be switched off, so the numbers have gaps.
fn names(cores: &[Core], packages: i32) -> Vec<String> {
    let mut count = HashMap::new();
    cores.iter().map(|c| match (c.package, c.id) {
        (Some(package), Some(_)) if packages > 1 => {
            let n = count.entry(package).and_modify(|n| *n += 1).or_insert(1);
            fill(TITLE, "CPU %1 Core %2", package + 1).replace("%2", &n.to_string())
        }
        _ => fill(TITLE, "Core %1", c.number + 1),
    }).collect()
}

/// The temperature of each core, by package and id. AMD's have one for all.
fn temperatures<'a>(chips: &'a [Chip], cores: &[Core]) -> HashMap<(i32, i32), &'a Feature> {
    let mut all = HashMap::new();
    for chip in chips {
        let warm = chip.features.iter().filter(|f| matches!(f.unit, Unit::Celsius));
        if chip.prefix == "coretemp" {
            let mut package = 0;
            for f in warm {
                let number = |start| f.label.strip_prefix(start).and_then(|n| n.trim().parse::<i32>().ok());
                if let Some(core) = number("Core ") {
                    all.insert((package, core), f);
                } else if let Some(n) = number("Package id ") {
                    package = n;
                }
            }
        } else if chip.prefix == "k10temp" {
            // That of the die is the real one. The other may have an offset for the fan.
            let of = |labels: [&str; 2]| warm.clone().rfind(|f| labels.contains(&&*f.label));
            if let Some(f) = of(["Tdie", "temp2"]).or_else(|| of(["Tctl", "temp1"])) {
                all.extend(cores.iter().filter_map(|c| Some(((c.package?, c.id?), f))));
            }
        }
    }
    all
}

/// Percentages from the counters in /proc/stat.
struct Usage {
    ids: [Id; 4],
    before: Option<[u64; 4]>,
}

impl Usage {
    fn new(tree: &mut Tree, object: &str, name: Option<&str>) -> Self {
        let mut add = |id, text, short: &str, long: &str, hint: &str| {
            let short = name.map_or_else(|| say(&format!("@title, Short for '{}'", if id == "wait" { "Wait Load" } else { text }), short), |n| if id == "usage" { n.into() } else { fill(hint, long, n) });
            tree.add(object, New { id, name: title(text), short, prefix: name.is_some(), kind: DOUBLE, unit: Unit::Percent, max: 100., rest: Some(Value::Int(0)), ..New::default() })
        };
        let ids = [
            add("usage", "Total Usage", "Usage", "", ""),
            add("system", "System Usage", "System", "%1 System", "@title, Short for '%1 System Usage'"),
            add("user", "User Usage", "User", "%1 User", "@title, Short for '%1 User Usage'"),
            add("wait", "Wait Usage", "Wait", "%1 Wait", "@title, Short for '%1 Wait Load'"),
        ];
        Self { ids, before: None }
    }

    /// `ticks` for the system, users, waiting, and altogether.
    fn update(&mut self, tree: &mut Tree, ticks: [u64; 4]) {
        // Some of them can run backwards for a moment.
        if let Some(before) = self.before.replace(ticks) {
            let [system, user, wait, all] = std::array::from_fn(|i| ticks[i].saturating_sub(before[i]));
            let share = |part: u64| if part >= all { 100. } else { 100. * part as f64 / all as f64 };
            // No time has passed at all.
            if all > 0 {
                for (id, part) in self.ids.into_iter().zip([system + user, system, user, wait]) {
                    tree.set(id, share(part));
                }
            }
        }
    }
}

struct Cpu {
    usage: Usage,
    frequency: Id,
    speed: Watched,
    temperature: Id,
    heat: Option<Feature>,
}

pub struct Cpus {
    stat: Watched,
    load: Watched,
    loads: [Id; 3],
    all: Usage,
    cpus: BTreeMap<i32, Cpu>,
}

/// In MHz.
fn limit(number: i32, name: &str) -> f64 { line(format!("/sys/devices/system/cpu/cpu{number}/cpufreq/{name}")).and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.) / 1000. }

impl Cpus {
    pub fn new(tree: &mut Tree, chips: &[Chip]) -> Self {
        tree.container("cpu", say("", "CPUs"));
        tree.object("cpu/loadaverages", &title("Load Averages"));
        let loads = [
            ("loadaverage1", "Load average (1 minute)", "Load average (1m)", "1 minute)", "1 minute"),
            ("loadaverage5", "Load average (5 minutes)", "Load average (5m)", "5 minutes)", "5 minutes"),
            ("loadaverage15", "Load average (15 minute)", "Load average (15m)", "15 minutes)", "15 minutes"),
        ].map(|(id, name, short, hint, time)| tree.add("cpu/loadaverages", New {
            id, name: title(name), short: say(&format!("@title,  Short for 'Load average ({hint}"), short),
            description: info(&format!("Number of jobs in the run queue averaged over {time}")), unit: Unit::Number, rest: Some(Value::Int(0)), ..New::default()
        }));
        let cores = cores(&fs::read_to_string("/proc/cpuinfo").unwrap_or_default());
        let packages = cores.iter().filter_map(|c| c.package).max().unwrap_or(0) + 1;
        let heat = temperatures(chips, &cores);
        let mut cpus = BTreeMap::new();
        for (core, name) in cores.iter().zip(names(&cores, packages)) {
            let object = format!("cpu/cpu{}", core.number);
            if !tree.object(&object, &name) {
                continue;
            }
            let usage = Usage::new(tree, &object, Some(&name));
            tree.add(&object, New { id: "name", name: title("Name"), kind: TEXT, rest: Some(name.clone().into()), ..New::default() });
            let new = |id, text| New { id, name: title(text), short: name.clone(), prefix: true, kind: DOUBLE, ..New::default() };
            let frequency = tree.add(&object, New {
                description: info("Current frequency of the CPU"), unit: Unit::MegaHertz,
                min: limit(core.number, "cpuinfo_min_freq"), max: limit(core.number, "cpuinfo_max_freq"), ..new("frequency", "Current Frequency")
            });
            tree.set(frequency, core.frequency);
            let heat = core.package.zip(core.id).and_then(|at| heat.get(&at)).map(|&f| f.clone());
            let (min, max) = heat.as_ref().map_or((0., 0.), |f| (f.min, f.max));
            let rest = heat.as_ref().map(|_| Value::Int(0));
            let temperature = tree.add(&object, New { unit: Unit::Celsius, min, max, rest, ..new("temperature", "Current Temperature") });
            let folder = format!("/sys/devices/system/cpu/cpu{}/cpufreq", core.number);
            // The first one is what the hardware says, but usually only for the administrator.
            let speed = ["cpuinfo_cur_freq", "scaling_cur_freq"].map(|f| Watched::new(format!("{folder}/{f}")));
            let speed = speed.into_iter().find_map(|mut w| w.number().map(|_| w)).unwrap_or_else(|| Watched::new(""));
            cpus.insert(core.number, Cpu { usage, frequency, speed, temperature, heat });
        }
        tree.object("cpu/all", &title("All"));
        let all = Usage::new(tree, "cpu/all", None);
        tree.add("cpu/all", New { id: "name", name: title("Name"), kind: TEXT, rest: Some(title("All").into()), ..New::default() });
        for (id, value, name, short, description) in [
            ("cpuCount", packages as u32, "Number of CPUs", "CPUs", "Number of physical CPUs installed in the system"),
            ("coreCount", cpus.len() as u32, "Number of Cores", "Cores", "Number of CPU cores across all physical CPUS"),
        ] {
            let id = tree.add("cpu/all", New { id, name: title(name), short: say(&format!("@title, Short fort '{name}'"), short), description: info(description), ..New::default() });
            tree.set(id, Value::UInt(value));
        }
        for (how, word, short) in [(How::Most, "Maximum", "Max"), (How::Least, "Minimum", "Min"), (How::Average, "Average", "Average")] {
            for (of, id, text, kind, unit) in [("frequency", "Frequency", "Frequency", 0, Unit::MegaHertz), ("temperature", "Temperature", "Temperature", DOUBLE, Unit::Celsius)] {
                let name = format!("{word} CPU {text}");
                tree.add("cpu/all", New {
                    id: &format!("{}{id}", word.to_lowercase()), name: title(&name), short: say(&format!("@title, Short for '{name}'"), &format!("{short} {text}")),
                    description: if of == "frequency" { info(&format!("Current {} frequency between all CPUs", word.to_lowercase())) } else { String::new() },
                    kind, unit, source: Source::All(how, of), ..New::default()
                });
            }
        }
        Self { stat: Watched::new("/proc/stat"), load: Watched::new("/proc/loadavg"), loads, all, cpus }
    }

    pub fn update(&mut self, tree: &mut Tree) {
        if tree.wanted(&self.loads) {
            for (id, value) in self.loads.into_iter().zip(self.load.read().split(' ')) {
                tree.set(id, value.parse::<f64>().unwrap_or(0.));
            }
        }
        for c in self.cpus.values_mut() {
            if tree.wanted(&[c.frequency]) && let Some(speed) = c.speed.number() {
                tree.set(c.frequency, Value::Int((speed / 1000) as i32));
            }
            if tree.wanted(&[c.temperature]) && let Some(heat) = &c.heat {
                tree.put(c.temperature, heat.meter.read().map(Value::Double));
            }
        }
        for usage in self.cpus.values_mut().map(|c| &mut c.usage).chain([&mut self.all]).filter(|u| !tree.wanted(&u.ids)) {
            usage.before = None;
        }
        if !tree.wanted(&self.all.ids) && !self.cpus.values().any(|c| tree.wanted(&c.usage.ids)) {
            return;
        }
        for line in self.stat.read().lines() {
            let Some((name, rest)) = line.split_once(' ').and_then(|(n, rest)| Some((n.strip_prefix("cpu")?, rest))) else { break };
            let usage = if name.is_empty() { Some(&mut self.all) } else { name.parse().ok().and_then(|n: i32| self.cpus.get_mut(&n)).map(|c| &mut c.usage) };
            if let Some(usage) = usage.filter(|u| tree.wanted(&u.ids)) {
                usage.update(tree, ticks(rest));
            }
        }
    }
}

/// What a processor did so far: system, user, wait, and all together.
fn ticks(numbers: &str) -> [u64; 4] {
    let mut numbers = numbers.split_whitespace().map(|n| n.parse::<u64>().unwrap_or(0));
    let [user, nice, system, idle, io, irq, softirq, steal] = std::array::from_fn(|_| numbers.next().unwrap_or(0));
    let (system, user, wait) = (system + irq + softirq, user + nice, io + steal);
    [system, user, wait, system + user + wait + idle]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat() {
        // The time of virtual machines is in the others already.
        assert_eq!(ticks(" 1 20 300 4000 50000 600000 7000000 80000000 9 9"), [7_600_300, 21, 80_050_000, 87_654_321]);
        assert_eq!(ticks(" 1 2 3 4"), [3, 3, 0, 10]);
    }

    #[test]
    fn cpuinfo() {
        let block = |n: i32, package: i32, core: i32| format!("processor\t: {n}\nphysical id\t: {package}\ncore id\t\t: {core}\ncpu MHz\t\t: 800.5\n");
        let one = cores(&[block(0, 0, 0), block(2, 0, 4)].join("\n"));
        assert_eq!((names(&one, 1), one[1].frequency), (vec!["Core 1".into(), "Core 3".into()], 800.5));
        let two = cores(&([block(0, 0, 0), block(1, 1, 0), block(2, 0, 1), block(3, 1, 1)].join("\n") + "\nHardware : something\nprocessor : 9\n\nRevision: 5\n"));
        assert_eq!(names(&two, 2), ["CPU 1 Core 1", "CPU 2 Core 1", "CPU 1 Core 2", "CPU 2 Core 2", "Core 10"]);
    }

    #[test]
    fn usage() {
        let mut tree = Tree::default();
        tree.object("cpu/all", "All");
        let mut u = Usage::new(&mut tree, "cpu/all", None);
        let mut step = |ticks| {
            u.update(&mut tree, ticks);
            u.ids.map(|id| tree.value(id).unwrap().number())
        };
        assert_eq!(step([100, 100, 100, 1000]), [0.; 4], "nothing to compare with yet");
        assert_eq!(step([110, 140, 101, 1100]), [50., 10., 40., 1.]);
        assert_eq!(step([110, 140, 101, 1100]), [50., 10., 40., 1.], "no time has passed");
        assert_eq!(step([90, 340, 101, 1300]), [100., 0., 100., 0.], "backwards");
    }
}
