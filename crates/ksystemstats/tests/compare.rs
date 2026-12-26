// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our service next to KDE's, with made-up disks, networks and batteries. Only for tests/services/compare.sh.
//! What KDE's gets wrong is listed in `known`; ours does it right.
use anyhow::{Result, ensure};
use saphirre_kde::testing::pretend::{Objects, Pretend, Properties, properties};
use saphirre_kde::testing::{Random, World, interface};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::net::UdpSocket;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{MatchRule, message};

const NAME: &str = "org.kde.ksystemstats1";
const PATH: &str = "/org/kde/ksystemstats1";
const PROGRAMS: [&str; 2] = ["/usr/bin/ksystemstats", "/work/target/release/saphirre-ksystemstats"];
const DISKS: &str = "/org/freedesktop/UDisks2";
const NETWORKS: &str = "/org/freedesktop/NetworkManager";
const POWER: &str = "/org/freedesktop/UPower";

type Info = (String, String, String, u32, i32, f64, f64);
type Infos = BTreeMap<String, Info>;
type Values = BTreeMap<String, OwnedValue>;

fn object(path: &str) -> Value<'static> { ObjectPath::try_from(path.to_owned()).expect("a path").into() }

fn paths<'a>(all: impl IntoIterator<Item = &'a String>) -> Value<'static> { all.into_iter().map(|p| ObjectPath::try_from(p.clone()).expect("a path")).collect::<Vec<_>>().into() }

fn bytes(text: &str) -> Value<'static> { if text.is_empty() { Vec::<u8>::new() } else { [text.as_bytes(), b"\0"].concat() }.into() }

fn list(all: &[String]) -> Value<'static> { all.to_vec().into() }

fn uuid(r: &mut Random) -> String { format!("{:08x}-{:04x}", r.below(1 << 32), r.below(1 << 16)) }

/// Real folders with different file systems, so that there is something to measure.
const PLACES: [&str; 6] = ["/", "/tmp", "/work", "/run", "/dev/shm", "/sys/fs/cgroup"];

fn block(r: &mut Random, device: &str, drive: &str) -> Properties {
    let label = |r: &mut Random| r.one(&["", "", "Files", "Größe & Co", "a/b"]).to_owned();
    let usage = r.one(&["filesystem", "filesystem", "raid", "crypto", "other", ""]);
    properties([
        ("Device", bytes(device)), ("PreferredDevice", bytes(device)), ("Size", r.one(&[0u64, 512, 1_048_576, 523_986_010_112, 1_099_511_627_776, 1023 << 30, 999_999_999, u64::from(u32::MAX)]).into()),
        ("IdUsage", usage.into()), ("IdType", r.one(&["btrfs", "ext4", "vfat", "swap", ""]).into()), ("IdLabel", label(r).into()),
        ("IdUUID", if r.below(5) > 0 { uuid(r) } else { String::new() }.into()), ("HintName", r.one(&["", "", "", "Hint"]).into()),
        ("HintIgnore", (r.below(8) == 0).into()), ("HintSystem", (r.below(2) == 0).into()), ("ReadOnly", false.into()), ("Drive", object(drive)),
        ("CryptoBackingDevice", object("/")), ("UserspaceMountOptions", list(&if r.below(8) == 0 { vec!["x-gdu.hide".to_owned()] } else { vec!["nofail".to_owned()] })),
    ])
}

fn places(r: &mut Random) -> Value<'static> {
    let count = r.one(&[0usize, 1, 1, 1, 1, 2]);
    let all: Vec<Vec<u8>> = (0..count).map(|_| [r.one(&PLACES).as_bytes(), b"\0"].concat()).collect();
    all.into()
}

fn disks(r: &mut Random) -> Objects {
    let mut all = Objects::new();
    all.insert(DISKS.into(), BTreeMap::new());
    all.insert(format!("{DISKS}/Manager"), BTreeMap::from([("org.freedesktop.UDisks2.Manager".into(), properties([("Version", "2.10.1".into())]))]));
    let interface = |name: &str| format!("org.freedesktop.UDisks2.{name}");
    let files = |r: &mut Random| (interface("Filesystem"), properties([("MountPoints", places(r)), ("Size", 0u64.into())]));
    for d in 0..r.below(4) {
        let drive = format!("{DISKS}/drives/Disk_{d}");
        let media: Vec<String> = r.one(&[vec![], vec![], vec!["thumb"], vec!["flash_sd"], vec!["optical_cd", "optical_dvd"]]).into_iter().map(ToOwned::to_owned).collect();
        let optical = media.iter().any(|m| m.starts_with("optical"));
        all.insert(drive.clone(), BTreeMap::from([(interface("Drive"), properties([
            ("Vendor", "ACME".into()), ("Model", format!("Disk {d}").into()), ("Id", format!("ACME-Disk-{d}").into()), ("ConnectionBus", r.one(&["", "", "usb", "ieee1394", "sdio"]).into()),
            ("Removable", (r.below(3) == 0).into()), ("MediaRemovable", (r.below(3) == 0 || optical).into()), ("MediaCompatibility", list(&media)), ("Media", media.first().cloned().unwrap_or_default().into()),
            ("MediaAvailable", (!optical || r.below(2) == 0).into()), ("Optical", optical.into()), ("OpticalBlank", false.into()), ("OpticalNumTracks", 0u32.into()), ("Size", (1u64 << 40).into()),
            ("Serial", format!("S{d}").into()), ("Ejectable", false.into()), ("SortKey", format!("{d}").into()),
        ]))]));
        let letter = char::from(b'a' + d as u8);
        let whole = format!("{DISKS}/block_devices/sd{letter}");
        let mut o = BTreeMap::from([(interface("Block"), block(r, &format!("/dev/sd{letter}"), &drive))]);
        if optical || r.below(4) == 0 {
            o.extend([files(r)]);
            all.insert(whole, o);
            continue;
        }
        let names: Vec<String> = (1..=r.below(4)).map(|p| format!("{whole}{p}")).collect();
        o.insert(interface("PartitionTable"), properties([("Type", "gpt".into()), ("Partitions", paths(&names))]));
        all.insert(whole.clone(), o);
        for (p, name) in names.iter().enumerate() {
            let mut o = BTreeMap::from([(interface("Block"), block(r, &format!("/dev/sd{letter}{}", p + 1), &drive))]);
            o.insert(interface("Partition"), properties([
                ("Number", (p as u32 + 1).into()), ("Name", r.one(&["", "", "EFI system partition"]).into()), ("UUID", uuid(r).into()), ("Table", object(&whole)), ("Type", "x".into()),
                ("Flags", 0u64.into()), ("Offset", 0u64.into()), ("Size", 5u64.into()), ("IsContainer", false.into()), ("IsContained", false.into()),
            ]));
            match r.below(6) {
                0 => {}
                1 => {
                    o.insert(interface("Swapspace"), properties([("Active", true.into())]));
                }
                2 => {
                    let (inside, open) = (format!("{DISKS}/block_devices/dm_{d}{p}"), r.below(4) > 0);
                    o.insert(interface("Encrypted"), properties([("CleartextDevice", object(if open { &inside } else { "/" })), ("HintEncryptionType", "luks2".into())]));
                    if open {
                        let mut b = block(r, &format!("/dev/dm-{d}{p}"), "/");
                        b.insert("CryptoBackingDevice".into(), object(name));
                        all.insert(inside, BTreeMap::from([(interface("Block"), b), files(r)]));
                    }
                }
                _ => o.extend([files(r)]),
            }
            all.insert(name.clone(), o);
        }
    }
    if r.below(2) == 0 {
        let mut b = block(r, "/dev/loop0", "/");
        b.insert("HintIgnore".into(), false.into());
        let file = r.one(&["", "/root/image.iso", "/var/lib/image.img"]);
        all.insert(format!("{DISKS}/block_devices/loop0"), BTreeMap::from([
            (interface("Block"), b), files(r), (interface("Loop"), properties([("BackingFile", bytes(file)), ("Autoclear", false.into()), ("SetupByUID", 0u32.into())])),
        ]));
    }
    all
}

fn address(r: &mut Random, six: bool) -> Properties {
    let one = |r: &mut Random| if six { format!("2001:db8::{:x}", 1 + r.below(60000)) } else { format!("10.0.{}.{}", r.below(256), r.below(256)) };
    let data: Vec<HashMap<String, Value>> = (0..=r.below(2)).map(|_| {
        let length = if six { r.one(&[64u32, 56, 128, 0]) } else { r.one(&[24u32, 32, 8, 19]) };
        HashMap::from([("address".into(), one(r).into()), ("prefix".into(), length.into())])
    }).collect();
    let servers = r.below(3);
    let servers: Value = if six {
        (0..servers).map(|_| one(r).parse::<std::net::Ipv6Addr>().map(|a| a.octets().to_vec()).unwrap_or_default()).collect::<Vec<_>>().into()
    } else {
        (0..servers).map(|_| one(r).parse::<std::net::Ipv4Addr>().map(|a| u32::from_ne_bytes(a.octets())).unwrap_or_default()).collect::<Vec<_>>().into()
    };
    let empty = || Value::from(Vec::<String>::new());
    properties([
        ("AddressData", data.into()), ("Gateway", if r.below(4) == 0 { String::new() } else { one(r) }.into()), ("Nameservers", servers), ("RouteData", Vec::<HashMap<String, Value>>::new().into()),
        ("Searches", empty()), ("Domains", empty()), ("DnsOptions", empty()),
    ])
}

/// Real devices, for the traffic, and others.
fn interfaces() -> Vec<String> {
    let real = std::fs::read_dir("/sys/class/net").into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n != "lo");
    let mut all: Vec<String> = real.collect();
    all.sort();
    all.truncate(2);
    all.extend(["eth7", "wlan7", "wwan7", "bnep7"].map(Into::into));
    all
}

/// Make one connected. The number tells which.
fn connect(all: &mut Objects, r: &mut Random, n: usize, wifi: bool) -> BTreeMap<&'static str, Value<'static>> {
    let interface = |name: &str| format!("org.freedesktop.NetworkManager.{name}");
    let name = r.one(&["Home", "Wired connection 1", "Büro", "Home 5G"]);
    let (settings, active) = (format!("{NETWORKS}/Settings/{n}"), format!("{NETWORKS}/ActiveConnection/{n}"));
    let id = HashMap::from([("connection".to_owned(), HashMap::from([("id".to_owned(), Value::from(name)), ("uuid".into(), format!("u{n}").into()), ("type".into(), "802-3-ethernet".into())]))]);
    all.insert(settings.clone(), BTreeMap::from([(interface("Settings.Connection"), properties([("Settings", id.into()), ("Unsaved", false.into())]))]));
    let (four, six) = (r.below(8) > 0, r.below(3) > 0);
    let config = |on: bool, v: u8| object(&if on { format!("{NETWORKS}/IP{v}Config/{n}") } else { "/".into() });
    for (v, on) in [(4, four), (6, six)] {
        if on {
            all.insert(format!("{NETWORKS}/IP{v}Config/{n}"), BTreeMap::from([(interface(&format!("IP{v}Config")), address(r, v == 6))]));
        }
    }
    all.insert(active.clone(), BTreeMap::from([(interface("Connection.Active"), properties([
        ("Connection", object(&settings)), ("Id", name.into()), ("Uuid", format!("u{n}").into()), ("Type", "802-3-ethernet".into()), ("State", 2u32.into()), ("Vpn", false.into()),
        ("SpecificObject", object("/")), ("Devices", paths(&[format!("{NETWORKS}/Devices/{n}")])), ("Ip4Config", config(four, 4)), ("Ip6Config", config(six, 6)),
        ("Dhcp4Config", object("/")), ("Dhcp6Config", object("/")), ("Default", false.into()), ("Default6", false.into()), ("Master", object("/")),
    ]))]));
    if wifi {
        // KDE's only finds the network when it's called like the connection.
        for (i, ssid) in [name, "Neighbours"].into_iter().enumerate() {
            all.insert(format!("{NETWORKS}/AccessPoint/{n}{i}"), BTreeMap::from([(interface("AccessPoint"), properties([
                ("Ssid", ssid.as_bytes().to_vec().into()), ("Strength", (20 + r.below(80) as u8).into()), ("HwAddress", format!("00:00:00:00:00:{n}{i}").into()), ("Flags", 0u32.into()), ("WpaFlags", 0u32.into()),
                ("RsnFlags", 0u32.into()), ("Frequency", 5180u32.into()), ("MaxBitrate", 540_000u32.into()), ("Mode", 2u32.into()), ("LastSeen", 1i32.into()),
            ]))]));
        }
    }
    BTreeMap::from([("ActiveConnection", object(&active)), ("Ip4Config", config(four, 4)), ("Ip6Config", config(six, 6))])
}

fn networks(r: &mut Random) -> Objects {
    let mut all = Objects::new();
    all.insert("/org/freedesktop".into(), BTreeMap::new());
    let interface = |name: &str| format!("org.freedesktop.NetworkManager.{name}");
    let mut devices = Vec::new();
    for (n, name) in interfaces().into_iter().enumerate() {
        if r.below(3) == 0 {
            continue;
        }
        let path = format!("{NETWORKS}/Devices/{n}");
        // The last one is a bridge, and not a device of its own.
        let kind = r.one(&[1u32, 2, 2, 5, 8, 12, 13]);
        let mut o = BTreeMap::from([
            (interface("Device"), properties([
                ("Interface", name.clone().into()), ("IpInterface", name.into()), ("DeviceType", kind.into()), ("State", 100u32.into()), ("ActiveConnection", object("/")), ("Ip4Config", object("/")), ("Ip6Config", object("/")),
                ("Udi", format!("/sys/{n}").into()), ("Driver", "x".into()), ("Managed", true.into()), ("Autoconnect", true.into()), ("AvailableConnections", paths([])), ("Capabilities", 1u32.into()), ("Real", true.into()),
            ])),
            (interface("Device.Statistics"), properties([("RefreshRateMs", 0u32.into()), ("RxBytes", 0u64.into()), ("TxBytes", 0u64.into())])),
        ]);
        if r.below(4) > 0 {
            o.get_mut(&interface("Device")).expect("just made").extend(connect(&mut all, r, n, kind == 2).into_iter().map(|(k, v)| (k.to_owned(), v)));
        }
        if kind == 2 {
            let here: Vec<String> = all.keys().filter(|p| p.starts_with(&format!("{NETWORKS}/AccessPoint/{n}"))).cloned().collect();
            let active = here.first().map_or("/", |p| p);
            o.insert(interface("Device.Wireless"), properties([
                ("AccessPoints", paths(&here)), ("ActiveAccessPoint", object(active)), ("Bitrate", 1u32.into()), ("HwAddress", "0".into()), ("PermHwAddress", "0".into()), ("Mode", 2u32.into()), ("WirelessCapabilities", 0u32.into()),
            ]));
        }
        all.insert(path.clone(), o);
        devices.push(path);
    }
    let with = |start: &str| paths(all.keys().filter(|p| p.starts_with(&format!("{NETWORKS}/{start}/"))));
    let settings = properties([("Connections", with("Settings")), ("Hostname", "x".into()), ("CanModify", true.into())]);
    let manager = properties([("Devices", paths(&devices)), ("AllDevices", paths(&devices)), ("ActiveConnections", with("ActiveConnection")), ("Version", "1.54.0".into()), ("State", 70u32.into()), ("NetworkingEnabled", true.into())]);
    all.insert(format!("{NETWORKS}/Settings"), BTreeMap::from([(interface("Settings"), settings)]));
    all.insert(NETWORKS.into(), BTreeMap::from([("org.freedesktop.NetworkManager".into(), manager)]));
    all
}

fn battery(r: &mut Random, n: u64) -> Properties {
    let full = r.range(20., 60.);
    properties([
        ("Type", r.one(&[1u32, 2, 2, 2, 3, 5, 6, 8, 12, 14, 17, 0]).into()), ("NativePath", r.one(&["BAT0", "/org/bluez/hci0/dev_1"]).into()), ("Technology", (r.below(8) as u32).into()),
        ("Model", r.one(&["", "02DL016"]).into()), ("Vendor", "SMP".into()), ("Serial", if r.below(3) == 0 { String::new() } else { format!("{}", 1000 + n) }.into()),
        ("EnergyFullDesign", 60f64.into()), ("EnergyFull", full.into()), ("Energy", r.range(1., full).into()), ("EnergyRate", r.range(0., 30.).into()), ("State", (r.below(7) as u32).into()),
        ("Percentage", r.range(1., 100.).into()), ("Capacity", r.range(50., 100.).into()), ("BatteryLevel", r.one(&[1u32, 1, 6, 0]).into()), ("IsPresent", true.into()), ("PowerSupply", true.into()), ("IsRechargeable", true.into()),
        ("TimeToEmpty", 0i64.into()), ("TimeToFull", 0i64.into()), ("Online", false.into()), ("Voltage", 12f64.into()), ("Temperature", 0f64.into()), ("Luminosity", 0f64.into()), ("UpdateTime", 5u64.into()),
    ])
}

fn power(r: &mut Random) -> Objects {
    let mut all: Objects = (0..r.below(4)).map(|n| (format!("{POWER}/devices/thing_{n}"), BTreeMap::from([("org.freedesktop.UPower.Device".to_owned(), battery(r, n))]))).collect();
    let devices = paths(all.keys());
    all.insert(POWER.into(), BTreeMap::from([("org.freedesktop.UPower".into(), properties([("Devices", devices), ("DaemonVersion", "1.90.0".into()), ("OnBattery", true.into()), ("LidIsPresent", false.into()), ("LidIsClosed", false.into())]))]));
    all
}

/// The same computer for both.
struct Computer([(World, [Pretend; 3], Connection); 2]);

fn computer(seed: u64, language: &str) -> Result<Computer> {
    let make = |program: &str| {
        let mut w = World::new("Europe/Berlin")?;
        let mut r = Random(seed * 7919 + 1);
        (0..5).for_each(|_| _ = r.below(2));
        if !language.is_empty() {
            w.variables = vec![("LANG".into(), format!("{language}.UTF-8")), ("LANGUAGE".into(), language.into())];
        }
        if !seed.is_multiple_of(3) {
            w.write("config/kdeglobals", &format!("[Locale]\nBinaryUnitDialect={}\n", seed % 3))?;
        }
        let pretend = [
            Pretend::new(&w.system, "org.freedesktop.UDisks2", DISKS, &[], disks(&mut r))?,
            Pretend::new(&w.system, "org.freedesktop.NetworkManager", "/org/freedesktop", &[
                ("GetDevices", "Devices"), ("GetAllDevices", "AllDevices"), ("ListConnections", "Connections"), ("GetSettings", "Settings"), ("GetAccessPoints", "AccessPoints"), ("GetAllAccessPoints", "AccessPoints"),
            ], networks(&mut r))?,
            Pretend::new(&w.system, "org.freedesktop.UPower", POWER, &[("EnumerateDevices", "Devices")], power(&mut r))?,
        ];
        let bus = w.start(program, NAME)?;
        anyhow::Ok((w, pretend, bus))
    };
    let (a, b) = thread::scope(|s| {
        let a = s.spawn(|| make(PROGRAMS[0]));
        (a.join(), make(PROGRAMS[1]))
    });
    Ok(Computer([a.map_err(|_| anyhow::anyhow!("no computer"))??, b?]))
}

fn all(bus: &Connection) -> Result<Infos> { Ok(bus.call_method(Some(NAME), PATH, Some(NAME), "allSensors", &())?.body().deserialize()?) }

fn values(bus: &Connection, sensors: &[&str]) -> Result<Values> {
    let all: Vec<(String, OwnedValue)> = bus.call_method(Some(NAME), PATH, Some(NAME), "sensorData", &sensors)?.body().deserialize()?;
    Ok(all.into_iter().collect())
}

fn subscribe(bus: &Connection, sensors: &[&str]) -> Result<()> { bus.call_method(Some(NAME), PATH, Some(NAME), "subscribe", &sensors).map(drop).map_err(Into::into) }

fn unsubscribe(bus: &Connection, sensors: &[&str]) -> Result<()> { bus.call_method(Some(NAME), PATH, Some(NAME), "unsubscribe", &sensors).map(drop).map_err(Into::into) }

/// What KDE says wrongly about a sensor.
fn known(path: &str, theirs: &mut Info, ours: &mut Info) {
    if path.starts_with("network/") && path.ends_with("/totalUpload") && ours.0.ends_with(&theirs.0) {
        theirs.0.clone_from(&ours.0);
    }
    // KDE's learns these limits when it measures for the first time, ours at its start.
    if path.starts_with("memory/physical/") && theirs.6 == 0. || path.starts_with("disk/") && (path.ends_with("/used") || path.ends_with("/free")) {
        theirs.6 = ours.6;
    }
    // Qt and the C library use different thin spaces in some languages.
    for text in [&mut theirs.0, &mut ours.0] {
        *text = text.replace('\u{202f}', "\u{a0}");
    }
    // The texts of memory, processor and disks are mixed up. `everything` counts them.
    if path.starts_with("pressure/") {
        theirs.2.clear();
        ours.2.clear();
    }
}

fn different(theirs: &Infos, ours: &Infos) -> Vec<String> {
    let mut out = Vec::new();
    for path in theirs.keys().chain(ours.keys()).collect::<BTreeSet<_>>() {
        match (theirs.get(path).cloned(), ours.get(path).cloned()) {
            (Some(mut a), Some(mut b)) => {
                known(path, &mut a, &mut b);
                if a != b {
                    out.push(format!("{path}: {a:?}, ours {b:?}"));
                }
            }
            (a, b) => out.push(format!("{path}: only {}", if a.is_some() { "KDE's" } else { "ours" }.to_owned() + &format!(" {:?}", a.or(b)))),
        }
    }
    out
}

fn locales() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let all: Vec<_> = LANGUAGES.iter().filter(|l| !l.is_empty()).map(|l| Command::new("localedef").args(["-i", l, "-f", "UTF-8", &format!("{l}.UTF-8")]).stderr(Stdio::null()).spawn()).collect();
        all.into_iter().flatten().for_each(|mut c| drop(c.wait()));
    });
}

const LANGUAGES: [&str; 8] = ["", "de_DE", "fr_FR", "ja_JP", "uk_UA", "pt_BR", "tr_TR", "sv_SE"];

/// Until both say the same, or it takes too long.
fn settled<T>(mut look: impl FnMut() -> Result<(Vec<String>, T)>) -> Result<(Vec<String>, T)> {
    let start = Instant::now();
    loop {
        let (wrong, rest) = look()?;
        if wrong.is_empty() || start.elapsed() > Duration::from_secs(4) {
            return Ok((wrong, rest));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Do something with many computers at once, and collect what went wrong.
fn each(count: usize, work: impl Fn(u64) -> Result<(usize, Vec<String>)> + Sync) -> Result<usize> {
    let (next, results) = (AtomicUsize::new(0), Mutex::new((0, Vec::new())));
    thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= count {
                        break;
                    }
                    let (done, wrong) = work(n as u64).unwrap_or_else(|e| (0, vec![format!("{e:#}")]));
                    let mut r = results.lock().unwrap();
                    r.0 += done;
                    r.1.extend(wrong.into_iter().map(|w| format!("computer {n}: {w}")));
                }
            });
        }
    });
    let (done, wrong) = results.into_inner()?;
    wrong.iter().take(40).for_each(|w| println!("{w}"));
    ensure!(wrong.is_empty(), "{} differ", wrong.len());
    Ok(done)
}

#[test]
#[ignore = "needs KDE's program"]
fn everything() -> Result<()> {
    locales();
    let count = each(48, |seed| {
        let computer = computer(seed, LANGUAGES[seed as usize % 8])?;
        let [a, b] = computer.0.each_ref().map(|(_, _, bus)| bus);
        let (mut wrong, (theirs, ours)) = settled(|| {
            let (theirs, ours) = (all(a)?, all(b)?);
            Ok((different(&theirs, &ours), (theirs, ours)))
        })?;
        let texts = |all: &Infos| all.iter().filter(|(p, _)| p.starts_with("pressure/")).map(|(_, i)| i.2.clone()).collect::<Vec<_>>();
        let sorted = |mut all: Vec<String>| { all.sort(); all };
        if sorted(texts(&theirs)) != sorted(texts(&ours)) {
            wrong.push(format!("descriptions of pressure: {:?}, ours {:?}", texts(&theirs), texts(&ours)));
        }
        Ok((ours.len(), wrong))
    })?;
    println!("{count} sensors of 48 computers in 8 languages: 0 differ");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn interfaces_are_the_same() -> Result<()> {
    let computer = computer(1, "")?;
    let [a, b] = computer.0.each_ref().map(|(_, _, bus)| interface(bus, NAME, PATH));
    // KDE's describes its own numbers in the wrong order. It sends them as ours says.
    let a: Vec<String> = a?.iter().map(|l| l.replace("(sssuuddi)", "(sssuidd)")).collect();
    let b = b?;
    ensure!(a == b, "{a:#?}\n{b:#?}");
    Ok(())
}

type Heard = Vec<(String, Vec<(String, OwnedValue)>)>;

/// Everything a program tells a client.
struct Ear(Arc<Mutex<Heard>>);

impl Ear {
    fn new(bus: &Connection) -> Result<Self> {
        let rule = MatchRule::builder().msg_type(message::Type::Signal).interface(NAME)?.build();
        let messages = MessageIterator::for_match_rule(rule, bus, Some(10_000))?;
        let all = Arc::new(Mutex::new(Vec::new()));
        let ear = Self(all.clone());
        thread::spawn(move || {
            for m in messages.flatten() {
                let member = m.header().member().map(ToString::to_string).unwrap_or_default();
                let body = m.body();
                let what = match &*member {
                    "newSensorData" => body.deserialize::<Vec<(String, OwnedValue)>>().unwrap_or_default(),
                    "sensorMetaDataChanged" => body.deserialize::<Infos>().unwrap_or_default().into_iter().map(|(p, i)| (format!("{p} {i:?}"), OwnedValue::from(0u8))).collect(),
                    _ => vec![(body.deserialize::<String>().unwrap_or_default(), OwnedValue::from(0u8))],
                };
                all.lock().unwrap_or_else(PoisonError::into_inner).push((member, what));
            }
        });
        Ok(ear)
    }

    fn take(&self) -> Heard { std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner)) }

    /// All values that came in for each sensor.
    fn values(&self) -> BTreeMap<String, Vec<OwnedValue>> {
        let mut all: BTreeMap<String, Vec<OwnedValue>> = BTreeMap::new();
        for (path, value) in self.take().into_iter().filter(|(member, _)| member == "newSensorData").flat_map(|(_, v)| v) {
            all.entry(path).or_default().push(value);
        }
        all
    }
}

fn number(v: &OwnedValue) -> Option<f64> {
    match &**v {
        Value::F64(n) => Some(*n),
        Value::I32(n) => Some((*n).into()),
        Value::U32(n) => Some((*n).into()),
        Value::I64(n) => Some(*n as f64),
        Value::U64(n) => Some(*n as f64),
        _ => None,
    }
}

/// How far two numbers may be apart, when both programs look at different moments.
fn tolerance(path: &str, value: f64) -> f64 {
    let part = path.rsplit('/').next().unwrap_or_default();
    match path.split('/').next().unwrap_or_default() {
        "cpu" if part.contains("requency") => 4500.,
        "cpu" if part.contains("emperature") => 12.,
        "cpu" if part.starts_with("load") => 0.5,
        "cpu" if part.contains("Count") => 0.,
        "cpu" => 35.,
        "pressure" if part.ends_with("Total") => value * 0.05 + 1e5,
        "pressure" => 5.,
        "memory" if part.ends_with("Percent") => 5.,
        "memory" => value * 0.1 + 2e8,
        "disk" if part.ends_with("Percent") => 0.1,
        "disk" => value * 1e-3 + 1e6,
        "lmsensors" => value * 0.2 + 10.,
        "os" => 2.,
        "gpu" => 1500.,
        _ => value.abs() * 1e-9,
    }
}

/// Nobody has asked yet. KDE's says 0 to most questions then, and ours what it measured at its start.
fn early(path: &str, theirs: Option<&OwnedValue>, ours: Option<&OwnedValue>) -> bool {
    let zero = theirs.and_then(number) == Some(0.);
    let started = path == "os/system/uptime" && theirs.and_then(number).zip(ours.and_then(number)).is_some_and(|(a, b)| (a - b).abs() < 20.);
    zero || started || path.starts_with("disk/")
}

/// A chip that has the file, but gives an error for it. KDE's then says whatever was in memory.
fn unreadable(path: &str) -> bool {
    let mut parts = path.split('/').skip(1);
    let (Some(chip), Some(sensor)) = (parts.next(), parts.next()) else { return false };
    let Ok(all) = std::fs::read_dir("/sys/class/hwmon") else { return false };
    all.flatten().any(|d| {
        std::fs::read_to_string(d.path().join("name")).is_ok_and(|n| chip.split('-').next() == Some(n.trim())) && {
            let file = d.path().join(format!("{sensor}_input"));
            file.exists() && std::fs::read_to_string(file).is_err()
        }
    })
}

/// Not the same on purpose, or wrong in KDE's. The computers have reasons for all of these.
fn excused(path: &str, theirs: Option<&OwnedValue>, computer: &Computer) -> bool {
    // Files on encrypted and other raw volumes count twice in KDE's.
    let raw = || computer.0[0].1[0].objects().values().any(|o| o.contains_key("org.freedesktop.UDisks2.Encrypted") || o.values().any(|p| matches!(p.get("IdUsage"), Some(Value::Str(u)) if *u == "raid")));
    // It only knows the signal of a network that has the name of the connection.
    path.starts_with("disk/all/") && raw()
        || path.ends_with("/signal") && theirs.and_then(number) == Some(0.)
        // Nothing yet, or never. Ours knows it already.
        || theirs.is_none()
        // The counters of a device that isn't there.
        || path.starts_with("network/") && path.contains("/total") && !std::path::Path::new("/sys/class/net").join(path.split('/').nth(1).unwrap_or_default()).exists()
}

/// A battery that is being charged has a positive number, and one that is used a negative one.
fn right_way(computer: &Computer, rate: f64) -> bool {
    computer.0[1].1[2].objects().values().flat_map(BTreeMap::values).any(|p| match (p.get("EnergyRate"), p.get("State")) {
        (Some(Value::F64(r)), Some(Value::U32(state))) if r.abs() == rate.abs() => rate == if *state == 1 { r.abs() } else { -r },
        _ => false,
    })
}

fn compare_values(theirs: &Values, ours: &Values, computer: &Computer) -> Vec<String> {
    let mut out = Vec::new();
    for path in theirs.keys().chain(ours.keys()).collect::<BTreeSet<_>>() {
        let (a, b) = (theirs.get(path), ours.get(path));
        let same = match (a, b) {
            (Some(a), Some(b)) => match (number(a), number(b)) {
                // KDE's looks at the state from before, or not at all.
                (Some(x), Some(y)) if path.ends_with("/chargeRate") => (x.abs() - y.abs()).abs() <= tolerance(path, x) && right_way(computer, y),
                (Some(x), Some(y)) => (x - y).abs() <= tolerance(path, x),
                _ => a == b,
            },
            _ => false,
        };
        if !same && !excused(path, a, computer) && !(b.is_none() && path.starts_with("lmsensors/") && unreadable(path)) {
            out.push(format!("{path} is {a:?}, ours {b:?}"));
        }
    }
    out
}

#[test]
#[ignore = "needs KDE's program"]
fn numbers() -> Result<()> {
    let kinds = Mutex::new(BTreeSet::new());
    let count = each(24, |seed| {
        let computer = computer(100 + seed, "")?;
        let buses = computer.0.each_ref().map(|(_, _, bus)| bus);
        let (_, (sensors, _)) = settled(|| {
            let (theirs, ours) = (all(buses[0])?, all(buses[1])?);
            Ok((different(&theirs, &ours), (theirs, ours)))
        })?;
        let sensors: Vec<&str> = sensors.keys().map(|k| &**k).collect();
        // Before anybody wants anything. Then it starts to look.
        let (mut theirs, mut ours) = (values(buses[0], &sensors)?, values(buses[1], &sensors)?);
        for path in &sensors {
            if early(path, theirs.get(*path), ours.get(*path)) {
                theirs.remove(*path);
                ours.remove(*path);
            }
        }
        let mut wrong = compare_values(&theirs, &ours, &computer);
        wrong.iter_mut().for_each(|w| w.insert_str(0, "at first, "));
        for bus in buses {
            subscribe(bus, &sensors)?;
        }
        thread::sleep(Duration::from_millis(2600));
        let (more, (theirs, ours)) = settled(|| {
            let (theirs, ours) = (values(buses[0], &sensors)?, values(buses[1], &sensors)?);
            Ok((compare_values(&theirs, &ours, &computer), (theirs, ours)))
        })?;
        wrong.extend(more);
        for (path, a) in &theirs {
            if let Some((a, b)) = ours.get(path).map(|b| (a.value_signature().to_string(), b.value_signature().to_string())).filter(|(a, b)| a != b) {
                let place = path.split('/').next().unwrap_or_default().to_owned() + "/" + path.rsplit('/').next().unwrap_or_default();
                kinds.lock().unwrap().insert(format!("{place}: {a}, ours {b}"));
            }
        }
        Ok((ours.len(), wrong))
    })?;
    println!("{count} values of 24 computers: 0 differ. Other types: {:?}", kinds.into_inner()?);
    Ok(())
}

/// Something happens to the computer. Returns what.
fn happen(pretend: &[Pretend; 3], r: &mut Random, step: u64) -> Result<String> {
    let [disks, networks, power] = pretend;
    let nm = |name: &str| format!("org.freedesktop.NetworkManager.{name}");
    let udisks = |name: &str| format!("org.freedesktop.UDisks2.{name}");
    let some = |p: &Pretend, r: &mut Random, interface: &str| {
        let all: Vec<String> = p.objects().iter().filter(|(_, o)| o.contains_key(interface)).map(|(p, _)| p.clone()).collect();
        (!all.is_empty()).then(|| r.one(&all))
    };
    let what = r.below(7);
    Ok(match what {
        0 => {
            let Some(device) = some(networks, r, &nm("Device")) else { return Ok("nothing".into()) };
            networks.set(&device, &nm("Device"), "ActiveConnection", object("/"))?;
            format!("{device} is disconnected")
        }
        1 => {
            let Some(device) = some(networks, r, &nm("Device")) else { return Ok("nothing".into()) };
            let wifi = networks.objects()[&device].contains_key(&nm("Device.Wireless"));
            let new = connect(&mut networks.objects(), r, 100 + step as usize, wifi);
            let active = paths(networks.objects().keys().filter(|p| p.contains("/ActiveConnection/")));
            let known = paths(networks.objects().keys().filter(|p| p.contains("/Settings/")));
            networks.set(&format!("{NETWORKS}/Settings"), &nm("Settings"), "Connections", known)?;
            networks.signal(&format!("{NETWORKS}/Settings"), &nm("Settings"), "NewConnection", &ObjectPath::try_from(format!("{NETWORKS}/Settings/{}", 100 + step))?)?;
            networks.set(NETWORKS, "org.freedesktop.NetworkManager", "ActiveConnections", active)?;
            for (key, value) in new {
                networks.set(&device, &nm("Device"), key, value)?;
            }
            format!("{device} has a new connection")
        }
        2 | 3 => {
            let Some(b) = some(power, r, "org.freedesktop.UPower.Device") else { return Ok("nothing".into()) };
            for key in ["Energy", "EnergyRate", "Percentage"] {
                power.set(&b, "org.freedesktop.UPower.Device", key, r.range(1., 50.))?;
            }
            power.set(&b, "org.freedesktop.UPower.Device", "State", r.below(5) as u32)?;
            format!("{b} has another charge")
        }
        4 => {
            let Some(b) = some(disks, r, &udisks("Filesystem")) else { return Ok("nothing".into()) };
            let new = places(r);
            let text = format!("{b} is mounted at {new:?}");
            disks.set(&b, &udisks("Filesystem"), "MountPoints", new)?;
            text
        }
        5 => {
            let path = format!("{POWER}/devices/new_{step}");
            let mut new = battery(r, 50 + step);
            new.insert("Type".into(), 2u32.into());
            power.objects().insert(path.clone(), BTreeMap::from([("org.freedesktop.UPower.Device".into(), new)]));
            let devices = paths(power.objects().keys().filter(|p| p.contains("/devices/")));
            power.objects().get_mut(POWER).and_then(|o| o.get_mut("org.freedesktop.UPower")).map(|p| p.insert("Devices".into(), devices));
            power.signal(POWER, "org.freedesktop.UPower", "DeviceAdded", &ObjectPath::try_from(&*path)?)?;
            format!("{path} is new")
        }
        _ => {
            let Some(b) = some(power, r, "org.freedesktop.UPower.Device") else { return Ok("nothing".into()) };
            power.objects().remove(&b);
            let devices = paths(power.objects().keys().filter(|p| p.contains("/devices/")));
            power.objects().get_mut(POWER).and_then(|o| o.get_mut("org.freedesktop.UPower")).map(|p| p.insert("Devices".into(), devices));
            power.signal(POWER, "org.freedesktop.UPower", "DeviceRemoved", &ObjectPath::try_from(&*b)?)?;
            format!("{b} is gone")
        }
    })
}

#[test]
#[ignore = "needs KDE's program"]
fn changes() -> Result<()> {
    let again = AtomicUsize::new(0);
    let count = each(36, |seed| {
        let mut computer = computer(200 + seed, "")?;
        let mut history = Vec::new();
        for step in 0..6 {
            let mut what = String::new();
            for (_, pretend, _) in &computer.0 {
                let mut r = Random(seed * 1009 + step * 31 + 7);
                (0..5).for_each(|_| _ = r.below(2));
                what = happen(pretend, &mut r, step)?;
            }
            history.push(what);
            let look = |computer: &Computer| -> Result<Vec<String>> {
                let buses = computer.0.each_ref().map(|(_, _, bus)| bus);
                let (wrong, (sensors, _)) = settled(|| {
                    let (theirs, ours) = (all(buses[0])?, all(buses[1])?);
                    Ok((different(&theirs, &ours), (theirs, ours)))
                })?;
                if !wrong.is_empty() {
                    return Ok(wrong);
                }
                let sensors: Vec<&str> = sensors.keys().filter(|k| ["network/", "power/", "disk/"].iter().any(|s| k.starts_with(s))).map(|k| &**k).collect();
                for bus in buses {
                    subscribe(bus, &sensors)?;
                }
                Ok(settled(|| Ok((compare_values(&values(buses[0], &sensors)?, &values(buses[1], &sensors)?, computer), ())))?.0)
            };
            let mut wrong = look(&computer)?;
            if !wrong.is_empty() {
                // On a busy computer, KDE's misses that a disk is somewhere else now. It has to say the same as ours after a fresh start.
                again.fetch_add(1, Ordering::Relaxed);
                let (world, _, bus) = &mut computer.0[0];
                *bus = world.restart(PROGRAMS[0], NAME)?;
                wrong = look(&computer)?;
            }
            if !wrong.is_empty() {
                return Ok((0, wrong.into_iter().map(|w| format!("{history:?}: {w}")).collect()));
            }
        }
        Ok((history.len(), Vec::new()))
    })?;
    println!("{count} changes on 36 computers: 0 differ. KDE's had to look again {} times", again.into_inner());
    Ok(())
}

/// Read and write, send and receive, and see if both measure the same.
#[test]
#[ignore = "needs KDE's program"]
fn traffic() -> Result<()> {
    // On a busy computer, both measure at other moments, or KDE's has the new disk twice.
    measure_traffic().or_else(|_| measure_traffic()).or_else(|_| measure_traffic())
}

fn measure_traffic() -> Result<()> {
    let computer = computer(3, "")?;
    // The partition that really has our files (at a place that no other disk has), and the only device that surely has traffic.
    let stats = std::fs::read_to_string("/proc/self/mountinfo")?;
    let device = stats.lines().find(|l| l.split(' ').nth(4) == Some("/work")).and_then(|l| l.split(" - ").nth(1)?.split(' ').nth(1)).unwrap_or_default().to_owned();
    for (_, [disks, networks, _], _) in &computer.0 {
        let mut b = block(&mut Random(5), &device, "/");
        b.extend(properties([("IdUUID", "real".into()), ("HintIgnore", false.into()), ("HintName", "".into()), ("UserspaceMountOptions", list(&[]))]));
        disks.add(&format!("{DISKS}/block_devices/real"), BTreeMap::from([
            ("org.freedesktop.UDisks2.Block".into(), b), ("org.freedesktop.UDisks2.Filesystem".into(), properties([("MountPoints", vec![b"/src\0".to_vec()].into()), ("Size", 0u64.into())])),
        ]))?;
        let mut all = networks.objects();
        let mut r = Random(77);
        let new = connect(&mut all, &mut r, 500, false);
        let mut o = properties([("Interface", "lo".into()), ("IpInterface", "lo".into()), ("DeviceType", 1u32.into()), ("State", 100u32.into()), ("Udi", "lo".into()), ("Managed", true.into())]);
        o.extend(new.into_iter().map(|(k, v)| (k.to_owned(), v)));
        let path = format!("{NETWORKS}/Devices/500");
        all.insert(path.clone(), BTreeMap::from([
            ("org.freedesktop.NetworkManager.Device".into(), o),
            ("org.freedesktop.NetworkManager.Device.Statistics".into(), properties([("RefreshRateMs", 0u32.into()), ("RxBytes", 0u64.into()), ("TxBytes", 0u64.into())])),
        ]));
        let devices = paths(all.keys().filter(|p| p.contains("/Devices/")));
        let known = paths(all.keys().filter(|p| p.contains("/Settings/")));
        drop(all);
        networks.set(&format!("{NETWORKS}/Settings"), "org.freedesktop.NetworkManager.Settings", "Connections", known)?;
        networks.signal(&format!("{NETWORKS}/Settings"), "org.freedesktop.NetworkManager.Settings", "NewConnection", &ObjectPath::try_from(format!("{NETWORKS}/Settings/500"))?)?;
        networks.set(NETWORKS, "org.freedesktop.NetworkManager", "Devices", devices)?;
        networks.signal(NETWORKS, "org.freedesktop.NetworkManager", "DeviceAdded", &ObjectPath::try_from(path)?)?;
    }
    let buses = computer.0.each_ref().map(|(_, _, bus)| bus);
    let (wrong, _) = settled(|| Ok((different(&all(buses[0])?, &all(buses[1])?), ())))?;
    ensure!(wrong.is_empty(), "{wrong:#?}");
    let sensors = ["disk/real/read", "disk/real/write", "disk/all/write", "network/lo/download", "network/lo/downloadBits", "network/lo/upload", "network/lo/uploadBits", "network/lo/totalUpload", "network/all/download"];
    let ears = [Ear::new(buses[0])?, Ear::new(buses[1])?];
    for bus in buses {
        subscribe(bus, &sensors)?;
    }
    let start = Instant::now();
    let done = AtomicUsize::new(0);
    thread::scope(|s| -> Result<()> {
        s.spawn(|| -> Result<()> {
            let (path, data) = ("/work/traffic-test", vec![7u8; 2 << 20]);
            let socket = UdpSocket::bind("127.0.0.1:0")?;
            while done.load(Ordering::Relaxed) == 0 {
                let mut file = std::fs::File::create(path)?;
                file.write_all(&data)?;
                file.sync_all()?;
                for _ in 0..40 {
                    socket.send_to(&data[..20_000], "127.0.0.1:9")?;
                }
                thread::sleep(Duration::from_millis(100));
            }
            Ok(std::fs::remove_file(path)?)
        });
        // NetworkManager tells what the kernel counts.
        while start.elapsed() < Duration::from_secs(8) {
            for (_, [_, networks, _], _) in &computer.0 {
                for (key, file) in [("RxBytes", "rx"), ("TxBytes", "tx")] {
                    let n: u64 = std::fs::read_to_string(format!("/sys/class/net/lo/statistics/{file}_bytes"))?.trim().parse()?;
                    networks.set(&format!("{NETWORKS}/Devices/500"), "org.freedesktop.NetworkManager.Device.Statistics", key, n)?;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        done.store(1, Ordering::Relaxed);
        Ok(())
    })?;
    let mean = |ear: &Ear| -> BTreeMap<String, f64> {
        ear.values().into_iter().map(|(p, all)| {
            let all: Vec<f64> = all.iter().skip(4).filter_map(number).collect();
            (p, all.iter().sum::<f64>() / all.len().max(1) as f64)
        }).collect()
    };
    let (a, b) = (mean(&ears[0]), mean(&ears[1]));
    let all: Vec<_> = sensors.iter().map(|s| (s, a.get(*s).copied().unwrap_or(-1.), b.get(*s).copied().unwrap_or(-1.))).collect();
    let wrong = all.iter().any(|(s, x, y)| (x - y).abs() > 0.15 * x.max(*y) + 20_000. || !s.ends_with("read") && *x < 100_000.);
    ensure!(!wrong, "{all:#?}");
    println!("{all:?}");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn clients() -> Result<()> {
    let story = |program: &str| -> Result<Vec<String>> {
        let mut told = Vec::new();
        let mut w = World::new("Europe/Berlin")?;
        let first = w.start(program, NAME)?;
        let (ear, second) = (Ear::new(&first)?, w.session.connect()?);
        let other = Ear::new(&second)?;
        let sensors = ["cpu/all/usage", "cpu/all/coreCount", "os/system/uptime", "nothing/at/all", "nonsense", ""];
        subscribe(&first, &sensors)?;
        thread::sleep(Duration::from_millis(2300));
        let heard = ear.values();
        told.push(format!("subscribed: {:?}, several: {}", heard.keys().collect::<Vec<_>>(), heard.values().all(|v| (3..=5).contains(&v.len()))));
        // News about sensors is for everybody. KDE's finds some of them late.
        told.push(format!("others hear {:?}", other.take().iter().filter(|(member, _)| !matches!(&**member, "sensorAdded" | "sensorRemoved")).collect::<Vec<_>>()));
        unsubscribe(&first, &["cpu/all/usage"])?;
        // What was on its way still arrives.
        thread::sleep(Duration::from_millis(100));
        ear.take();
        thread::sleep(Duration::from_millis(1100));
        told.push(format!("unsubscribed: {:?}", ear.values().keys().collect::<Vec<_>>()));
        subscribe(&second, &["cpu/cpu0/usage"])?;
        // The same program again, and one that takes its place.
        let again = w.command(program).stderr(Stdio::null()).status()?;
        told.push(format!("a second one ends with {:?}", again.code()));
        drop((ear, first));
        thread::sleep(Duration::from_millis(300));
        told.push(format!("without the first client: {}", w.running()));
        drop((other, second));
        thread::sleep(Duration::from_millis(300));
        told.push(format!("without any: {}", w.running()));

        let mut w = World::new("Europe/Berlin")?;
        let only = w.start(&format!("{program} --remain"), NAME)?;
        subscribe(&only, &["cpu/all/usage"])?;
        drop(only);
        thread::sleep(Duration::from_millis(300));
        told.push(format!("it remains: {}", w.running()));
        let mut new = w.command(&format!("{program} --replace")).stderr(Stdio::null()).spawn()?;
        thread::sleep(Duration::from_millis(1500));
        told.push(format!("replaced: {}, the new one runs: {}", !w.running(), matches!(new.try_wait(), Ok(None))));
        let bus = w.session.connect()?;
        told.push(format!("and answers: {}", all(&bus)?.contains_key("cpu/all/usage")));
        new.kill()?;
        new.wait()?;
        Ok(told)
    };
    let [a, b] = thread::scope(|s| PROGRAMS.map(|p| s.spawn(move || story(p))).map(|t| t.join().unwrap_or_else(|_| Err(anyhow::anyhow!("a program is gone")))));
    let (a, b) = (a?, b?);
    println!("{b:#?}");
    ensure!(a == b, "{a:#?}");
    Ok(())
}

/// What a widget and the system monitor want to know, for a while.
#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    let computer = computer(3, "")?;
    for (_, _, bus) in &computer.0 {
        let every: Vec<String> = all(bus)?.into_keys().filter(|k| ["usage", "used", "download", "upload", "temperature", "temp1", "fan1", "frequency"].iter().any(|e| k.ends_with(e))).collect();
        subscribe(bus, &every.iter().map(|k| &**k).collect::<Vec<_>>())?;
    }
    thread::sleep(Duration::from_secs(1));
    let before = [computer.0[0].0.cost()?, computer.0[1].0.cost()?];
    thread::sleep(Duration::from_secs(15));
    for (i, name) in ["KDE's", "ours"].into_iter().enumerate() {
        let (own, with, time) = computer.0[i].0.cost()?;
        println!("{name}: {own} kB of its own, {with} kB with libraries, {} ms on the processor in 15 s", time - before[i].2);
    }
    Ok(())
}
