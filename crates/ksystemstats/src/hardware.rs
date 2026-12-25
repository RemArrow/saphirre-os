// SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! All temperatures, fans and voltages that no other part takes care of.
use crate::chips::{Chip, Feature, Meter};
use crate::tree::{Id, New, Tree, Unit, Value};
use crate::words::{hardware, say};

/// What the board calls it, or at least a word instead of the abbreviation.
fn name(f: &Feature) -> String {
    let (short, long) = match f.unit {
        Unit::Volt => ("in", "Voltage %1"),
        Unit::Rpm => ("fan", "Fan %1"),
        Unit::Celsius => ("temp", "Temperature %1"),
        _ => return f.label.clone(),
    };
    // Anywhere in the text, as KDE does it.
    let number = f.label.match_indices(short).find_map(|(at, _)| {
        let rest = &f.label[at + short.len()..];
        Some(&rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())]).filter(|n| !n.is_empty())
    });
    number.map_or_else(|| f.label.clone(), |n| hardware(long, n))
}

pub fn add(tree: &mut Tree, object: &str, id: &str, f: &Feature, prefix: bool) -> Id {
    tree.add(object, New { id, name: name(f), prefix, unit: f.unit, min: f.min, max: f.max, rest: Some(Value::Int(0)), ..New::default() })
}

pub struct Hardware(Vec<(Id, Meter)>);

impl Hardware {
    pub fn new(tree: &mut Tree, chips: &[Chip]) -> Self {
        tree.container("lmsensors", say("", "Hardware Sensors"));
        let mut all = Vec::new();
        for chip in chips.iter().filter(|c| !matches!(&*c.prefix, "coretemp" | "k10temp" | "amdgpu")) {
            let object = format!("lmsensors/{}", chip.name);
            if tree.object(&object, &chip.name) {
                all.extend(chip.features.iter().map(|f| (add(tree, &object, &f.id, f, false), f.meter)));
            }
        }
        Self(all)
    }

    pub fn update(&self, tree: &mut Tree) {
        for (id, meter) in &self.0 {
            if tree.wanted(&[*id]) {
                tree.put(*id, meter.read().map(Value::Double));
            }
        }
    }
}
