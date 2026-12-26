// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What to do about a slow proxy and new Thunderbolt devices.
use super::{Log, PROGRAMS, begin_with, settled, world_with};
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::pretend::{Pretend, properties};
use saphirre_kde::testing::{Random, World};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;
use zbus::blocking::{Connection, connection};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};
use zbus::{fdo, interface};

const ONLY: [&str; 3] = ["statusnotifierwatcher", "wpad_detector", "kded_bolt"];
pub const MESSAGES: &str = "/org/freedesktop/Notifications";

pub struct Panel {
    pub log: Log,
    pub next: u32,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Panel {
    fn get_capabilities(&self) -> Vec<String> { vec!["body".into(), "body-markup".into(), "actions".into()] }

    #[expect(clippy::too_many_arguments, reason = "that is how it is")]
    fn notify(&mut self, name: String, _old: u32, icon: String, title: String, text: String, actions: Vec<String>, hints: HashMap<String, OwnedValue>, time: i32) -> u32 {
        let hints: BTreeMap<_, _> = hints.into_iter().filter(|(k, _)| k != "desktop-entry").collect();
        self.next += 1;
        self.log.lock().expect("log").push(format!("{}: {name:?} {icon:?} {title:?} {text:?} {actions:?} {hints:?} {time}", self.next));
        self.next
    }

    async fn close_notification(&self, id: u32, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) -> fdo::Result<()> {
        self.log.lock().expect("log").push(format!("close {id}"));
        Ok(Self::notification_closed(&emitter, id, 3).await?)
    }

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, key: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn notification_closed(emitter: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;
}

/// A desktop where programs only write down that they were started.
pub fn desk(program: &str, modules: &[&str]) -> Result<(World, Connection, Log)> {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // KDE's looks for it next to its module, where it isn't. So it always says that the network is slow.
        let helper = "echo proxy >> \"$HOME/started\"\nsleep $(cat \"$HOME/slow\")";
        for (file, text) in [("/usr/lib/wpad-detector-helper", helper), ("/usr/lib/qt6/plugins/kf6/kded/wpad-detector-helper", helper), ("/usr/bin/systemsettings", "printf '<%s>' systemsettings \"$@\" >> \"$HOME/started\"\necho >> \"$HOME/started\"")] {
            // The real one may be a link.
            let _ = fs::remove_file(file);
            fs::write(file, format!("#!/bin/sh\n{text}\n")).expect("script");
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).expect("script");
        }
    });
    let (world, log) = (world_with(program, modules)?, Log::default());
    let panel = connection::Builder::address(&*world.session.address)?.name("org.freedesktop.Notifications")?.serve_at(MESSAGES, Panel { log: log.clone(), next: 0 })?.build()?;
    Ok((world, panel, log))
}

/// Somebody clicks on a button, or closes the message.
pub fn answer(panel: &Connection, id: u32, button: Option<&str>) -> Result<()> {
    let emitter = SignalEmitter::new(panel.inner(), MESSAGES)?;
    if let Some(button) = button {
        zbus::block_on(Panel::action_invoked(&emitter, id, button))?;
    }
    Ok(zbus::block_on(Panel::notification_closed(&emitter, id, 2))?)
}

const NETWORK: [&str; 3] = ["org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager", "org.freedesktop.NetworkManager"];

/// What happens with these settings, if looking for a proxy takes that long, and somebody clicks on a button.
fn proxy(program: &str, settings: &str, slow: &str, button: Option<&str>) -> Result<Vec<String>> {
    let (mut world, panel, log) = desk(program, &ONLY)?;
    let network = BTreeMap::from([(NETWORK[1].to_owned(), BTreeMap::from([(NETWORK[2].to_owned(), properties([("State", 70_u32.into()), ("Connectivity", 4_u32.into()), ("PrimaryConnectionType", "802-3-ethernet".into()), ("Metered", 0_u32.into())]))]))]);
    let manager = Pretend::new(&world.system, NETWORK[0], NETWORK[1], &[], network)?;
    world.write("config/kioslaverc", settings)?;
    world.write("home/slow", slow)?;
    let _ = begin_with(&mut world, program, &ONLY)?;
    let mut out = Vec::new();
    let mut look = |what: &str, wait: u64| {
        thread::sleep(Duration::from_millis(wait));
        let started = world.read("home/started").unwrap_or_default();
        let _ = fs::remove_file(world.folder.join("home/started"));
        // KDE's shows it twice. The panel's number and who closes it don't matter here.
        let mut lines: Vec<_> = log.lock().expect("log").drain(..).filter_map(|l| Some(l.split_once(": ")?.1.to_owned())).collect();
        lines.dedup();
        out.push(format!("{what}: {lines:?} {started:?} {:?}", world.read("config/kioslaverc")));
    };
    look("start", 6500);
    // The network goes and comes back while the message is there.
    for state in [40_u32, 60, 60, 70] {
        manager.set(NETWORK[1], NETWORK[2], "State", state)?;
        look(&format!("network {state}"), 1500);
    }
    answer(&panel, if program == PROGRAMS[0] { 2 } else { 1 }, button)?;
    look("answer", 500);
    manager.set(NETWORK[1], NETWORK[2], "State", 20_u32)?;
    look("no network", 1500);
    ensure!(world.running(), "{}", world.end());
    Ok(out)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_proxy() -> Result<()> {
    const ON: &str = "[Proxy Settings]\nProxyType=3\n";
    let cases = [
        ("", "3", None),
        ("[Proxy Settings]\nProxyType=0\n", "3", None),
        (ON, "0", None),
        (ON, "3", None),
        (ON, "3", Some("1")),
        (ON, "3", Some("2")),
        ("[Other]\na=b\n\n[Proxy Settings]\nCheckWpad=false\nProxyType=3\n", "3", None),
        ("[Proxy Settings]\nCheckWpad=true\nProxyType=3\n", "3", Some("2")),
    ];
    let results: Vec<_> = thread::scope(|s| cases.map(|(settings, slow, button)| s.spawn(move || PROGRAMS.map(|p| proxy(p, settings, slow, button)))).map(|t| t.join().expect("case")).into_iter().collect());
    let mut messages = 0;
    for (case, [theirs, ours]) in cases.iter().zip(results) {
        let (theirs, ours) = (theirs?, ours?);
        ensure!(theirs == ours, "{case:?}\n{theirs:#?}\n{ours:#?}");
        messages += ours.iter().filter(|l| l.contains("[\"")).count();
    }
    println!("{} cases, {messages} messages, 0 differ", cases.len());
    ensure!(messages >= 4, "too little happened");
    Ok(())
}

const BOLT: &str = "/org/freedesktop/bolt";

struct Manager {
    log: Log,
    devices: Vec<String>,
}

fn path(id: &str) -> String { format!("{BOLT}/devices/{id}") }

/// Some devices can't be trusted.
fn verdict(id: &str) -> fdo::Result<()> { if id.starts_with("bad") { Err(fdo::Error::Failed(format!("{id} is odd"))) } else { Ok(()) } }

#[interface(name = "org.freedesktop.bolt1.Manager")]
impl Manager {
    #[zbus(property)]
    fn version(&self) -> u32 { 1 }

    fn list_devices(&self) -> Vec<OwnedObjectPath> { self.devices.iter().filter_map(|id| path(id).try_into().ok()).collect() }

    fn enroll_device(&self, uid: String, policy: String, flags: String) -> fdo::Result<OwnedObjectPath> {
        self.log.lock().expect("log").push(format!("enroll {uid} {policy} {flags}"));
        verdict(&uid)?;
        OwnedObjectPath::try_from(path(&uid)).map_err(|e| fdo::Error::Failed(e.to_string()))
    }

    #[zbus(signal)]
    async fn device_added(emitter: &SignalEmitter<'_>, device: ObjectPath<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn device_removed(emitter: &SignalEmitter<'_>, device: ObjectPath<'_>) -> zbus::Result<()>;
}

struct Device {
    log: Log,
    id: String,
    parent: String,
    status: String,
}

#[interface(name = "org.freedesktop.bolt1.Device")]
impl Device {
    #[zbus(property)]
    fn uid(&self) -> &str { &self.id }
    #[zbus(property)]
    fn name(&self) -> String { format!("Dock {}", self.id) }
    #[zbus(property)]
    fn parent(&self) -> &str { &self.parent }
    #[zbus(property)]
    fn status(&self) -> &str { &self.status }

    fn authorize(&self, flags: String) -> fdo::Result<()> {
        self.log.lock().expect("log").push(format!("authorize {} {flags}", self.id));
        verdict(&self.id)
    }
}

struct Port {
    world: World,
    panel: Connection,
    bolt: Connection,
    log: Log,
}

impl Port {
    /// The service may already know a device.
    fn new(program: &str, first: Option<&str>) -> Result<Self> {
        let (world, panel, log) = desk(program, &ONLY)?;
        let manager = Manager { log: log.clone(), devices: first.map(Into::into).into_iter().collect() };
        let bolt = connection::Builder::address(&*world.system.address)?.serve_at(BOLT, manager)?.build()?;
        let mut port = Self { world, panel, bolt, log };
        if let Some(id) = first {
            port.serve(id, "host", "connected")?;
        }
        port.bolt.request_name("org.freedesktop.bolt")?;
        let _ = begin_with(&mut port.world, program, &ONLY)?;
        Ok(port)
    }

    fn serve(&self, id: &str, parent: &str, status: &str) -> Result<()> {
        ensure!(self.bolt.object_server().at(path(id), Device { log: self.log.clone(), id: id.into(), parent: parent.into(), status: status.into() })?, "{id} is there");
        Ok(())
    }

    fn plug(&self, id: &str, parent: &str, status: &str) -> Result<()> {
        self.serve(id, parent, status)?;
        Ok(zbus::block_on(Manager::device_added(&SignalEmitter::new(self.bolt.inner(), BOLT)?, path(id).as_str().try_into()?))?)
    }

    fn unplug(&self, id: &str) -> Result<()> {
        self.bolt.object_server().remove::<Device, _>(path(id))?;
        Ok(zbus::block_on(Manager::device_removed(&SignalEmitter::new(self.bolt.inner(), BOLT)?, path(id).as_str().try_into()?))?)
    }

    fn log(&self) -> Vec<String> { self.log.lock().expect("log").clone() }
}

/// The messages in order, with the numbers that the panel gave them, and everything else. KDE's asks about 0 devices when
/// the only one is gone. It also closes messages that somebody has just answered, although the panel has done that.
fn messages(log: Vec<String>, answered: &[usize]) -> (Vec<String>, Vec<u32>) {
    let (mut out, mut ids) = (Vec::new(), Vec::new());
    for line in log {
        if let Some((Ok(id), message)) = line.split_once(": ").map(|(id, m)| (id.parse::<u32>(), m)) {
            if !message.contains("\"0 nicht autorisierte") {
                ids.push(id);
                out.push(format!("{}: {message}", ids.len()));
            }
        } else if let Some(id) = line.strip_prefix("close ").and_then(|id| id.parse::<u32>().ok()) {
            let which = ids.iter().position(|i| *i == id).map(|i| i + 1).filter(|i| !answered.contains(i));
            out.extend(which.map(|i| format!("close {i}")));
        } else {
            out.push(line);
        }
    }
    (out, ids)
}

fn story(seed: u64) -> Result<usize> {
    let mut r = Random(seed * 31 + 7);
    let sides = [Port::new(PROGRAMS[0], None)?, Port::new(PROGRAMS[1], None)?];
    // Which devices are in the message that is open, and its number
    let (mut open, mut shown): (Option<(Vec<String>, usize)>, usize) = (None, 0);
    let (mut story, mut answered) = (Vec::new(), Vec::new());
    for step in 0..8 {
        match open.take() {
            None => {
                let mut devices: Vec<String> = Vec::new();
                for n in 0..=r.below(3) {
                    let id = format!("{}{step}{n}", r.one(&["a", "b", "bad", "known"]));
                    let parent = devices.last().cloned().unwrap_or_else(|| "host".into());
                    let status = if id.starts_with("known") { "authorized" } else { r.one(&["connected", "connecting", "unknown", "auth-error"]) };
                    sides.iter().try_for_each(|s| s.plug(&id, &parent, status))?;
                    story.push(format!("plug {id} {status}"));
                    if status != "authorized" {
                        devices.push(id);
                    }
                }
                // One goes before anybody was asked.
                if r.below(3) == 0 && !devices.is_empty() {
                    let id = devices.remove(r.below(devices.len() as u64) as usize);
                    sides.iter().try_for_each(|s| s.unplug(&id))?;
                    story.push(format!("quickly unplug {id}"));
                }
                if !devices.is_empty() {
                    shown += 1;
                    open = Some((devices, shown));
                }
            }
            Some((mut devices, _)) if r.below(3) == 0 => {
                let id = devices.remove(r.below(devices.len() as u64) as usize);
                sides.iter().try_for_each(|s| s.unplug(&id))?;
                story.push(format!("unplug {id}"));
                if !devices.is_empty() {
                    shown += 1;
                    open = Some((devices, shown));
                }
            }
            Some((devices, id)) => {
                let button = r.one(&[Some("1"), Some("2"), None]);
                sides.iter().try_for_each(|s| answer(&s.panel, messages(s.log(), &[]).1[id - 1], button))?;
                story.push(format!("answer {button:?}"));
                answered.push(id);
                // Then there is another message.
                shown += usize::from(button.is_some() && devices.iter().any(|d| d.starts_with("bad")));
            }
        }
        thread::sleep(Duration::from_millis(1000));
        let theirs = messages(sides[0].log(), &answered).0;
        let ours = settled(|| Ok(messages(sides[1].log(), &[]).0), Some(&theirs))?;
        ensure!(theirs == ours, "story {seed}: {story:#?}\n{theirs:#?}\n{ours:#?}");
        ensure!(ours.iter().filter(|l| l.contains("Thunderbolt")).count() == shown, "story {seed}: {story:#?}\nnot {shown} messages: {ours:#?}");
    }
    Ok(sides[1].log().len())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_thunderbolt() -> Result<()> {
    let (next, all) = (AtomicU64::new(0), AtomicU64::new(0));
    thread::scope(|s| {
        let threads: Vec<_> = (0..5).map(|_| s.spawn(|| -> Result<()> {
            loop {
                let seed = next.fetch_add(1, Ordering::Relaxed);
                if seed >= 25 {
                    return Ok(());
                }
                all.fetch_add(story(seed)? as u64, Ordering::Relaxed);
            }
        })).collect();
        threads.into_iter().try_for_each(|t| t.join().expect("story"))
    })?;
    println!("25 stories, {} things happened, 0 differ", all.into_inner());
    Ok(())
}

/// What KDE's doesn't do.
#[test]
#[ignore = "needs KDE's program"]
fn thunderbolt() -> Result<()> {
    let port = Port::new(PROGRAMS[1], Some("first"))?;
    thread::sleep(Duration::from_millis(900));
    let last = || port.log().last().cloned().context("nothing happened");
    ensure!(last()?.contains("Dock first"), "nobody asked about what was there before: {:?}", port.log());
    // Two messages: only one of them goes with its device.
    port.plug("second", "first", "connected")?;
    thread::sleep(Duration::from_millis(900));
    ensure!(last()?.contains("Dock second"), "{:?}", port.log());
    port.unplug("first")?;
    thread::sleep(Duration::from_millis(900));
    ensure!(last()? == "close 1", "{:?}", port.log());
    // bolt trusts it by itself.
    port.plug("mine", "host", "authorizing")?;
    thread::sleep(Duration::from_millis(900));
    ensure!(last()? == "close 1", "{:?}", port.log());
    // The one that is nearer to the computer comes first.
    port.plug("c", "b", "connected")?;
    port.plug("a", "host", "connected")?;
    port.plug("b", "a", "connected")?;
    thread::sleep(Duration::from_millis(900));
    answer(&port.panel, 3, Some("1"))?;
    thread::sleep(Duration::from_millis(300));
    let calls: Vec<_> = port.log().into_iter().filter(|l| l.starts_with("authorize")).collect();
    ensure!(calls == ["a", "b", "c"].map(|d| format!("authorize {d} nokey | boot")), "{calls:?}");
    // The service starts again. Nobody can say yes in between, and then it's one question about both.
    port.bolt.release_name("org.freedesktop.bolt")?;
    thread::sleep(Duration::from_millis(300));
    ensure!(last()?.starts_with("close "), "{:?}", port.log());
    port.plug("later", "host", "connected")?;
    port.bolt.object_server().interface::<_, Manager>(BOLT)?.get_mut().devices = vec!["later".into(), "second".into()];
    port.bolt.request_name("org.freedesktop.bolt")?;
    thread::sleep(Duration::from_millis(900));
    ensure!(last()?.contains("2 nicht autorisierte"), "{:?}", port.log());
    Ok(())
}
