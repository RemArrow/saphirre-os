// SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Memory, and how long programs had to wait for it, for disks and for the processor.
use crate::source::Watched;
use crate::tree::{DOUBLE, Id, New, Source, Tree, ULONG, Unit, Value};
use crate::words::{TITLE, info, say, title};

/// With the share of the total for all but that itself. What they are called: name, short, and what that is short for.
fn bytes(tree: &mut Tree, object: &str, id: &str, [name, short]: [&str; 2], total: Option<Id>) -> Id {
    let short = say(&format!("@title, Short for '{name}'"), short);
    let description = if id == "buffer" { say("", "Amount of memory used for caching disk blocks") } else { String::new() };
    let sensor = tree.add(object, New { id, name: title(name), short: short.clone(), description, kind: ULONG, unit: Unit::Byte, max_of: total, ..New::default() });
    if total.is_some() {
        tree.add(object, New { id: &format!("{id}Percent"), name: title(&format!("{name} Percentage")), short, unit: Unit::Percent, max: 100., source: Source::Percent(sensor), ..New::default() });
    }
    sensor
}

pub struct Memory {
    file: Watched,
    ids: [Id; 9],
}

impl Memory {
    pub fn new(tree: &mut Tree) -> Self {
        tree.container("memory", title("Memory"));
        tree.object("memory/physical", &title("Physical Memory"));
        tree.object("memory/swap", &title("Swap Memory"));
        let total = bytes(tree, "memory/physical", "total", ["Total Physical Memory", "Total"], None);
        let mut physical = |id, names| bytes(tree, "memory/physical", id, names, Some(total));
        let used = physical("used", ["Used Physical Memory", "Used"]);
        let free = physical("free", ["Free Physical Memory", "Free"]);
        let application = physical("application", ["Application Memory", "Application"]);
        let cache = physical("cache", ["Cache Memory", "Cache"]);
        let buffer = physical("buffer", ["Buffer Memory", "Buffer"]);
        let swap = bytes(tree, "memory/swap", "total", ["Total Swap Memory", "Total"], None);
        let swap_used = bytes(tree, "memory/swap", "used", ["Used Swap Memory", "Used"], Some(swap));
        let swap_free = bytes(tree, "memory/swap", "free", ["Free Swap Memory", "Free"], Some(swap));
        Self { file: Watched::new("/proc/meminfo"), ids: [total, used, free, application, cache, buffer, swap, swap_used, swap_free] }
    }

    pub fn update(&mut self, tree: &mut Tree) {
        if tree.wanted(&self.ids) {
            for (id, value) in self.ids.into_iter().zip(amounts(self.file.read())) {
                tree.set(id, Value::ULong(value));
            }
        }
    }
}

/// In the order of the sensors.
fn amounts(meminfo: &str) -> [u64; 9] {
    let of = |name| meminfo.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')?.trim().strip_suffix(" kB")?.parse::<u64>().ok()).unwrap_or(0) * 1024;
    let [total, free, available, buffer, cache, slab, swap, swap_free] = ["MemTotal", "MemFree", "MemAvailable", "Buffers", "Cached", "Slab", "SwapTotal", "SwapFree"].map(of);
    let application = total.saturating_sub(free + cache + buffer + slab);
    [total, total.saturating_sub(available), available, application, cache + slab, buffer, swap, swap.saturating_sub(swap_free), swap_free]
}

/// What programs waited for.
struct Lack {
    file: Watched,
    /// Of some programs and of all: in the last 10, 60 and 300 seconds, and altogether.
    ids: [[Id; 4]; 2],
}

pub struct Pressure([Lack; 3]);

impl Pressure {
    pub fn new(tree: &mut Tree) -> Self {
        tree.container("pressure", title("Pressure"));
        Self([("memory", "Memory Pressure", "memory"), ("cpu", "CPU Pressure", "CPU"), ("io", "IO Pressure", "IO")].map(|(id, name, what)| {
            let object = format!("pressure/{id}");
            tree.object(&object, &title(name));
            let ids = [("some", "Some", "at least one task is"), ("full", "Full", "all tasks are")].map(|(id, name, who)| {
                // KDE's descriptions belong to the wrong sensors.
                let stalled = format!("of time that {who} stalled waiting for available {what} resources");
                let mut share = |seconds: &str, name: String, time: &str| tree.add(&object, New {
                    id: &format!("{id}{seconds}Sec"), name: say(TITLE, &name), description: info(&format!("Percentage {stalled}, averaged over {time}")),
                    kind: DOUBLE, unit: Unit::Percent, max: 100., ..New::default()
                });
                let ten = share("10", format!("{name} (10 second average)"), "10 seconds");
                let minute = share("60", format!("{name} (1 minute average)"), "1 minutes");
                let five = share("300", format!("{name} (5 minute average)"), "5 minutes");
                let all = New { id: &format!("{id}Total"), name: title(&format!("Total {name} Stall Time")), description: info(&format!("Amount {stalled}, measured in microseconds")), kind: ULONG, ..New::default() };
                [ten, minute, five, tree.add(&object, all)]
            });
            Lack { file: Watched::new(format!("/proc/pressure/{id}")), ids }
        }))
    }

    pub fn update(&mut self, tree: &mut Tree) {
        for lack in &mut self.0 {
            if !tree.wanted(lack.ids.as_flattened()) {
                continue;
            }
            let text = lack.file.read();
            for (ids, who) in lack.ids.into_iter().zip(["some ", "full "]) {
                let line = text.lines().find_map(|l| l.strip_prefix(who)).unwrap_or_default();
                let numbers: Vec<&str> = line.split(' ').filter_map(|n| Some(n.split_once('=')?.1)).collect();
                for (i, id) in ids.into_iter().enumerate() {
                    let number = numbers.get(i).copied().unwrap_or("0");
                    tree.set(id, if i < 3 { Value::Double(number.parse().unwrap_or(0.)) } else { Value::ULong(number.parse().unwrap_or(0)) });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meminfo() {
        let file = "MemTotal:       1000 kB\nMemFree:         100 kB\nMemAvailable:    600 kB\nBuffers:          50 kB\nCached:          300 kB\nSwapCached:        7 kB\nSwapTotal:       400 kB\nSwapFree:        390 kB\nSlab:             20 kB\nHugePages_Total:       0\n";
        assert_eq!(amounts(file).map(|n| n / 1024), [1000, 400, 600, 530, 320, 50, 400, 10, 390]);
        assert_eq!(amounts(""), [0; 9]);
    }
}
