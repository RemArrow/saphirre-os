// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Disks that open by themselves, and passwords for encrypted ones. The disks, the wallet and the user are made up:
//! a library answers KDE's dialog, and a script is there in place of our window.
use super::{DBusProxy, Log, PROGRAMS, begin_with, listen, world_with};
use anyhow::{Context, Result, ensure};
use saphirre_kde::config::{Config, INSIDE};
use saphirre_kde::testing::pretend::{Objects, Pretend, Properties, properties};
use saphirre_kde::testing::{Random, World};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Debug;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard, Once};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator, connection};
use zbus::zvariant::{ObjectPath, OwnedValue};
use zbus::{MatchRule, Message, interface};

const ONLY: [&str; 3] = ["statusnotifierwatcher", "soliduiserver", "device_automounter"];
const DAEMON: &str = "org.kde.kded6";
const SERVICE: &str = "org.freedesktop.UDisks2";
const ROOT: &str = "/org/freedesktop/UDisks2";
const FILE: &str = "kded_device_automounterrc";
pub const OURS: &str = "/tmp/ours/modules";
const COUNT: usize = 12;

pub fn prepare() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let flags = Command::new("pkg-config").args(["--cflags", "--libs", "Qt6Widgets"]).output().expect("pkg-config");
        let flags = String::from_utf8_lossy(&flags.stdout).into_owned();
        let kde = ["-I/usr/include/KF6/KWidgetsAddons", "-lKF6WidgetsAddons"];
        assert!(Command::new("g++").args(["-O1", "-shared", "-fPIC", "-o", "/tmp/ask.so", "/src/tests/services/ask.cpp"]).args(flags.split_whitespace()).args(kde).status().expect("g++").success());
        fs::create_dir_all("/tmp/ours").expect("folder");
        fs::copy(PROGRAMS[1], "/tmp/ours/modules").expect("ours");
        let script = r#"#!/usr/bin/python3 -I
import json, os, re, select, sys
home = os.environ["HOME"]
line = b""
while not line.endswith(b"\n"):
    line += os.read(0, 1) or sys.exit()
with open(home + "/asked", "ab") as f:
    f.write(line)
fields = json.loads(line)["fields"]
while True:
    # The service closes the window.
    if select.select([0], [], [], 0.01)[0] and not os.read(0, 100):
        sys.exit()
    try:
        os.rename(home + "/say", home + "/said")
    except FileNotFoundError:
        continue
    break
with open(home + "/said") as f:
    says = json.load(f)
texts = says.get("texts", [])
if len(texts) > len(fields):
    texts = says["texts"] = texts[:len(fields)]
fits = all(re.fullmatch(f["pattern"] or "(?s:.*)", t) and (not f["again"] or t == texts[i - 1]) for i, (f, t) in enumerate(zip(fields, texts)))
if says and fits:
    os.write(0, json.dumps(says).encode() + b"\n")
"#;
        fs::write("/tmp/ours/ask-window", script).expect("script");
        fs::set_permissions("/tmp/ours/ask-window", fs::Permissions::from_mode(0o755)).expect("script");
    });
}

/// The lines in a file that weren't there the last time. Nobody loses any that come just now.
pub fn fresh(world: &World, file: &str, seen: &mut usize) -> Vec<String> {
    let new: Vec<_> = world.read(file).unwrap_or_default().split_inclusive('\n').skip(*seen).filter_map(|l| Some(l.strip_suffix('\n')?.to_owned())).collect();
    *seen += new.len();
    new
}

/// What the program has asked the user in windows, after the first `seen`
pub fn asked(world: &World, seen: &mut usize) -> Result<Vec<Json>> {
    fresh(world, "home/asked", seen).iter().map(|l| {
        let mut all: Json = serde_json::from_str(l)?;
        // Only ours has these from the program.
        let question = all.as_object_mut().context("no question")?;
        question.remove("icon");
        // Other programs need these.
        question.retain(|k, v| !["yes", "no", "without"].contains(&&**k) || v != "");
        for field in all["fields"].as_array_mut().context("no fields")? {
            let field = field.as_object_mut().context("no field")?;
            field.retain(|k, v| !["pattern", "again"].contains(&&**k) && (k != "hint" || v != "") && (k != "choices" || *v != json!([])));
        }
        Ok(all)
    }).collect()
}

/// The next window gets this answer. Nobody sees half of it.
pub fn say(world: &World, what: &Json) -> Result<()> {
    world.write("home/say-new", &what.to_string())?;
    Ok(fs::rename(world.folder.join("home/say-new"), world.folder.join("home/say"))?)
}

#[derive(Default)]
pub struct Safe {
    pub passwords: BTreeMap<String, String>,
    /// Pairs of texts, the way that older programs have written them
    pub pairs: BTreeMap<String, Vec<u8>>,
    pub folders: Vec<String>,
    /// Those that have it open. KDE's service only forgets them when somebody locks it.
    pub handles: BTreeSet<i32>,
    /// How often somebody has opened it
    pub opened: i32,
    pub is_locked: bool,
    pub refuses: bool,
    /// The disk is full, or something like that.
    pub is_broken: bool,
    /// How long it takes to look something up
    pub pause: Duration,
}

/// Everything in it, and who has opened it
#[derive(Clone, Default)]
pub struct Wallet(pub Arc<Mutex<Safe>>);

impl Wallet {
    pub fn safe(&self) -> MutexGuard<'_, Safe> { self.0.lock().expect("wallet") }

    /// Somebody locks it, and nobody says the password.
    pub fn refuse(&self, on: bool) {
        let mut safe = self.safe();
        (safe.refuses, safe.is_locked) = (on, on);
        if on {
            safe.handles.clear();
        }
    }

    /// Where KDE's service really has everything
    pub fn collection(&self) -> Collection { Collection(self.clone()) }
}

pub struct Collection(Wallet);

#[interface(name = "org.freedesktop.Secret.Collection")]
impl Collection {
    #[zbus(property)]
    fn label(&self) -> &str { "network" }

    #[zbus(property)]
    fn locked(&self) -> bool { self.0.safe().is_locked }
}

pub struct Collections;

#[interface(name = "org.freedesktop.Secret.Service")]
impl Collections {
    #[zbus(property)]
    fn collections(&self) -> Vec<ObjectPath<'_>> { vec![ObjectPath::from_static_str("/collection/network").expect("path")] }
}

#[interface(name = "org.kde.KWallet")]
impl Wallet {
    #[zbus(name = "localWallet")]
    fn local_wallet(&self) -> &str { "private" }

    #[zbus(name = "networkWallet")]
    fn network_wallet(&self) -> &str { "network" }

    #[zbus(name = "hasEntry")]
    fn has_entry(&self, _handle: i32, folder: &str, key: &str, _program: &str) -> bool {
        let (safe, key) = (self.safe(), format!("{folder}/{key}"));
        safe.passwords.contains_key(&key) || safe.pairs.contains_key(&key)
    }

    #[zbus(name = "entryType")]
    async fn entry_type(&self, _handle: i32, folder: &str, key: &str, _program: &str) -> i32 {
        let pause = self.safe().pause;
        async_io::Timer::after(pause).await;
        let (safe, key) = (self.0.lock().expect("wallet"), format!("{folder}/{key}"));
        if safe.passwords.contains_key(&key) { 1 } else if safe.pairs.contains_key(&key) { 3 } else { 0 }
    }

    #[zbus(name = "readMap")]
    fn read_map(&self, _handle: i32, folder: &str, key: &str, _program: &str) -> Vec<u8> { self.0.lock().expect("wallet").pairs.get(&format!("{folder}/{key}")).cloned().unwrap_or_default() }

    #[zbus(name = "removeEntry")]
    fn remove_entry(&self, _handle: i32, folder: &str, key: &str, _program: &str) -> i32 {
        let (mut safe, key) = (self.0.lock().expect("wallet"), format!("{folder}/{key}"));
        if safe.is_broken {
            return -1;
        }
        if safe.passwords.remove(&key).is_some() || safe.pairs.remove(&key).is_some() { 0 } else { -1 }
    }

    #[zbus(name = "open")]
    fn open(&self, name: &str, _window: i64, program: &str) -> i32 {
        let mut safe = self.0.lock().expect("wallet");
        if safe.refuses || ![("private", "kded6"), ("network", "Network Management")].contains(&(name, program)) {
            return -1;
        }
        safe.opened += 1;
        let handle = 6 + safe.opened;
        safe.handles.insert(handle);
        safe.is_locked = false;
        handle
    }

    #[zbus(name = "isOpen")]
    fn is_open(&self, handle: i32) -> bool { self.safe().handles.contains(&handle) }

    #[zbus(name = "hasFolder")]
    fn has_folder(&self, _handle: i32, folder: String, _program: &str) -> bool { self.0.lock().expect("wallet").folders.contains(&folder) }

    #[zbus(name = "createFolder")]
    fn create_folder(&self, _handle: i32, folder: String, _program: &str) -> bool {
        self.0.lock().expect("wallet").folders.push(folder);
        true
    }

    #[zbus(name = "readPassword")]
    fn read_password(&self, _handle: i32, folder: &str, key: &str, _program: &str) -> String { self.0.lock().expect("wallet").passwords.get(&format!("{folder}/{key}")).cloned().unwrap_or_default() }

    #[zbus(name = "writePassword")]
    fn write_password(&self, _handle: i32, folder: &str, key: &str, value: &str, _program: &str) -> i32 {
        let mut safe = self.safe();
        if safe.is_broken {
            return -1;
        }
        safe.passwords.insert(format!("{folder}/{key}"), value.into());
        0
    }

    /// KDE's also calls it with the name of the wallet, and doesn't mind an error.
    #[zbus(name = "close")]
    fn close(&self, handle: i32, force: bool, _program: &str) -> i32 { if force && self.safe().handles.remove(&handle) { 0 } else { 1 } }
}

struct Side {
    world: World,
    disks: Pretend,
    calls: Receiver<Message>,
    wallet: Wallet,
    signals: Log,
    _safe: Connection,
    bus: Connection,
}

fn path(i: usize) -> String { format!("{ROOT}/block_devices/sdb{i}") }

fn inner(i: usize) -> String { format!("{ROOT}/block_devices/dm_2d{i}") }

fn places(is_open: bool) -> Vec<Vec<u8>> { if is_open { vec![b"/run/media/me/USB\0".to_vec()] } else { Vec::new() } }

fn drive(i: usize) -> String { format!("{ROOT}/drives/{}", i % 4) }

fn drives() -> Result<Objects> {
    let one = |of: Properties| BTreeMap::from([(format!("{SERVICE}.Drive"), of)]);
    let none = Vec::<String>::new;
    Ok(Objects::from([
        (ROOT.into(), BTreeMap::new()),
        (drive(0), one(properties([("ConnectionBus", "usb".into()), ("Removable", true.into()), ("MediaCompatibility", none().into()), ("Vendor", "SanDisk".into()), ("Model", "Ultra <b>".into())]))),
        (drive(1), one(properties([("ConnectionBus", "sdio".into()), ("Media", "".into()), ("MediaCompatibility", none().into()), ("Vendor", "".into()), ("Model", "Card".into())]))),
        (drive(2), one(properties([("ConnectionBus", "usb".into()), ("Media", "thumb".into()), ("MediaCompatibility", vec!["thumb".to_owned()].into()), ("Vendor", "".into()), ("Model", "".into())]))),
        (drive(3), one(properties([("ConnectionBus", "".into()), ("Removable", false.into()), ("MediaCompatibility", none().into()), ("Vendor", "Samsung".into()), ("Model", "SSD".into())]))),
    ]))
}

/// The third in every row of four is encrypted, and the last has no name.
fn disk(i: usize, is_open: bool, is_hidden: bool) -> Result<BTreeMap<String, Properties>> {
    let is_locked = i % 4 == 2;
    let label = if i % 4 == 3 { String::new() } else { format!("Disk {i}") };
    let block = properties([
        ("Drive", ObjectPath::try_from(drive(i / 2))?.into()),
        ("IdUsage", if is_locked { "crypto" } else { "filesystem" }.into()),
        ("IdLabel", label.into()),
        ("IdUUID", if i == 10 { String::new() } else { format!("id-{i}") }.into()),
        ("IdType", if is_locked { "crypto_LUKS" } else if i.is_multiple_of(2) { "vfat" } else { "ext4" }.into()),
        ("Device", format!("/dev/sdb{i}\0").into_bytes().into()),
        ("HintIgnore", is_hidden.into()),
        ("Size", (1u64 << 30).into()),
    ]);
    let second = if is_locked { ("Encrypted", properties([("CleartextDevice", ObjectPath::try_from("/")?.into())])) } else { ("Filesystem", properties([("MountPoints", places(is_open).into())])) };
    Ok(BTreeMap::from([(format!("{SERVICE}.Block"), block), (format!("{SERVICE}.{}", second.0), second.1)]))
}

fn unlocked(i: usize) -> Result<BTreeMap<String, Properties>> {
    let block = properties([
        ("Drive", ObjectPath::try_from("/")?.into()),
        ("CryptoBackingDevice", ObjectPath::try_from(path(i))?.into()),
        ("IdUsage", "filesystem".into()),
        ("IdLabel", format!("Inside {i}").into()),
        ("IdUUID", format!("inside-{i}").into()),
        ("IdType", "ext4".into()),
        ("Device", format!("/dev/dm-{i}\0").into_bytes().into()),
        ("Size", (1u64 << 30).into()),
    ]);
    Ok(BTreeMap::from([(format!("{SERVICE}.Block"), block), (format!("{SERVICE}.Filesystem"), properties([("MountPoints", places(false).into())]))]))
}

/// Signals, what is known about each disk, and saved passwords
type State = (Vec<String>, Vec<Vec<String>>, BTreeMap<String, String>);

impl Side {
    fn new(program: &str, settings: &str, objects: Objects) -> Result<Self> {
        prepare();
        let is_theirs = program == PROGRAMS[0];
        let mut world = world_with(program, &ONLY)?;
        world.variables.push(("LD_PRELOAD".into(), if is_theirs { "/tmp/clock.so:/tmp/ask.so" } else { "/tmp/clock.so" }.into()));
        world.write(&format!("config/{FILE}"), settings)?;
        let (sender, calls) = channel();
        let disks = Pretend::with(&world.system, SERVICE, ROOT, &[], objects, move |m| {
            let is_ours = m.header().member().is_some_and(|n| ["Mount", "Unlock"].contains(&n.as_str()));
            is_ours && sender.send(m.clone()).is_ok()
        })?;
        let wallet = Wallet::default();
        let safe = connection::Builder::address(&*world.session.address)?.name("org.kde.kwalletd6")?.serve_at("/modules/kwalletd6", wallet.clone())?.build()?;
        let ears = world.session.connect()?;
        let signals = listen(&ears, MatchRule::builder().interface("org.kde.Solid.Device")?.build(), |m| {
            let (header, body) = (m.header(), m.body());
            format!("{} {} {:?}", header.path().map_or("", |p| p.as_str()), header.member().map_or("", |p| p.as_str()), body.deserialize::<(i32, String)>().ok())
        })?;
        let bus = begin_with(&mut world, if is_theirs { program } else { OURS }, &ONLY)?;
        Ok(Self { world, disks, calls, wallet, signals, _safe: safe, bus })
    }

    fn asked(&self) -> Result<Vec<Json>> { asked(&self.world, &mut 0) }

    /// Answers what the program asks of UDisks, until there is nothing for a while. What it asked for.
    fn serve(&self, luck: usize) -> Result<Vec<String>> {
        let mut all = Vec::new();
        while let Ok(call) = self.calls.recv_timeout(Duration::from_millis(350)) {
            let (header, body) = (call.header(), call.body());
            let path = header.path().context("no path")?.to_string();
            let refuse = |name: &str| anyhow::Ok(self.disks.bus.reply_error(&header, format!("{SERVICE}.Error.{name}"), &"why it is so")?);
            let i: usize = path.rsplit(|c: char| !c.is_ascii_digit()).next().context("no number")?.parse()?;
            if header.member().is_some_and(|m| m == "Unlock") {
                let (password, _): (String, HashMap<String, OwnedValue>) = body.deserialize()?;
                all.push(format!("unlock {i} {password}"));
                if password == "wrong" {
                    refuse("Failed")?;
                    continue;
                }
                self.disks.add(&inner(i), unlocked(i)?)?;
                self.disks.set(&path, &format!("{SERVICE}.Encrypted"), "CleartextDevice", ObjectPath::try_from(inner(i))?)?;
                self.disks.bus.reply(&header, &ObjectPath::try_from(inner(i))?)?;
                continue;
            }
            let options: BTreeMap<String, OwnedValue> = body.deserialize()?;
            let filesystem = format!("{SERVICE}.Filesystem");
            let is_open = self.disks.objects().get(&path).and_then(|o| o.get(&filesystem)?.get("MountPoints")?.downcast_ref::<zbus::zvariant::Array>().ok().map(|a| !a.is_empty())).context("no such disk")?;
            // KDE's opens what's inside an encrypted disk twice, if all disks should be opened.
            if is_open {
                refuse("AlreadyMounted")?;
                continue;
            }
            all.push(format!("mount {path} {options:?}"));
            // The disks in encrypted ones always open.
            match if path.contains("dm") { 7 } else { (luck + i * 7) % 8 } {
                0 => refuse("NotAuthorized")?,
                1 => refuse("NotAuthorizedDismissed")?,
                2 => refuse("Strange")?,
                _ => {
                    self.disks.set(&path, &filesystem, "MountPoints", places(true))?;
                    self.disks.bus.reply(&header, &"/run/media/me/USB")?;
                }
            }
        }
        // Several at once come in any order.
        all.sort();
        Ok(all)
    }

    fn state(&self) -> Result<State> {
        let config = Config::at(FILE, self.world.folder.join("config"), Vec::new(), false);
        let settings = (0..COUNT).map(path).chain((0..COUNT).map(inner)).map(|p| {
            let group = format!("Devices{INSIDE}{p}");
            let texts = ["LastNameSeen", "Icon"].map(|k| config.text(&group, k).unwrap_or_default());
            texts.into_iter().chain(["LastSeenMounted", "EverMounted"].map(|k| config.get(&group, k, false).to_string())).collect()
        }).collect();
        let mut signals: Vec<_> = self.signals.lock().expect("log").drain(..).filter(|s| !s.contains("dm_5F")).collect();
        // It has opened it by itself just before, see `serve`.
        signals.iter_mut().filter(|s| s.contains("bereits eingebunden")).for_each(|s| *s = s.split("Some(").next().unwrap_or_default().to_owned() + "Some((0, \"\"))");
        signals.sort();
        Ok((signals, settings, self.wallet.0.lock().expect("wallet").passwords.iter().filter(|(k, _)| *k != "SolidLuks/").map(|(k, v)| (k.clone(), v.clone())).collect()))
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_automount() -> Result<()> {
    let (mut steps, mut opened, mut asked) = (0, 0, 0);
    for seed in 1..=6u64 {
        let run = |program: &str| -> Result<Vec<_>> {
            let mut r = Random(seed * 7919);
            let mut settings = String::from("[General]\nAutomountEnabled=true\n");
            for key in ["AutomountOnLogin", "AutomountOnPlugin", "AutomountUnknownDevices"] {
                settings += &format!("{key}={}\n", r.below(3) > 0);
            }
            let mut objects = drives()?;
            for i in 0..COUNT {
                settings += &format!("[Devices][{}]\n", path(i));
                for key in ["EverMounted", "LastSeenMounted", "ForceLoginAutomount", "ForceAttachAutomount"] {
                    if r.below(3) == 0 {
                        settings += &format!("{key}=true\n");
                    }
                }
                if i < 6 {
                    objects.insert(path(i), disk(i, r.below(3) == 0, i == 4)?);
                }
            }
            let mut side = Side::new(program, &settings, objects)?;
            let mut seen = Vec::new();
            let mut look = |r: &mut Random, what: String| -> Result<()> {
                let luck = r.below(8) as usize;
                let mut calls = side.serve(luck)?;
                // A password is asked for each disk, one after the other.
                loop {
                    let questions = side.asked()?.len();
                    let answered = seen.iter().map(|(_, _, a, _): &(String, Vec<String>, usize, _)| a).sum::<usize>() + calls.iter().filter(|c| *c == "answered").count();
                    if questions <= answered {
                        break;
                    }
                    say(&side.world, &r.one(&[json!({}), json!({"texts": ["right"], "kept": true}), json!({"texts": ["right"], "kept": false}), json!({"texts": ["wrong"], "kept": false})]))?;
                    calls.push("answered".into());
                    calls.extend(side.serve(luck)?);
                }
                let answers = calls.iter().filter(|c| *c == "answered").count();
                seen.push((what, calls, answers, side.state()?));
                Ok(())
            };
            look(&mut r, "start".into())?;
            for i in 6..COUNT {
                side.disks.add(&path(i), disk(i, r.below(4) == 0, i == 9)?)?;
                look(&mut r, format!("new {i}"))?;
            }
            for _ in 0..6 {
                let i = r.below(COUNT as u64) as usize;
                if i % 4 == 2 || r.below(2) == 0 {
                    if side.disks.objects().contains_key(&inner(i)) {
                        side.disks.remove(&inner(i))?;
                    }
                    side.disks.remove(&path(i))?;
                    look(&mut r, format!("gone {i}"))?;
                    side.disks.add(&path(i), disk(i, false, false)?)?;
                    look(&mut r, format!("back {i}"))?;
                } else {
                    let is_open = r.below(2) == 0;
                    side.disks.set(&path(i), &format!("{SERVICE}.Filesystem"), "MountPoints", places(is_open))?;
                    look(&mut r, format!("open {i} {is_open}"))?;
                }
            }
            // The order of questions at the start is up to each program.
            let mut questions: Vec<_> = side.asked()?.iter().map(ToString::to_string).collect();
            questions.sort();
            ensure!(side.world.running(), "{}", side.world.end());
            Ok(seen.into_iter().map(|(what, calls, _, state)| (what, calls, state, Vec::new())).chain([("questions".into(), Vec::new(), Default::default(), questions)]).collect::<Vec<_>>())
        };
        let [theirs, ours] = thread::scope(|s| PROGRAMS.map(|p| s.spawn(move || run(p))).map(|t| t.join().expect("no panic")));
        let (theirs, ours) = (theirs?, ours?);
        for (a, b) in theirs.iter().zip(&ours) {
            ensure!(a == b, "seed {seed}, {}: {:?}\n{}", a.0, a.1, different(a, b));
        }
        steps += ours.len();
        opened += ours.iter().flat_map(|s| &s.1).filter(|c| c.starts_with("mount")).count();
        asked += ours.last().map_or(0, |s| s.3.len());
    }
    println!("{steps} steps, {opened} disks opened, {asked} passwords, 0 differ");
    ensure!(opened > 20 && asked > 3);
    Ok(())
}

/// A program that wants to open a disk. It gets the password, and may not take it.
struct Asker {
    bus: Connection,
    got: Log,
}

impl Asker {
    fn new(world: &World, takes: bool) -> Result<Self> {
        let (bus, got) = (world.session.connect()?, Log::default());
        let (calls, me, log) = (MessageIterator::from(&bus), bus.clone(), got.clone());
        thread::spawn(move || {
            for call in calls.flatten() {
                let header = call.header();
                match header.member().map(|m| m.as_str()) {
                    Some("Introspect") => _ = me.reply(&header, &"<node><interface name=\"local.Test\"><method name=\"passphraseReply\"><arg type=\"s\" direction=\"in\"/></method></interface></node>"),
                    Some("passphraseReply") => {
                        log.lock().expect("log").push(format!("{} {:?}", header.path().map_or("", |p| p.as_str()), call.body().deserialize::<String>()));
                        let _ = if takes { me.reply(&header, &()) } else { me.reply_error(&header, "org.test.No", &"no") };
                    }
                    _ => {}
                }
            }
        });
        Ok(Self { bus, got })
    }
}

/// The lines that aren't in the other
fn different(a: &impl Debug, b: &impl Debug) -> String {
    let [a, b] = [format!("{a:#?}"), format!("{b:#?}")];
    let only = |a: &str, b: &str, sign: &str| a.lines().zip(b.lines()).filter(|(a, b)| a != b).map(|(a, _)| format!("{sign} {}\n", a.trim())).collect::<String>();
    only(&a, &b, "KDE's:") + &only(&b, &a, "ours:")
}

fn until(what: &str, mut done: impl FnMut() -> Result<bool>) -> Result<()> {
    let start = Instant::now();
    while !done()? {
        ensure!(start.elapsed() < Duration::from_secs(5), "{what} doesn't happen");
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_unlock() -> Result<()> {
    let run = |program: &str| -> Result<Vec<_>> {
        let mut objects = drives()?;
        for i in [2, 6, 10] {
            objects.insert(path(i), disk(i, false, false)?);
        }
        let mut side = Side::new(program, "", objects)?;
        let mut r = Random(5);
        let mut seen = Vec::new();
        for step in 0..30 {
            let asker = Asker::new(&side.world, r.below(4) > 0)?;
            let id = path(r.one(&[2, 6, 10]));
            side.wallet.refuse(r.below(6) == 0);
            if program == PROGRAMS[1] && step == 29 {
                // KDE's only looks once.
                side.world.write("config/kwalletrc", "[Wallet]\nEnabled=false\n")?;
            }
            let name = asker.bus.unique_name().context("no name")?.to_string();
            let ask = || asker.bus.call_method(Some(DAEMON), "/modules/soliduiserver", Some("org.kde.SolidUiServer"), "showPassphraseDialog", &(&id, &name, "/answer/1", 0u32, "test"));
            ask()?;
            until("the question", || Ok(side.asked()?.len() > step))?;
            // Again, while it's still open.
            ask()?;
            thread::sleep(Duration::from_millis(60));
            ensure!(side.asked()?.len() == step + 1, "asked twice");
            say(&side.world, &r.one(&[json!({}), json!({"texts": ["ä\"b "], "kept": true}), json!({"texts": ["x"], "kept": true}), json!({"texts": ["y"], "kept": false})]))?;
            until("the answer", || Ok(!asker.got.lock().expect("log").is_empty()))?;
            thread::sleep(Duration::from_millis(150));
            let mut safe = side.wallet.0.lock().expect("wallet");
            // KDE's saves one without a name, but never finds it again.
            safe.passwords.remove("SolidLuks/");
            // KDE's opens it anew for each question.
            ensure!(program == PROGRAMS[0] || safe.handles.len() < 2, "step {step}: {:?} {:?}", safe.handles, side.world.read("log"));
            let got = asker.got.lock().expect("log").clone();
            seen.push((side.asked()?.pop(), got, safe.passwords.clone()));
        }
        ensure!(side.world.running(), "{}", side.world.end());
        ensure!(DBusProxy::new(&side.bus)?.name_has_owner(DAEMON.try_into()?)?);
        Ok(seen)
    };
    let (theirs, ours) = (run(PROGRAMS[0])?, run(PROGRAMS[1])?);
    for (i, (a, b)) in theirs.iter().zip(&ours).enumerate().take(29) {
        ensure!(a == b, "step {i}\n{a:#?}\n{b:#?}");
    }
    let last = ours.last().and_then(|o| o.0.clone()).context("no question")?;
    ensure!(last["kept"] == false && last["fields"][0]["text"] == "" && !ours[29].2.is_empty(), "{last}");
    println!("{} questions, 0 differ", ours.len());
    Ok(())
}
