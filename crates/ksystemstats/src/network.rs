// SPDX-FileCopyrightText: 2020 Arjen Hiemstra <ahiemstra@heimr.nl>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Connected network devices: their addresses, and how much goes through them. NetworkManager knows them.
use crate::source::line;
use crate::tree::{How, Id, New, Source, Tree, Unit, Value};
use crate::words::{say, title};
use anyhow::Result;
use saphirre_kde::bus::{self, Changes, Objects, Properties, list, number, path, text};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Instant;
use zbus::Connection;
use zbus::zvariant::OwnedValue;

pub const SERVICE: &str = "org.freedesktop.NetworkManager";

/// Network, then address, gateway, mask, address with length and name servers, first of version 4.
type Texts = [String; 11];

/// A device that is connected.
#[derive(Clone, Debug, Default, PartialEq)]
struct Link {
    interface: String,
    /// The one with the addresses. For a modem it's another one.
    counters: String,
    /// Where the strength of the signal comes from.
    access_point: Option<String>,
    /// In percent, when the rest was read.
    signal: i32,
    texts: Texts,
}

struct Device {
    link: Link,
    object: String,
    texts: [Id; 11],
    signal: Id,
    /// Download and upload: bytes and bits per second, and all bytes.
    traffic: [[Id; 3]; 2],
    before: Option<(Instant, [u64; 2])>,
}

const TRAFFIC: [[(&str, &str, &str, Unit); 3]; 2] = [
    [("download", "Download Rate", "Download", Unit::ByteRate), ("downloadBits", "Download Rate", "Download", Unit::BitRate), ("totalDownload", "Total Downloaded", "Downloaded", Unit::Byte)],
    [("upload", "Upload Rate", "Upload", Unit::ByteRate), ("uploadBits", "Upload Rate", "Upload", Unit::BitRate), ("totalUpload", "Total Uploaded", "Uploaded", Unit::Byte)],
];

fn short(of: &str, name: &str, short: &str) -> String { say(&format!("@title Short {of} {name}"), short) }

impl Device {
    fn new(tree: &mut Tree, link: Link) -> Self {
        let object = format!("network/{}", link.interface);
        let mut add = |id: &str, name: &str, hint: &str, brief: &str| tree.add(&object, New { id, name: title(name), short: short("of", hint, brief), prefix: true, ..New::default() });
        let mut texts = vec![add("network", "Network Name", "Network Name", "Name")];
        for v in ["4", "6"] {
            for (id, name, hint, brief) in [
                ("address", " Address", " Address", ""),
                ("gateway", " Gateway", " Gateway", " Gateway"),
                ("subnet", " Subnet Mask", " Subnet Mask", " Subnet Mask"),
                ("withPrefixLength", " with Prefix Length", " Prefix Length", ""),
                ("dns", " DNS", " DNS", " DNS"),
            ] {
                texts.push(add(&format!("ipv{v}{id}"), &format!("IPv{v}{name}"), &format!("IPv{v}{hint}"), &format!("IPv{v}{brief}")));
            }
        }
        let signal = tree.add(&object, New {
            id: "signal", name: title("Signal Strength"), short: short("of", "Signal Strength", "Signal"), prefix: true, unit: Unit::Percent, max: 100., rest: Some(Value::Int(0)), ..New::default()
        });
        let traffic = TRAFFIC.map(|way| way.map(|(id, name, brief, unit)| tree.add(&object, New {
            id, name: title(name), short: short("for", name, brief), prefix: true, unit, rest: (!id.starts_with("total")).then_some(Value::Int(0)), ..New::default()
        })));
        let texts = texts.try_into().expect("as many as there are texts");
        tree.set(signal, Value::Int(link.signal));
        let device = Self { link, object, texts, signal, traffic, before: None };
        device.show(tree);
        device
    }

    fn show(&self, tree: &mut Tree) {
        for (id, text) in self.texts.into_iter().zip(&self.link.texts) {
            if !matches!(tree.value(id), Some(Value::Text(old)) if old == *text) {
                tree.set(id, text.clone());
            }
        }
    }

    fn update(&mut self, tree: &mut Tree) {
        if !tree.wanted(self.traffic.as_flattened()) {
            self.before = None;
            return;
        }
        let count = |name| line(format!("/sys/class/net/{}/statistics/{name}_bytes", self.link.counters)).and_then(|t| t.parse::<u64>().ok());
        let (Some(download), Some(upload)) = (count("rx"), count("tx")) else { return };
        let new = (Instant::now(), [download, upload]);
        let old = self.before.replace(new);
        for (i, [rate, bits, total]) in self.traffic.into_iter().enumerate() {
            tree.set(total, Value::ULong(new.1[i]));
            if let Some((time, old)) = old {
                let speed = new.1[i].saturating_sub(old[i]) as f64 / (new.0 - time).as_secs_f64();
                tree.set(rate, Value::ULong(speed.round() as u64));
                tree.set(bits, Value::ULong((8. * speed).round() as u64));
            }
        }
    }
}

/// Address, gateway, mask, address with length, and name servers.
fn addresses(config: Option<&Properties>, servers: impl Fn(&Properties) -> Vec<String>, mask: impl Fn(u32) -> String) -> [String; 5] {
    let first = config.and_then(|c| list::<HashMap<String, OwnedValue>>(c, "AddressData").into_iter().next());
    let Some((config, first)) = config.zip(first) else { return Default::default() };
    let first: Properties = first.into_iter().collect();
    let (address, length) = (text(&first, "address"), number(&first, "prefix") as u32);
    [address.clone(), text(config, "Gateway"), mask(length), format!("{address}/{length}"), servers(config).join(", ")]
}

fn mask4(length: u32) -> String { Ipv4Addr::from(u32::MAX.checked_shl(32u32.saturating_sub(length)).unwrap_or(0)).to_string() }

fn mask6(length: u32) -> String { Ipv6Addr::from(u128::MAX.checked_shl(128u32.saturating_sub(length)).unwrap_or(0)).to_string() }

/// Those that are really there and connected.
fn links(all: &Objects) -> Vec<Link> {
    let get = |path: Option<String>, interface: &str| all.get(&path?)?.get(&format!("{SERVICE}.{interface}"));
    all.values().filter_map(|object| {
        let device = object.get(&format!("{SERVICE}.Device"))?;
        // Cables, Wi-Fi, Bluetooth, modems and DSL.
        if !matches!(number(device, "DeviceType") as u32, 1 | 2 | 5 | 8 | 12) {
            return None;
        }
        let network = text(get(path(device, "ActiveConnection"), "Connection.Active")?, "Id");
        let [a, b, c, d, e] = addresses(get(path(device, "Ip4Config"), "IP4Config"), |p| {
            // In the order of the network, whatever the processor does.
            list::<u32>(p, "Nameservers").iter().map(|n| Ipv4Addr::from(n.to_ne_bytes()).to_string()).collect()
        }, mask4);
        let [f, g, h, i, j] = addresses(get(path(device, "Ip6Config"), "IP6Config"), |p| {
            list::<Vec<u8>>(p, "Nameservers").into_iter().filter_map(|n| Some(Ipv6Addr::from(<[u8; 16]>::try_from(n).ok()?).to_string())).collect()
        }, mask6);
        let interface = text(device, "Interface");
        let counters = Some(text(device, "IpInterface")).filter(|i| !i.is_empty()).unwrap_or_else(|| interface.clone());
        let access_point = object.get(&format!("{SERVICE}.Device.Wireless")).and_then(|w| path(w, "ActiveAccessPoint"));
        let signal = get(access_point.clone(), "AccessPoint").map_or(0, |p| number(p, "Strength") as i32);
        Some(Link { interface, counters, access_point, signal, texts: [network, a, b, c, d, e, f, g, h, i, j] })
    }).collect()
}

/// Without NetworkManager there are at least the names and the traffic.
fn plain_links() -> Vec<Link> {
    fs::read_dir("/sys/class/net").into_iter().flatten().flatten().filter_map(|e| {
        let interface = e.file_name().into_string().ok()?;
        (e.path().join("device").exists() && line(e.path().join("operstate"))? == "up").then(|| {
            let mut texts = Texts::default();
            texts[0].clone_from(&interface);
            Link { counters: interface.clone(), interface, access_point: None, signal: 0, texts }
        })
    }).collect()
}

pub struct Networks(BTreeMap<String, Device>);

impl Networks {
    pub fn new(tree: &mut Tree) -> Self {
        tree.container("network", title("Network Devices"));
        tree.object("network/all", &title("All Network Devices"));
        for (id, name, brief, unit) in TRAFFIC.into_iter().flatten() {
            tree.add("network/all", New { id, name: title(name), short: short("for", name, brief), unit, source: Source::All(How::Add, id), ..New::default() });
        }
        Self(BTreeMap::new())
    }

    /// The access points change all the time, so they are asked only when somebody wants to know.
    pub async fn changes(bus: &Connection) -> Result<Changes> {
        let interfaces = ["Device", "Device.Wireless", "IP4Config", "IP6Config", "Connection.Active"].map(|i| format!("{SERVICE}.{i}"));
        Changes::new(bus, SERVICE, &interfaces.each_ref().map(|i| &**i), "/org/freedesktop/NetworkManager").await
    }

    pub async fn read(bus: &Connection) -> Result<Objects> { bus::objects(bus, SERVICE, "/org/freedesktop").await }

    pub fn change(&mut self, tree: &mut Tree, objects: Option<&Objects>) {
        let links = objects.map_or_else(plain_links, links);
        self.0.retain(|name, d| links.iter().any(|l| l.interface == *name) || { tree.remove(&d.object); false });
        for link in links {
            if let Some(d) = self.0.get_mut(&link.interface) {
                tree.rename(&d.object, &link.texts[0]);
                d.link = link;
                d.show(tree);
            } else if tree.object(&format!("network/{}", link.interface), &link.texts[0]) {
                self.0.insert(link.interface.clone(), Device::new(tree, link));
            }
        }
    }

    /// Whose signal somebody wants to know.
    pub fn signals(&self, tree: &Tree) -> Vec<(Id, String)> {
        self.0.values().filter(|d| tree.wanted(&[d.signal])).filter_map(|d| Some((d.signal, d.link.access_point.clone()?))).collect()
    }

    pub async fn strength(bus: &Connection, access_point: &str) -> Result<Value> {
        Ok(Value::Int(number(&bus::properties(bus, SERVICE, access_point, &format!("{SERVICE}.AccessPoint")).await?, "Strength") as i32))
    }

    pub fn update(&mut self, tree: &mut Tree) { self.0.values_mut().for_each(|d| d.update(tree)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks() {
        assert_eq!([0, 1, 24, 32, 99].map(mask4), ["0.0.0.0", "128.0.0.0", "255.255.255.0", "255.255.255.255", "255.255.255.255"]);
        assert_eq!([0, 64, 128].map(mask6), ["::", "ffff:ffff:ffff:ffff::", "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"]);
    }
}
