// SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2009-2010 Alejandro Fiestas <alex@eyeos.org>, Lukas Tinkl <ltinkl@redhat.com>, and the authors of Solid
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Batteries, of the computer and of what is connected to it. They come from UPower.
use crate::tree::{DOUBLE, INT, Id, New, TEXT, Tree, Unit, Value};
use crate::words::{say, title};
use anyhow::Result;
use saphirre_kde::bus::{self, Changes, Properties, number, text};
use saphirre_kde::text::QtTexts;
use std::collections::BTreeMap;
use zbus::Connection;
use zbus::zvariant::OwnedObjectPath;

pub const SERVICE: &str = "org.freedesktop.UPower";
const DEVICE: &str = "org.freedesktop.UPower.Device";

/// Kinds of devices that have a battery of their own.
fn is_battery(p: &Properties) -> bool {
    match number(p, "Type") as u32 {
        2 | 3 | 5..=8 | 10 | 12 | 14 | 17..=19 | 26 | 28 => true,
        0 => text(p, "NativePath").starts_with("/org/bluez/"),
        _ => false,
    }
}

fn name(p: &Properties, words: &QtTexts) -> String {
    let kind = ["Lithium Ion", "Lithium Polymer", "Lithium Iron Phosphate", "Lead Acid", "Nickel Cadmium", "Nickel Metal Hydride"];
    if let Some(kind) = (number(p, "Technology") as usize).checked_sub(1).and_then(|i| kind.get(i)) {
        return words.get("%1 is battery technology", "%1 Battery").replace("%1", &words.get("battery technology", kind));
    }
    Some(text(p, "Model")).filter(|m| !m.is_empty()).unwrap_or_else(|| text(p, "Vendor"))
}

struct Battery {
    object: String,
    ids: [Id; 6],
}

impl Battery {
    fn new(tree: &mut Tree, object: String, name: &str) -> Self {
        tree.add(&object, New { id: "name", name: title("Name"), kind: TEXT, rest: Some(name.to_owned().into()), ..New::default() });
        let mut add = |id, text, short: Option<&str>, description, unit, kind, max, max_of| tree.add(&object, New {
            id, name: title(text), short: title(short.unwrap_or(text)), description: say("", description), prefix: true, unit, kind, max, max_of, ..New::default()
        });
        let design = add("design", "Design Capacity", None, "Amount of energy that the Battery was designed to hold", Unit::WattHour, DOUBLE, 0., None);
        let capacity = add("capacity", "Current Capacity", None, "Amount of energy that the battery can currently hold", Unit::WattHour, DOUBLE, 0., Some(design));
        let health = add("health", "Health", None, "Percentage of the design capacity that the battery can hold", Unit::Percent, INT, 100., None);
        let charge = add("charge", "Charge", Some("Current Capacity"), "Amount of energy that the battery is currently holding", Unit::WattHour, DOUBLE, 0., Some(capacity));
        let percent = add("chargePercentage", "Charge Percentage", None, "Percentage of the current capacity that the battery is currently holding", Unit::Percent, INT, 100., None);
        let rate = add("chargeRate", "Charging Rate", Some("Charging  Rate"), "Power that the battery is being charged with (positive) or discharged (negative)", Unit::Watt, DOUBLE, 0., None);
        Self { object, ids: [design, capacity, health, charge, percent, rate] }
    }

    fn update(&self, tree: &mut Tree, p: &Properties) {
        let [design, full, energy, rate] = ["EnergyFullDesign", "EnergyFull", "Energy", "EnergyRate"].map(|k| number(p, k));
        let round = |key| Value::Int(number(p, key).round() as i32);
        // Nothing is known.
        let percent = if number(p, "BatteryLevel") == 0. && p.contains_key("BatteryLevel") { Value::Int(-1) } else { round("Percentage") };
        // Not every battery says with the sign which way it goes.
        let rate = match number(p, "State") as u32 {
            1 => rate.abs(),
            2 => -rate.abs(),
            _ => -rate,
        };
        let values = [design.into(), full.into(), round("Capacity"), energy.into(), percent, rate.into()];
        for (id, value) in self.ids.into_iter().zip(values) {
            if tree.value(id).as_ref() != Some(&value) {
                tree.set(id, value);
            }
        }
        tree.set_max(self.ids[0], design);
        tree.set_min(self.ids[0], design);
    }
}

#[derive(Default)]
pub struct Batteries {
    all: BTreeMap<String, Battery>,
    words: QtTexts,
}

impl Batteries {
    pub fn new(tree: &mut Tree) -> Self {
        tree.container("power", title("Power"));
        Self { all: BTreeMap::new(), words: QtTexts::load("solid6_qt") }
    }

    pub async fn changes(bus: &Connection) -> Result<Changes> { Changes::new(bus, SERVICE, &[DEVICE], "/org/freedesktop/UPower").await }

    pub async fn read(bus: &Connection) -> Result<BTreeMap<String, Properties>> {
        let reply = bus.call_method(Some(SERVICE), "/org/freedesktop/UPower", Some(SERVICE), "EnumerateDevices", &()).await?;
        let mut all = BTreeMap::new();
        for path in reply.body().deserialize::<Vec<OwnedObjectPath>>()? {
            // It may be gone by now.
            if let Ok(p) = bus::properties(bus, SERVICE, path.as_str(), DEVICE).await {
                all.insert(path.as_str().to_owned(), p);
            }
        }
        Ok(all)
    }

    pub fn update(&mut self, tree: &mut Tree, mut devices: BTreeMap<String, Properties>) {
        devices.retain(|_, p| is_battery(p));
        self.all.retain(|path, b| devices.contains_key(path) || { tree.remove(&b.object); false });
        for (path, p) in devices {
            if !self.all.contains_key(&path) {
                let serial = text(&p, "Serial");
                let id = if serial.is_empty() { path.rsplit('/').next().unwrap_or(&path) } else { &serial };
                let (object, name) = (format!("power/{id}"), name(&p, &self.words));
                if !tree.object(&object, &name) {
                    continue;
                }
                self.all.insert(path.clone(), Battery::new(tree, object, &name));
            }
            self.all[&path].update(tree, &p);
        }
    }
}
