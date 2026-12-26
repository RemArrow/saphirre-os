// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Networks without any: NetworkManager, SIM cards, the wallet and the user are made up. The clock goes faster.
use super::disks::{Collections, OURS, Wallet, asked, fresh, say};
use super::questions::MESSAGES;
use super::{DBusProxy, Log, PROGRAMS, begin_with, settled, world_with};
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::pretend::{Objects, Pretend, Properties, properties};
use saphirre_kde::testing::{Random, World, windows};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use zbus::blocking::{Connection, connection};
use zbus::message::Message;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{MatchRule, fdo, interface};

const ONLY: [&str; 2] = ["statusnotifierwatcher", "networkmanagement"];
const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const VPN: &str = "org.freedesktop.NetworkManager.VPN.Connection";
const AGENT: &str = "org.freedesktop.NetworkManager.SecretAgent";
const MODEMS: &str = "org.freedesktop.ModemManager1";
const LOGIN: [&str; 3] = ["org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager"];
const SPEED: u64 = 5;
/// Ten seconds and a bit for the programs
const A_WHILE: Duration = Duration::from_millis(10_000 / SPEED + 300);

type Settings = BTreeMap<String, Properties>;

/// Name and type
const CONNECTIONS: [(&str, &str); 8] = [
    ("Home & <Wi-Fi>", "802-11-wireless"), ("Cable 'one'", "802-3-ethernet"), ("Tunnel", "wireguard"), ("Phone", "bluetooth"), ("br0", "bridge"), ("Work", "vpn"), ("Mobile", "gsm"), ("tun0", "tun"),
];
/// Name and number of the type
const DEVICES: [(&str, u32); 9] = [("wlp1s0", 2), ("enp0s1", 1), ("AA:BB", 5), ("ttyUSB0", 8), ("vlan1", 11), ("dsl", 12), ("br0", 13), ("lo", 32), ("team0", 15)];

fn connection(i: usize) -> String { format!("{ROOT}/Settings/{i}") }

fn device(i: usize) -> String { format!("{ROOT}/Devices/{i}") }

fn active(i: usize) -> String { format!("{ROOT}/ActiveConnection/{i}") }

fn path(text: &str) -> Value<'static> { ObjectPath::try_from(text.to_owned()).expect("path").into() }

fn paths(all: impl IntoIterator<Item = String>) -> Value<'static> { all.into_iter().map(|p| ObjectPath::try_from(p).expect("path")).collect::<Vec<_>>().into() }

fn uuid(i: usize) -> String { format!("00000000-1111-2222-3333-{i:012}") }

fn settings(i: usize) -> Settings {
    let (name, kind) = CONNECTIONS[i];
    BTreeMap::from([("connection".into(), properties([("id", name.into()), ("uuid", uuid(i).into()), ("type", kind.into())])), (kind.into(), Properties::new())])
}

fn new_active(i: usize, state: u32) -> Settings {
    let (name, kind) = CONNECTIONS[i];
    let is_vpn = kind == "vpn";
    let mut all = Settings::from([(ACTIVE.into(), properties([
        ("Connection", path(&connection(i))), ("SpecificObject", path("/")), ("Id", name.into()), ("Uuid", uuid(i).into()), ("Type", kind.into()), ("Devices", paths([device(0)])), ("State", state.into()), ("Default", false.into()), ("Vpn", is_vpn.into()),
    ]))]);
    if is_vpn {
        all.insert(VPN.into(), properties([("VpnState", 1u32.into()), ("Banner", "".into())]));
    }
    all
}

fn networks(internet: u32) -> Objects {
    let mut all = Objects::from([("/org/freedesktop".into(), BTreeMap::new())]);
    let mut add = |path: &str, interface: &str, properties: Properties| drop(all.insert(path.into(), BTreeMap::from([(interface.to_owned(), properties)])));
    let devices = || paths((0..DEVICES.len()).map(device));
    add(ROOT, NM, properties([
        ("Version", "1.58.1".into()), ("State", 70u32.into()), ("Connectivity", internet.into()), ("Devices", devices()), ("AllDevices", devices()), ("ActiveConnections", paths([])), ("PrimaryConnection", path("/")), ("ActivatingConnection", path("/")),
        ("ConnectivityCheckUri", "http://example.org/check?a=b&c".into()), ("ConnectivityCheckAvailable", true.into()), ("ConnectivityCheckEnabled", true.into()), ("NetworkingEnabled", true.into()), ("WirelessEnabled", true.into()),
    ]));
    add(&format!("{ROOT}/Settings"), "org.freedesktop.NetworkManager.Settings", properties([("Connections", paths((0..CONNECTIONS.len()).map(connection))), ("Hostname", "computer".into()), ("CanModify", true.into())]));
    add(&format!("{ROOT}/AgentManager"), "org.freedesktop.NetworkManager.AgentManager", Properties::new());
    for i in 0..CONNECTIONS.len() {
        add(&connection(i), "org.freedesktop.NetworkManager.Settings.Connection", properties([("Unsaved", false.into()), ("Flags", 0u32.into()), ("Filename", "".into())]));
    }
    for (i, (name, kind)) in DEVICES.iter().enumerate() {
        add(&device(i), DEVICE, properties([("Interface", (*name).into()), ("IpInterface", (*name).into()), ("DeviceType", (*kind).into()), ("State", 30u32.into()), ("Managed", true.into()), ("ActiveConnection", path("/")), ("AvailableConnections", paths([])), ("Udi", format!("/sys/{name}").into())]));
    }
    all
}

/// A panel that changes messages in their place. The last is how long it takes for that.
#[derive(Clone, Default)]
struct Screen(Arc<Mutex<Vec<(u32, String)>>>, Log, Arc<Mutex<Duration>>);

#[interface(name = "org.freedesktop.Notifications")]
impl Screen {
    fn get_capabilities(&self) -> Vec<String> { vec!["body".into(), "body-markup".into(), "actions".into()] }

    #[expect(clippy::too_many_arguments, reason = "that is how it is")]
    async fn notify(&self, name: String, old: u32, icon: String, title: String, text: String, actions: Vec<String>, hints: HashMap<String, OwnedValue>, time: i32) -> u32 {
        let pause = *self.2.lock().expect("pause");
        async_io::Timer::after(pause).await;
        let hints: BTreeMap<_, _> = hints.into_iter().filter(|(k, _)| k != "desktop-entry").collect();
        let text = format!("{name:?} {icon:?} {title:?} {text:?} {actions:?} {hints:?} {time}");
        let (mut all, mut log) = (self.0.lock().expect("screen"), self.1.lock().expect("log"));
        if let Some(shown) = all.iter_mut().find(|(id, _)| *id == old) {
            log.push(format!("changes {} into {text}", shown.1));
            shown.1 = text;
            return old;
        }
        log.push(format!("shows {text}"));
        let id = all.iter().map(|(id, _)| *id).max().unwrap_or(0).max(log.len() as u32 + 100) + 1;
        all.push((id, text));
        id
    }

    async fn close_notification(&self, id: u32, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) -> fdo::Result<()> {
        let gone = self.0.lock().expect("screen").extract_if(.., |(i, _)| *i == id).next();
        if let Some((_, text)) = gone {
            self.1.lock().expect("log").push(format!("closes {text}"));
        }
        Ok(Self::notification_closed(&emitter, id, 3).await?)
    }

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, key: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn notification_closed(emitter: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;
}

/// Who answers NetworkManager's questions
#[derive(Default)]
struct Answerer {
    name: String,
    /// So many times it can't sign up.
    refusals: u32,
}

struct Side {
    world: World,
    nm: Pretend,
    login: Pretend,
    modems: Pretend,
    bus: Connection,
    panel: Connection,
    screen: Screen,
    wallet: Wallet,
    log: Log,
    agent: Arc<Mutex<Answerer>>,
    /// How many questions and starts of programs we know already
    seen: Mutex<[usize; 2]>,
}

/// Shows a value without its types, sorted.
fn show(value: &Value) -> String {
    match value {
        Value::Value(v) => show(v),
        Value::Dict(d) => {
            let mut all: Vec<_> = d.iter().map(|(k, v)| format!("{}: {}", show(k), show(v))).collect();
            all.sort();
            format!("{{{}}}", all.join(", "))
        }
        Value::Array(a) => format!("[{}]", a.iter().map(show).collect::<Vec<_>>().join(", ")),
        Value::Str(s) => format!("{:?}", s.as_str()),
        other => other.to_string(),
    }
}

fn shown(all: &BTreeMap<String, BTreeMap<String, OwnedValue>>) -> String {
    all.iter().map(|(part, s)| format!("{part}: {{{}}}", s.iter().map(|(k, v)| format!("{k}: {}", show(v))).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join("; ")
}

/// What NetworkManager and the modems do for others
fn helper(bus: &Connection, log: &Log, agent: &Mutex<Answerer>, message: &Message) -> bool {
    let (header, body) = (message.header(), message.body());
    let (member, place) = (header.member().map_or("", |m| m.as_str()), header.path().map_or("", |p| p.as_str()));
    let say = |what: String| log.lock().expect("log").push(what);
    let done = match member {
        "RegisterWithCapabilities" => {
            let mut agent = agent.lock().expect("agent");
            if agent.refusals > 0 {
                agent.refusals -= 1;
                return bus.reply_error(&header, "org.freedesktop.DBus.Error.UnknownObject", &"not yet").is_ok();
            }
            agent.name = header.sender().map(ToString::to_string).unwrap_or_default();
            say(format!("agent {:?}", body.deserialize::<(String, u32)>().ok()));
            bus.reply(&header, &())
        }
        "Unregister" => bus.reply(&header, &()),
        "GetSettings" => {
            let i: usize = place.rsplit('/').next().and_then(|i| i.parse().ok()).unwrap_or(0);
            let mut all = if i < CONNECTIONS.len() { settings(i) } else { wanted((i / 100) as u64, i % 100).0 };
            if let Some(bluetooth) = all.get_mut("bluetooth") {
                bluetooth.extend(properties([("bdaddr", vec![0x11u8, 0x22, 0x33, 0x44, 0x55, 1].into()), ("type", "panu".into())]));
            }
            bus.reply(&header, &(all,))
        }
        "AddConnection" => {
            let mut all: BTreeMap<String, BTreeMap<String, OwnedValue>> = body.deserialize().unwrap_or_default();
            let number = all.get("connection").and_then(|c| c.get("uuid")).map(|u| show(u).len());
            // KDE's also writes down what NetworkManager does anyway.
            all.retain(|part, _| ["connection", "bluetooth", "gsm"].contains(&&**part));
            all.values_mut().for_each(|s| s.retain(|key, _| ["id", "type", "bdaddr", "apn", "username", "password"].contains(&&**key)));
            say(format!("new connection {number:?} {}", shown(&all)));
            bus.reply(&header, &ObjectPath::try_from(connection(99)).expect("path"))
        }
        "SendPin" | "SendPuk" => {
            let texts = body.deserialize::<(String, String)>().map(|(a, b)| vec![a, b]).or_else(|_| body.deserialize::<String>().map(|a| vec![a])).unwrap_or_default();
            say(format!("{member} {place} {texts:?}"));
            if texts[0].starts_with('9') { bus.reply_error(&header, "org.freedesktop.ModemManager1.Error.MobileEquipment.IncorrectPassword", &"Incorrect password") } else { bus.reply(&header, &()) }
        }
        _ => return false,
    };
    done.is_ok()
}

fn pretend(world: &World, service: &str, root: &str, objects: Objects, log: &Log, agent: &Arc<Mutex<Answerer>>) -> Result<Pretend> {
    let own = Arc::new(Mutex::new(None::<Connection>));
    let (bus, log, agent) = (own.clone(), log.clone(), agent.clone());
    let all = Pretend::with(&world.system, service, root, &[("CheckConnectivity", "Connectivity")], objects, move |m| {
        let bus = bus.lock().expect("bus").clone();
        bus.is_some_and(|b| helper(&b, &log, &agent, m))
    })?;
    *own.lock().expect("bus") = Some(all.bus.clone());
    Ok(all)
}

impl Side {
    /// `more` are numbers of connections that have passwords.
    fn new(program: &str, config: &str, internet: u32, speed: u64, more: &[usize]) -> Result<Self> {
        windows("modules")?;
        let mut world = world_with(program, &ONLY)?;
        let library = if program == PROGRAMS[0] { "/tmp/clock.so:/tmp/ask.so" } else { "/tmp/clock.so" };
        world.variables.extend([("LD_PRELOAD", library.to_owned()), ("SPEED", speed.to_string()), ("SSH_AUTH_SOCK", "/run/ssh".into()), ("KDE_SESSION_VERSION", "6".into())].map(|(k, v)| (k.into(), v)));
        world.write("config/plasma-nm", config)?;
        world.write("home/.local/share/applications/browser.desktop", &format!("[Desktop Entry]\nType=Application\nName=Browser\nExec={} %u\nMimeType=x-scheme-handler/http;x-scheme-handler/https;\n", world.folder.join("start").display()))?;
        world.write("config/mimeapps.list", "[Default Applications]\nx-scheme-handler/http=browser.desktop\nx-scheme-handler/https=browser.desktop\n")?;
        world.write("start", &format!("#!/bin/sh\necho \"$1\" >> {}\n", world.folder.join("started").display()))?;
        fs::set_permissions(world.folder.join("start"), fs::Permissions::from_mode(0o755))?;
        let (log, agent, screen, wallet) = (Log::default(), Arc::default(), Screen::default(), Wallet::default());
        let mut objects = networks(internet);
        for i in more {
            objects.insert(connection(*i), BTreeMap::from([("org.freedesktop.NetworkManager.Settings.Connection".into(), properties([("Unsaved", false.into()), ("Flags", 0u32.into()), ("Filename", "".into())]))]));
        }
        if let Some(all) = objects.get_mut(&format!("{ROOT}/Settings")).and_then(|o| o.values_mut().next()) {
            all.insert("Connections".into(), paths((0..CONNECTIONS.len()).chain(more.iter().copied()).map(connection)));
        }
        let nm = pretend(&world, NM, "/org/freedesktop", objects, &log, &agent)?;
        let login = Pretend::new(&world.system, LOGIN[0], LOGIN[1], &[], Objects::new())?;
        let modems = pretend(&world, MODEMS, "/org/freedesktop/ModemManager1", Objects::from([("/org/freedesktop/ModemManager1".into(), BTreeMap::from([(MODEMS.into(), properties([("Version", "1.24.2".into())]))]))]), &log, &agent)?;
        let panel = connection::Builder::address(&*world.session.address)?.name("org.freedesktop.Notifications")?.name("org.kde.kwalletd6")?.serve_at(MESSAGES, screen.clone())?.serve_at("/modules/kwalletd6", wallet.clone())?.name("org.freedesktop.secrets")?.serve_at("/org/freedesktop/secrets", Collections)?.serve_at("/collection/network", wallet.collection())?.build()?;
        let ears = world.session.connect()?;
        let errors = super::listen(&ears, MatchRule::builder().interface("org.kde.plasmanetworkmanagement")?.member("secretsError")?.build(), |m| format!("{:?}", m.body().deserialize::<(String, String)>().ok()))?;
        let own = log.clone();
        thread::spawn(move || {
            let _ears = ears;
            while Arc::strong_count(&own) > 1 {
                own.lock().expect("log").extend(errors.lock().expect("log").drain(..));
                thread::sleep(Duration::from_millis(5));
            }
        });
        let bus = begin_with(&mut world, program, &ONLY)?;
        Ok(Self { world, nm, login, modems, bus, panel, screen, wallet, log, agent, seen: Mutex::default() })
    }

    /// Ours only looks at its clock when something happens.
    fn wake(&self) -> Result<()> { Ok(self.bus.call_method(Some("org.kde.kded6"), "/kded", Some("org.freedesktop.DBus.Peer"), "Ping", &()).map(drop)?) }

    fn news(&self) -> Result<Vec<String>> {
        let mut all: Vec<_> = self.log.lock().expect("log").drain(..).chain(self.screen.1.lock().expect("log").drain(..)).collect();
        let [seen, started] = &mut *self.seen.lock().expect("numbers");
        all.extend(asked(&self.world, seen)?.iter().map(|one| format!("asks {one}")));
        all.extend(fresh(&self.world, "started", started).iter().map(|t| format!("starts {t:?}")));
        all.sort();
        Ok(all)
    }

    fn answer(&self, title: &str, button: Option<&str>) -> Result<bool> {
        let gone = self.screen.0.lock().expect("screen").extract_if(.., |(_, t)| t == title).next();
        let Some((id, _)) = gone else { return Ok(false) };
        let emitter = SignalEmitter::new(self.panel.inner(), MESSAGES)?;
        if let Some(button) = button {
            zbus::block_on(Screen::action_invoked(&emitter, id, button))?;
        }
        zbus::block_on(Screen::notification_closed(&emitter, id, 2))?;
        Ok(true)
    }
}

/// What both have done since the last time. It has to be the same.
fn same(sides: &mut [Side; 2], done: &[String]) -> Result<Vec<String>> {
    let mut all = [Vec::new(), Vec::new()];
    // KDE's needs some time for its first window.
    for _ in 0..40 {
        settled(|| {
            thread::sleep(Duration::from_millis(10));
            for (side, all) in sides.iter().zip(&mut all) {
                all.extend(side.news()?);
                all.sort();
            }
            Ok((all.clone(), all[0] == all[1]))
        }, None)?;
        if all[0] == all[1] {
            break;
        }
    }
    let last = &done[done.len().saturating_sub(12)..];
    ensure!(all[0] == all[1], "after {last:#?}\nKDE's: {:#?}\nours: {:#?}\n{}", all[0], all[1], sides[1].world.end());
    for side in sides {
        ensure!(side.world.running(), "after {last:#?}: {}", side.world.end());
    }
    let [first, _] = all;
    Ok(first)
}

/// Networks come and go, the computer sleeps, and the user reads all about it.
fn story(seed: u64, config: &str, steps: usize) -> Result<BTreeMap<String, usize>> {
    let mut r = Random(seed);
    let internet = r.one(&[4u32, 4, 2, 3]);
    let mut sides = [Side::new(PROGRAMS[0], config, internet, SPEED, &[])?, Side::new(OURS, config, internet, SPEED, &[])?];
    // Number of the object, of the connection, and how far it is
    let mut on: Vec<(usize, usize, u32)> = Vec::new();
    let (mut next, mut seen, mut done) = (1, BTreeMap::new(), vec![format!("start with {internet}")]);
    // So many things have happened within ten seconds that matter. There isn't time for more.
    let mut quick = Some(0);
    for _ in 0..steps {
        for line in same(&mut sides, &done)? {
            *seen.entry(line.split('"').next().unwrap_or_default().to_owned() + line.split("eventId\": ").nth(1).and_then(|e| e.split(['}', ',']).next()).unwrap_or_default()).or_default() += 1;
        }
        quick = quick.map(|q| q + 1);
        let what = if quick.is_some_and(|q| q > 5) { 0 } else { r.below(19) };
        let list = |on: &[(usize, usize, u32)]| paths(on.iter().map(|(n, ..)| active(*n)));
        let step = match what {
            0 => {
                if quick.take().is_none() {
                    continue;
                }
                thread::sleep(A_WHILE);
                for side in &sides {
                    side.wake()?;
                }
                thread::sleep(Duration::from_millis(100));
                "wait".into()
            }
            1..=3 if on.len() < 4 => {
                let i = r.below(CONNECTIONS.len() as u64) as usize;
                on.push((next, i, 1));
                for side in &sides {
                    side.nm.add(&active(next), new_active(i, 1))?;
                    side.nm.set(ROOT, NM, "ActiveConnections", list(&on))?;
                    side.nm.set(ROOT, NM, "PrimaryConnection", path(&active(next)))?;
                }
                next += 1;
                format!("{} begins", CONNECTIONS[i].0)
            }
            4..=11 if !on.is_empty() => {
                let which = r.below(on.len() as u64) as usize;
                let (number, i, state) = on[which];
                if CONNECTIONS[i].1 == "vpn" {
                    let (state, reason) = (r.one(&[3u32, 5, 6, 7]), r.below(13) as u32);
                    for side in &sides {
                        side.nm.set(&active(number), VPN, "VpnState", state)?;
                        side.nm.signal(&active(number), VPN, "VpnStateChanged", &(state, reason))?;
                    }
                    format!("VPN {state} {reason}")
                } else if state < 4 {
                    let state = if state == 1 { r.one(&[2, 2, 4]) } else { state + 1 };
                    on[which].2 = state;
                    for side in &sides {
                        side.nm.signal(&active(number), ACTIVE, "StateChanged", &(state, 1u32))?;
                        side.nm.set(&active(number), ACTIVE, "State", state)?;
                    }
                    format!("{} is {state}", CONNECTIONS[i].0)
                } else {
                    on.remove(which);
                    for side in &sides {
                        side.nm.set(ROOT, NM, "ActiveConnections", list(&on))?;
                        side.nm.remove(&active(number))?;
                    }
                    format!("{} is gone", CONNECTIONS[i].0)
                }
            }
            12 | 13 => {
                let (i, state, reason) = (r.below(DEVICES.len() as u64) as usize, r.one(&[120u32, 120, 100, 30]), r.below(63) as u32);
                for side in &sides {
                    side.nm.set(&device(i), DEVICE, "State", state)?;
                    side.nm.signal(&device(i), DEVICE, "StateChanged", &(state, 50u32, reason))?;
                }
                format!("device {} is {state} because {reason}", DEVICES[i].0)
            }
            14 | 15 => {
                let sleeps = quick.is_none() && r.below(2) == 0;
                quick = (!sleeps).then_some(1);
                for side in &sides {
                    side.login.signal(LOGIN[1], LOGIN[2], "PrepareForSleep", &sleeps)?;
                }
                format!("sleep {sleeps}")
            }
            16 => {
                let now = r.one(&[1u32, 2, 3, 4]);
                // KDE's puts the name of a network that wants a login into the message about limited access, if that is open.
                let limited: Vec<_> = sides[0].screen.0.lock().expect("screen").iter().filter(|(_, t)| t.contains("LimitedConnectivity")).map(|(_, t)| t.clone()).collect();
                for title in limited {
                    for side in &sides {
                        ensure!(side.answer(&title, None)?, "no {title}");
                    }
                }
                thread::sleep(Duration::from_millis(50));
                for side in &sides {
                    side.nm.set(ROOT, NM, "Connectivity", now)?;
                }
                quick = quick.or((now == 3).then_some(1));
                format!("internet {now}")
            }
            _ => {
                let all: Vec<_> = sides[0].screen.0.lock().expect("screen").iter().map(|(_, t)| t.clone()).collect();
                if all.is_empty() {
                    continue;
                }
                let title = r.one(&all);
                let button = (title.contains("[\"1\"") && r.below(3) > 0).then_some("1");
                for side in &sides {
                    ensure!(side.answer(&title, button)?, "no {title}");
                }
                if button.is_some() {
                    // The browser takes its time.
                    thread::sleep(Duration::from_millis(1200));
                    quick = quick.map(|_| 9);
                }
                format!("{button:?} on {title}")
            }
        };
        done.push(step);
        thread::sleep(Duration::from_millis(70));
    }
    same(&mut sides, &done)?;
    Ok(seen)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_networks() -> Result<()> {
    let cases = [(3u64, ""), (77, ""), (1234, ""), (99, "[General]\nConnectionNotificationsEnabled=false\n"), (4711, ""), (31, "")];
    let mut all = BTreeMap::<String, usize>::new();
    let running: Vec<_> = cases.iter().map(|&(seed, config)| thread::spawn(move || story(seed, config, 150).with_context(|| format!("seed {seed}")))).collect();
    for one in running {
        for (what, count) in one.join().expect("test")? {
            *all.entry(what).or_default() += count;
        }
    }
    println!("{} steps, 0 differ: {all:#?}", cases.len() * 150);
    Ok(())
}

const ONLY_VPN: u64 = 10_000;

/// A connection whose password somebody needs, and the part of it that has the password
fn wanted(seed: u64, number: usize) -> (Settings, String) {
    let r = &mut Random(number as u64 * 7919 + seed);
    let mut names = properties([("id", format!("Net {number} & <co>").into()), ("uuid", uuid(number + 50).into())]);
    let is_own = r.below(2) == 0;
    if is_own {
        names.insert("permissions".into(), vec!["user:root:".to_owned()].into());
    }
    let mut all = Settings::new();
    // KDE's asks again each time if the wallet should have the password (1) for a connection that isn't only for one user.
    let kept = u32::from(is_own);
    let flags = |r: &mut Random| r.one(&[0u32, kept, kept, 2, 4]);
    // Some stories are only about VPNs.
    let kind = if seed >= ONLY_VPN { 11 } else { r.below(12) };
    let (kind, part, own) = match kind {
        0..=2 => {
            let method = r.one(&["wpa-psk", "wpa-psk", "sae", "none", "owe", "ieee8021x"]);
            let mut own = properties([("key-mgmt", method.into())]);
            match method {
                "none" => own.extend(properties([("wep-tx-keyidx", (r.below(4) as u32).into()), ("wep-key-type", r.one(&[1u32, 2]).into()), ("wep-key-flags", flags(r).into())])),
                "ieee8021x" => own.extend(properties([("auth-alg", "leap".into()), ("leap-username", "me".into()), ("leap-password-flags", flags(r).into())])),
                _ => own.extend(properties([("psk-flags", flags(r).into())])),
            }
            ("802-11-wireless", "802-11-wireless-security", own)
        }
        3 | 4 => {
            let mut own = properties([("eap", vec![r.one(&["ttls", "peap", "tls", "pwd"]).to_owned()].into()), ("identity", "me".into())]);
            // KDE's doesn't look at the choice for the other methods.
            let choice = if own["eap"].to_string().contains("tls\"") && !own["eap"].to_string().contains("ttls") || own["eap"].to_string().contains("pwd") { r.one(&[0u32, kept]) } else { flags(r) };
            own.extend(properties([("password-flags", choice.into()), ("private-key-password-flags", choice.into()), ("phase2-auth", "mschapv2".into())]));
            all.insert("802-11-wireless-security".into(), properties([("key-mgmt", "wpa-eap".into())]));
            ("802-11-wireless", "802-1x", own)
        }
        5 => {
            // KDE's forgets the password when it saves the PIN, and the other way round.
            ("gsm", "gsm", properties([("apn", "internet".into()), ("password-flags", r.one(&[0u32, kept, 2]).into()), ("pin", "1234".into())]))
        }
        6 => ("pppoe", "pppoe", properties([("username", "me".into()), ("password-flags", r.one(&[0u32, kept]).into())])),
        7 => ("wireguard", "wireguard", properties([("private-key-flags", flags(r).into())])),
        _ => {
            let name = r.one(&["openvpn", "vpnc", "l2tp", "pptp", "sstp", "ssh", "iodine", "libreswan", "strongswan", "fortisslvpn"]);
            // KDE's never saves those with 1.
            let some = |r: &mut Random| r.one(&["0", "0", "2", "4"]).to_owned();
            let mut data: BTreeMap<&str, String> = match name {
                "openvpn" => [("connection-type", r.one(&["password", "tls", "password-tls", "static-key"]).to_owned()), ("key", "/key".into()), ("password-flags", some(r)), ("cert-pass-flags", some(r)), ("http-proxy-password-flags", some(r))].into(),
                "vpnc" => [("IPSec ID", "group".to_owned()), ("Xauth username", "me".into()), ("Xauth password-flags", some(r)), ("IPSec secret-flags", some(r))].into(),
                "l2tp" => [("user-auth-type", r.one(&["password", "tls", ""]).to_owned()), ("machine-auth-type", r.one(&["psk", "tls", ""]).to_owned()), ("password-flags", some(r)), ("user-certpass-flags", some(r)), ("machine-certpass-flags", some(r)), ("ipsec-psk-flags", some(r))].into(),
                "ssh" => [("auth-type", r.one(&["password", "ssh-agent"]).to_owned()), ("password-flags", "0".into())].into(),
                "libreswan" => [("leftid", "group".to_owned()), ("xauthpasswordinputmodes", r.one(&["save", "ask", "unused"]).to_owned()), ("pskinputmodes", r.one(&["save", "ask", "unused"]).to_owned())].into(),
                "strongswan" => [("method", r.one(&["key", "eap", "smartcard", "psk"]).to_owned()), ("password-flags", "0".into())].into(),
                "fortisslvpn" => [("password-flags", some(r)), ("otp-flags", some(r))].into(),
                _ => [("password-flags", some(r))].into(),
            };
            if name == "openvpn" && r.below(3) == 0 {
                data.insert("proxy-server", "example.org".into());
            }
            let data: HashMap<String, String> = data.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
            ("vpn", "vpn", properties([("service-type", format!("{NM}.{name}").into()), ("data", data.into())]))
        }
    };
    if kind == "802-11-wireless" {
        all.insert(kind.into(), properties([("ssid", format!("Wi-Fi \"{number}\" ä").into_bytes().into()), ("mode", "infrastructure".into())]));
    }
    names.insert("type".into(), kind.into());
    all.insert("connection".into(), names);
    all.insert(part.into(), own);
    (all, part.into())
}

impl Side {
    /// NetworkManager wants a password. The answer comes into the log.
    fn question(&self, method: &'static str, body: impl serde::Serialize + zbus::zvariant::DynamicType + Send + 'static, part: &str) {
        let (bus, log, agent, part) = (self.nm.bus.clone(), self.log.clone(), self.agent.lock().expect("agent").name.clone(), part.to_owned());
        thread::spawn(move || {
            let reply = bus.call_method(Some(&*agent), "/org/freedesktop/NetworkManager/SecretAgent", Some(AGENT), method, &body);
            let text = match reply {
                Ok(reply) if method == "GetSecrets" => {
                    let mut all: BTreeMap<String, BTreeMap<String, OwnedValue>> = reply.body().deserialize().unwrap_or_default();
                    // KDE's sends the rest back, too.
                    all.retain(|k, _| *k == part);
                    shown(&all)
                }
                Ok(_) => "done".into(),
                Err(zbus::Error::MethodError(name, ..)) => name.to_string(),
                Err(e) => format!("{e}"),
            };
            log.lock().expect("log").push(format!("answer to {method}: {text}"));
        });
    }

    fn saved(&self) -> BTreeMap<String, Json> {
        let safe = self.wallet.0.lock().expect("wallet");
        safe.passwords.iter().map(|(k, v)| (k.clone(), serde_json::from_str(v).unwrap_or_else(|_| v.clone().into()))).collect()
    }
}

/// The first line of a question. What else ours says is somewhere else in KDE's window.
fn tidy(line: &str) -> Option<String> {
    let Some(rest) = line.strip_prefix("asks ") else { return Some(line.into()) };
    let mut ask: Json = serde_json::from_str(rest).ok()?;
    ask["text"] = ask["text"].as_str().unwrap_or_default().split("\n\n").next().unwrap_or_default().into();
    // KDE's shows a window without anything to type in.
    ask["fields"].as_array().is_some_and(|f| !f.is_empty()).then(|| format!("asks {ask}"))
}

fn passwords(seed: u64, config: &str, steps: usize) -> Result<BTreeMap<String, usize>> {
    let mut r = Random(seed);
    let count = if seed >= ONLY_VPN { 60 } else { 12 };
    let more: Vec<_> = (0..count).map(|n| seed as usize * 100 + n).collect();
    let mut sides = [Side::new(PROGRAMS[0], config, 4, 1, &more)?, Side::new(OURS, config, 4, 1, &more)?];
    let (mut done, mut seen) = (vec!["start".to_owned()], BTreeMap::<String, usize>::new());
    let mut look = |sides: &mut [Side; 2], done: &[String], until: &str| -> Result<Vec<String>> {
        let mut all = [Vec::new(), Vec::new()];
        for _ in 0..150 {
            thread::sleep(Duration::from_millis(10));
            for (side, all) in sides.iter().zip(&mut all) {
                all.extend(side.news()?.iter().filter_map(|l| tidy(l)));
            }
            if all.iter().all(|a| a.iter().any(|l| l.starts_with("answer") || l.starts_with(until))) {
                break;
            }
        }
        // Saving comes after the answer.
        thread::sleep(Duration::from_millis(60));
        for _ in 0..50 {
            if sides[0].saved() == sides[1].saved() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        for (side, all) in sides.iter().zip(&mut all) {
            all.extend(side.news()?.iter().filter_map(|l| tidy(l)));
            all.sort();
        }
        let last = &done[done.len().saturating_sub(4)..];
        ensure!(all[0] == all[1], "after {last:#?}\nKDE's: {:#?}\nours: {:#?}\n{}", all[0], all[1], sides[1].world.end());
        let saved = [sides[0].saved(), sides[1].saved()];
        ensure!(saved[0] == saved[1], "after {last:#?}\nKDE's: {:#?}\nours: {:#?}", saved[0], saved[1]);
        for line in &all[0] {
            *seen.entry(line.split(['{', '"']).next().unwrap_or_default().into()).or_default() += 1;
        }
        let [first, _] = all;
        Ok(first)
    };
    look(&mut sides, &done, "agent")?;
    for step in 0..steps {
        let number = r.below(count as u64) as usize;
        let (all, part) = wanted(seed, number);
        let copy = || wanted(seed, number).0;
        let place = ObjectPath::try_from(connection(seed as usize * 100 + number))?;
        if r.below(5) == 0 && !part.contains("vpn") && part != "wireguard" {
            // The settings have a new password.
            let has_key = all.get("802-1x").and_then(|s| s.get("eap")).is_some_and(|e| show(e) == "[\"tls\"]");
            let key = if has_key { "private-key-password" } else if part == "802-11-wireless-security" { "psk" } else { "password" };
            let word = format!("new {step} ü\"");
            for side in &sides {
                let mut all = copy();
                all.get_mut(&part).context("no part")?.insert(key.into(), word.clone().into());
                let (bus, agent, place) = (side.nm.bus.clone(), side.agent.lock().expect("agent").name.clone(), place.to_owned());
                // KDE's doesn't answer.
                thread::spawn(move || bus.call_method(Some(&*agent), "/org/freedesktop/NetworkManager/SecretAgent", Some(AGENT), "SaveSecrets", &(all, place)));
            }
            thread::sleep(Duration::from_millis(150));
            done.push(format!("save {word} for {number} {part}"));
            look(&mut sides, &done, "")?;
            continue;
        }
        let flags = r.one(&[0u32, 1, 1, 3, 3, 4, 5, 5, 7]);
        for side in &sides {
            side.question("GetSecrets", (copy(), place.to_owned(), part.clone(), Vec::<String>::new(), flags), &part);
        }
        done.push(format!("{part} of {number} with {flags}: {}", show(&Value::from(all.into_iter().map(|(k, v)| (k, v.into_iter().collect::<HashMap<_, _>>())).collect::<HashMap<_, _>>()))));
        let first = look(&mut sides, &done, "asks")?;
        let Some(ask) = first.iter().find_map(|l| l.strip_prefix("asks ")) else { continue };
        let fields = serde_json::from_str::<Json>(ask)?["fields"].as_array().map_or(0, Vec::len);
        if r.below(6) == 0 {
            for side in &sides {
                side.question("CancelGetSecrets", (place.to_owned(), part.clone()), &part);
            }
            done.push("cancel".into());
            thread::sleep(Duration::from_millis(100));
            look(&mut sides, &done, "answer to C")?;
            continue;
        }
        let words = ["password", "12345678", "abcde", "x", "", "0123456789", "a longer one, with ä and \"quotes\"", "0123456789abcdef0123456789"];
        let reply = if r.below(5) == 0 { json!({}) } else { json!({"texts": (0..fields).map(|_| r.one(&words)).collect::<Vec<_>>(), "kept": false}) };
        for side in &sides {
            say(&side.world, &reply)?;
        }
        done.push(format!("says {reply}"));
        look(&mut sides, &done, "answer to G")?;
    }
    Ok(seen)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_passwords() -> Result<()> {
    let cases = [(5u64, "", 60), (42, "", 60), (2024, "", 60), (8, "[General]\nShowPasswordDialog=false\n", 25), (ONLY_VPN, "", 60), (ONLY_VPN + 1, "", 60)];
    let mut all = BTreeMap::<String, usize>::new();
    for pair in cases.chunks(3) {
        let running: Vec<_> = pair.iter().map(|&(seed, config, steps)| thread::spawn(move || passwords(seed, config, steps).with_context(|| format!("seed {seed}")))).collect();
        for one in running {
            for (what, count) in one.join().expect("test")? {
                *all.entry(what).or_default() += count;
            }
        }
    }
    println!("{} steps, 0 differ: {all:#?}", cases.iter().map(|c| c.2).sum::<usize>());
    Ok(())
}

const MODEM: &str = "org.freedesktop.ModemManager1.Modem";
const OWN: [&str; 3] = ["org.kde.plasmanetworkmanagement", "/org/kde/plasmanetworkmanagement", "org.kde.plasmanetworkmanagement"];

fn modem(i: usize) -> String { format!("/org/freedesktop/ModemManager1/Modem/{i}") }

fn new_modem(i: usize, lock: u32) -> Settings {
    // KDE's asks for its name somewhere else. Without an answer, it takes the place.
    let name = format!("Modem <{i}>");
    let sim = format!("/org/freedesktop/ModemManager1/SIM/{i}");
    let all = properties([("UnlockRequired", lock.into()), ("Sim", path(&sim)), ("Device", name.clone().into()), ("Model", name.into()), ("Manufacturer", "".into()), ("State", 2i32.into()), ("DeviceIdentifier", format!("{i}").into())]);
    BTreeMap::from([(MODEM.into(), all), ("org.freedesktop.ModemManager1.Modem.Simple".into(), Properties::new())])
}

fn cards(seed: u64, config: &str, steps: usize) -> Result<BTreeMap<String, usize>> {
    let mut r = Random(seed);
    let mut sides = [Side::new(PROGRAMS[0], config, 4, 1, &[])?, Side::new(OURS, config, 4, 1, &[])?];
    let (mut there, mut open, mut done, mut seen) = (BTreeMap::<usize, u32>::new(), None, vec!["start".to_owned()], BTreeMap::<String, usize>::new());
    for step in 0..steps {
        for line in same(&mut sides, &done)? {
            *seen.entry(line.split([' ', '/']).next().unwrap_or_default().into()).or_default() += 1;
            if let Some(ask) = line.strip_prefix("asks ") {
                let lock = if serde_json::from_str::<Json>(ask)?["fields"].as_array().map_or(0, Vec::len) == 3 { 4 } else { 2 };
                open = there.iter().find(|(i, l)| **l == lock && ask.contains(&format!("<{i}>"))).map(|(i, l)| (*i, *l));
            }
        }
        let i = r.below(3) as usize;
        let locks = [0u32, 1, 2, 2, 3, 4, 4, 5];
        let what = if let Some((i, lock)) = open.take() {
            match r.below(5) {
                0 => {
                    there.remove(&i);
                    for side in &sides {
                        side.modems.remove(&modem(i))?;
                    }
                    format!("{i} goes while its window is open")
                }
                1 => {
                    for side in &sides {
                        say(&side.world, &json!({}))?;
                    }
                    "no".into()
                }
                _ => {
                    // Some of these can't be right.
                    let pin = r.one(&["1234", "1234", "12345678", "123", "12a4"]);
                    let puk = r.one(&["12345678", "12345678", "1234567"]);
                    let again = if r.below(4) == 0 { "4711" } else { pin };
                    let texts = if lock == 4 { vec![puk, pin, again] } else { vec![pin] };
                    for side in &sides {
                        say(&side.world, &json!({"texts": texts, "kept": false}))?;
                    }
                    format!("{texts:?}")
                }
            }
        } else if step % 5 == 4 {
            let (address, service, name) = (r.one(&["11:22:33:44:55:01", "11:22:33:44:55:02", ""]), r.one(&["nap", "nap", "dun", "gn"]), r.one(&["Phone <1>", "Phone <1>", ""]));
            let mut out = Vec::new();
            for side in &sides {
                let is_there: bool = side.bus.call_method(Some(OWN[0]), OWN[1], Some(OWN[2]), "bluetoothConnectionExists", &(address, service))?.body().deserialize()?;
                out.push(is_there);
                // The others bring a window.
                if service == "nap" {
                    side.bus.call_method(Some(OWN[0]), OWN[1], Some(OWN[2]), "addBluetoothConnection", &(address, service, name))?;
                }
            }
            ensure!(out[0] == out[1], "{address} {service}: {out:?}");
            format!("{address} {service} {out:?}")
        } else if let Some(lock) = there.get_mut(&i) {
            match r.below(4) {
                0 => {
                    there.remove(&i);
                    for side in &sides {
                        side.modems.remove(&modem(i))?;
                    }
                    format!("{i} goes")
                }
                1 => {
                    for side in &sides {
                        side.bus.call_method(Some(OWN[0]), OWN[1], Some(OWN[2]), "unlockModem", &modem(i))?;
                    }
                    format!("{i} should be unlocked, it wants {lock}")
                }
                _ => {
                    let new = r.one(&locks);
                    if new == *lock {
                        continue;
                    }
                    *lock = new;
                    for side in &sides {
                        side.modems.set(&modem(i), MODEM, "UnlockRequired", new)?;
                    }
                    format!("{i} wants {new}")
                }
            }
        } else {
            let lock = r.one(&locks);
            there.insert(i, lock);
            for side in &sides {
                side.modems.add(&modem(i), new_modem(i, lock))?;
            }
            format!("{i} comes and wants {lock}")
        };
        done.push(what);
        thread::sleep(Duration::from_millis(120));
    }
    same(&mut sides, &done)?;
    Ok(seen)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_cards() -> Result<()> {
    let mut all = BTreeMap::<String, usize>::new();
    let running: Vec<_> = [(17u64, ""), (18, "[General]\nUnlockModemOnDetection=false\n"), (19, "")].into_iter().map(|(seed, config)| thread::spawn(move || cards(seed, config, 80).with_context(|| format!("seed {seed}")))).collect();
    for one in running {
        for (what, count) in one.join().expect("test")? {
            *all.entry(what).or_default() += count;
        }
    }
    println!("240 steps, 0 differ: {all:#?}");
    Ok(())
}

/// Ours, with one connection that has these settings. The last is what NetworkManager gives as hints.
struct Own(Side, u32, Vec<String>);

impl Own {
    /// Asks like NetworkManager, and answers the window with `reply`. The answer, and what the window said.
    fn ask(&mut self, all: &dyn Fn() -> Settings, part: &str, flags: u32, reply: Option<Json>) -> Result<(String, Option<Json>)> {
        self.1 += 1;
        let place = ObjectPath::try_from(connection(1000 + self.1 as usize))?.to_owned();
        self.0.question("GetSecrets", (all(), place, part.to_owned(), self.2.clone(), flags), part);
        let (mut asked, mut lines) = (None, Vec::new());
        for _ in 0..300 {
            thread::sleep(Duration::from_millis(10));
            lines.extend(self.0.news()?);
            if let Some(ask) = lines.iter().find_map(|l| l.strip_prefix("asks ")).filter(|_| asked.is_none()) {
                asked = Some(serde_json::from_str(ask)?);
                say(&self.0.world, reply.as_ref().context("a window without a reason")?)?;
            }
            if let Some(answer) = lines.iter().find_map(|l| l.strip_prefix("answer to GetSecrets: ")) {
                // It may still save something.
                thread::sleep(Duration::from_millis(100));
                return Ok((answer.into(), asked));
            }
        }
        anyhow::bail!("no answer: {lines:?}")
    }

    fn call(&self, method: &str, all: Settings) -> Result<()> {
        let agent = self.0.agent.lock().expect("agent").name.clone();
        self.0.nm.bus.call_method(Some(&*agent), "/org/freedesktop/NetworkManager/SecretAgent", Some(AGENT), method, &(all, ObjectPath::try_from(connection(9))?))?;
        Ok(())
    }
}

fn says(texts: &[&str]) -> Option<Json> { Some(json!({"texts": texts, "kept": false})) }

/// What is different on purpose
#[test]
#[ignore = "needs KDE's wallet, which is made up"]
fn own_networks() -> Result<()> {
    let names = |kind: &str| ("connection".to_owned(), properties([("id", "Net".into()), ("uuid", "u-1".into()), ("type", kind.to_owned().into())]));
    let gsm = || Settings::from([names("gsm"), ("gsm".into(), properties([("password-flags", 1u32.into()), ("pin-flags", 1u32.into())]))]);
    let vpn = || {
        let data = HashMap::from([("password-flags", "1"), ("ipsec-psk-flags", "2"), ("machine-auth-type", "psk")]);
        Settings::from([names("vpn"), ("vpn".into(), properties([("service-type", format!("{NM}.l2tp").into()), ("data", data.into())]))])
    };
    let mut own = Own(Side::new(OURS, "", 4, SPEED, &[])?, 0, Vec::new());
    let entry = |own: &Own, part: &str| own.0.saved().get(&format!("Network Management/{{u-1}};{part}")).cloned();

    // A password and a PIN, one after the other. Both stay, although others may use this network, too.
    let (answer, asked) = own.ask(&gsm, "gsm", 1, says(&["secret"]))?;
    ensure!(answer == "gsm: {password: \"secret\"}" && asked.is_some_and(|a| a["fields"][0]["label"] == "Passwort:"), "{answer}");
    let (answer, asked) = own.ask(&gsm, "gsm", 1, says(&["0123"]))?;
    ensure!(answer == "gsm: {pin: \"0123\"}" && asked.is_some_and(|a| a["fields"][0]["label"] == "PIN:"), "{answer}");
    ensure!(entry(&own, "gsm") == Some(json!({"password": "secret", "pin": "0123"})), "{:?}", own.0.saved());
    let (answer, asked) = own.ask(&gsm, "gsm", 1, None)?;
    ensure!(answer == "gsm: {password: \"secret\", pin: \"0123\"}" && asked.is_none(), "{answer}");

    // Of a VPN, only what the user wants to have saved. It's there the next time.
    let (answer, asked) = own.ask(&vpn, "vpn", 5, says(&["mine", "group"]))?;
    ensure!(answer.contains("\"ipsec-psk\": \"group\", \"password\": \"mine\"") && asked.is_some(), "{answer}");
    ensure!(entry(&own, "vpn") == Some(json!({"VpnSecrets": "password%SEP%mine"})), "{:?}", own.0.saved());
    let (_, asked) = own.ask(&vpn, "vpn", 5, says(&["", ""]))?;
    ensure!(asked.as_ref().is_some_and(|a| a["fields"][0]["text"] == "mine" && a["fields"][1]["text"] == ""), "{asked:?}");

    // Whoever forgets a network forgets all of it, and hears that it's done.
    let both = || Settings::from([names("802-11-wireless"), ("802-11-wireless".into(), Properties::new()), ("802-11-wireless-security".into(), properties([("psk", "one".into())])), ("802-1x".into(), properties([("password", "two".into())]))]);
    own.call("SaveSecrets", both())?;
    ensure!(entry(&own, "802-11-wireless-security").is_some() && entry(&own, "802-1x") == Some(json!({"password": "two"})), "{:?}", own.0.saved());
    own.call("DeleteSecrets", both())?;
    ensure!(entry(&own, "802-11-wireless-security").is_none() && entry(&own, "802-1x").is_none() && entry(&own, "gsm").is_some(), "{:?}", own.0.saved());

    // What an old version of KDE's has written
    let text = |t: &str| [&(t.len() as u32 * 2).to_be_bytes()[..], &t.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<_>>()].concat();
    own.0.wallet.0.lock().expect("wallet").pairs.insert("Network Management/{u-1};pppoe".into(), [&1u32.to_be_bytes()[..], &text("password"), &text("alt")].concat());
    let (answer, _) = own.ask(&|| Settings::from([names("pppoe"), ("pppoe".into(), Properties::new())]), "pppoe", 1, None)?;
    ensure!(answer == "pppoe: {password: \"alt\"}", "{answer}");

    // Without a wallet, the user is asked each time.
    own.0.wallet.refuse(true);
    let (answer, asked) = own.ask(&gsm, "gsm", 1, says(&["again"]))?;
    ensure!(answer == "gsm: {password: \"again\"}" && asked.is_some(), "{answer}");
    ensure!(own.call("SaveSecrets", both()).is_err(), "nothing is saved, but nobody says so");
    own.0.wallet.refuse(false);

    // Nobody else gets anything.
    let stranger = own.0.world.system.connect()?;
    let agent = own.0.agent.lock().expect("agent").name.clone();
    let reply = stranger.call_method(Some(&*agent), "/org/freedesktop/NetworkManager/SecretAgent", Some(AGENT), "GetSecrets", &(gsm(), ObjectPath::try_from("/a")?, "gsm", Vec::<String>::new(), 0u32));
    ensure!(matches!(&reply, Err(zbus::Error::MethodError(name, ..)) if name.ends_with(".NotAuthorized")), "{reply:?}");

    // A wrong PIN: the window tells why it is there again.
    own.0.modems.add(&modem(0), new_modem(0, 2))?;
    for (pin, start) in [("9999", "Das mobile"), ("0123", "Fehler beim Entsperren")] {
        let mut lines = Vec::new();
        for _ in 0..300 {
            thread::sleep(Duration::from_millis(10));
            lines.extend(own.0.news()?);
            if !lines.is_empty() && lines.iter().any(|l| l.starts_with("asks")) {
                break;
            }
        }
        let ask: Json = serde_json::from_str(lines.iter().find_map(|l| l.strip_prefix("asks ")).context("no window")?)?;
        ensure!(ask["text"].as_str().is_some_and(|t| t.starts_with(start)), "{ask}");
        say(&own.0.world, &says(&[pin]).context("words")?)?;
    }
    thread::sleep(Duration::from_millis(200));
    let lines = own.0.news()?;
    ensure!(lines.iter().any(|l| l.contains("[\"0123\"]")) && !lines.iter().any(|l| l.starts_with("asks")), "{lines:?}");

    // A connection that dials with a phone: what the provider says about it. Not all of them want a password.
    for (texts, gsm) in [(["internet", "", ""], "{apn: \"internet\"}"), (["a.b", "me", "secret"], "{apn: \"a.b\", password: \"secret\", username: \"me\"}")] {
        let (bus, panel) = (own.0.world.session.connect()?, "org.kde.plasmanetworkmanagement");
        let done = thread::spawn(move || bus.call_method(Some(panel), "/org/kde/plasmanetworkmanagement", Some(panel), "addBluetoothConnection", &("AA:BB:CC:DD:EE:FF", "dun", "Phone")).map(drop));
        let mut lines = Vec::new();
        until("the question about the provider", 3, || {
            lines.extend(own.0.news()?);
            Ok(lines.iter().any(|l| l.starts_with("asks")))
        })?;
        say(&own.0.world, &says(&texts).context("words")?)?;
        done.join().expect("thread")?;
        let lines = own.0.news()?;
        ensure!(lines.iter().any(|l| l.starts_with("new connection") && l.contains(&format!("gsm: {gsm}"))), "{lines:?}");
    }

    // First there is no internet, then there is a page to log in.
    let has = |own: &Own, event: &str| own.0.screen.0.lock().expect("screen").iter().any(|(_, t)| t.contains(event));
    own.0.nm.set(ROOT, NM, "Connectivity", 3u32)?;
    thread::sleep(A_WHILE);
    own.0.wake()?;
    thread::sleep(Duration::from_millis(100));
    ensure!(has(&own, "LimitedConnectivity"), "{:?}", own.0.news()?);
    own.0.nm.set(ROOT, NM, "Connectivity", 2u32)?;
    thread::sleep(Duration::from_millis(100));
    ensure!(has(&own, "\"CaptivePortal\"") && has(&own, "Anmelden") && !has(&own, "LimitedConnectivity"), "{:?}", own.0.news()?);

    // NetworkManager starts anew, and nobody has to sign up by hand.
    own.0.news()?;
    own.0.nm.bus.release_name(NM)?;
    thread::sleep(Duration::from_millis(100));
    own.0.nm.bus.request_name(NM)?;
    thread::sleep(Duration::from_millis(300));
    let lines = own.0.news()?;
    ensure!(lines.iter().any(|l| l.starts_with("agent")), "{lines:?}");
    let (answer, _) = own.ask(&gsm, "gsm", 1, None)?;
    ensure!(answer == "gsm: {password: \"secret\", pin: \"0123\"}", "{answer}");
    ensure!(own.0.world.running(), "{}", own.0.world.end());
    Ok(())
}

/// Waits for something that takes a moment.
fn until(what: &str, limit: u32, mut done: impl FnMut() -> Result<bool>) -> Result<()> {
    for _ in 0..limit * 100 {
        if done()? {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(10));
    }
    anyhow::bail!("{what} doesn't happen")
}

/// What NetworkManager wants to know now, and what the wallet does meanwhile
#[test]
#[ignore = "needs KDE's wallet, which is made up"]
fn own_passwords() -> Result<()> {
    let names = |kind: &str| ("connection".to_owned(), properties([("id", "Net".into()), ("uuid", "u-1".into()), ("type", kind.to_owned().into())]));
    let gsm = || Settings::from([names("gsm"), ("gsm".into(), properties([("password-flags", 1u32.into()), ("pin-flags", 1u32.into())]))]);
    let mut own = Own(Side::new(OURS, "", 4, 1, &[])?, 0, Vec::new());
    let entry = |own: &Own, part: &str| own.0.saved().get(&format!("Network Management/{{u-1}};{part}")).cloned();

    // The PIN first, and the password isn't in the way.
    own.2 = vec!["pin".into()];
    let (answer, asked) = own.ask(&gsm, "gsm", 1, says(&["0123"]))?;
    ensure!(answer == "gsm: {pin: \"0123\"}" && asked.is_some_and(|a| a["fields"][0]["label"] == "PIN:"), "{answer}");
    let (answer, _) = own.ask(&gsm, "gsm", 0, None)?;
    ensure!(answer == "gsm: {pin: \"0123\"}", "{answer}");
    own.2 = vec!["password".into()];
    let (answer, _) = own.ask(&gsm, "gsm", 1, says(&["secret"]))?;
    ensure!(answer == "gsm: {password: \"secret\", pin: \"0123\"}" || answer == "gsm: {password: \"secret\"}", "{answer}");
    own.2 = Vec::new();

    // Things that KDE's doesn't ask for
    let one = |part: &'static str, more: Properties| move || Settings::from([names("802-3-ethernet"), (part.into(), more.iter().map(|(k, v)| (k.clone(), v.try_clone().expect("value"))).collect())]);
    let (answer, asked) = own.ask(&one("macsec", properties([("mode", 0i32.into())])), "macsec", 1, says(&["0123456789abcdef0123456789abcdef"]))?;
    ensure!(answer == "macsec: {mka-cak: \"0123456789abcdef0123456789abcdef\"}" && asked.is_some(), "{answer}");
    let (answer, _) = own.ask(&one("802-1x", properties([("eap", vec!["md5".to_owned()].into())])), "802-1x", 1, says(&["five"]))?;
    ensure!(answer == "802-1x: {password: \"five\"}", "{answer}");
    own.call("DeleteSecrets", one("802-1x", Properties::new())())?;

    // Not all passwords are texts.
    let raw = one("802-1x", properties([("eap", vec!["peap".to_owned()].into()), ("password-raw-flags", 1u32.into()), ("password-raw", b"\xffX".to_vec().into())]));
    own.call("SaveSecrets", raw())?;
    let (answer, _) = own.ask(&one("802-1x", properties([("eap", vec!["peap".to_owned()].into())])), "802-1x", 1, None)?;
    ensure!(answer == "802-1x: {password-raw: [byte 0xff, byte 0x58]}", "{answer} {:?}", own.0.saved());

    // Nobody is disturbed for a question that must not disturb. The wallet stays closed.
    own.0.wallet.refuse(true);
    let opened = own.0.wallet.safe().opened;
    let (answer, _) = own.ask(&gsm, "gsm", 0, None)?;
    ensure!(answer.ends_with(".InternalError") && own.0.wallet.safe().opened == opened, "{answer}");
    own.0.wallet.refuse(false);
    own.2 = vec!["password".into()];
    let (answer, _) = own.ask(&gsm, "gsm", 0, None)?;
    ensure!(answer == "gsm: {password: \"secret\", pin: \"0123\"}", "{answer}");

    // One that breaks says so. What isn't there anyway is no problem.
    own.call("DeleteSecrets", Settings::from([names("pppoe"), ("pppoe".into(), Properties::new())]))?;
    own.0.wallet.safe().is_broken = true;
    ensure!(own.call("DeleteSecrets", gsm()).is_err() && own.call("SaveSecrets", raw()).is_err(), "nobody hears that it's broken");
    own.0.wallet.safe().is_broken = false;

    // Who types in a password and forgets the network has forgotten it, however slow the wallet is.
    own.call("DeleteSecrets", gsm())?;
    own.0.wallet.safe().pause = Duration::from_millis(300);
    let (answer, _) = own.ask(&gsm, "gsm", 3, says(&["late"]))?;
    ensure!(answer == "gsm: {password: \"late\"}", "{answer}");
    own.call("DeleteSecrets", gsm())?;
    thread::sleep(Duration::from_millis(700));
    ensure!(entry(&own, "gsm").is_none(), "{:?}", own.0.saved());

    // Whoever doesn't wait for the wallet doesn't leave anything open.
    own.0.wallet.refuse(true);
    own.0.wallet.refuse(false);
    for i in 0..5 {
        let place = ObjectPath::try_from(connection(2000 + i))?.to_owned();
        own.0.question("GetSecrets", (gsm(), place.clone(), "gsm", Vec::<String>::new(), 1u32), "gsm");
        thread::sleep(Duration::from_millis(30));
        own.0.question("CancelGetSecrets", (place, "gsm"), "gsm");
    }
    thread::sleep(Duration::from_secs(2));
    ensure!(own.0.wallet.safe().handles.len() == 1, "{:?}", own.0.wallet.safe().handles);
    ensure!(own.0.world.running(), "{}", own.0.world.end());
    Ok(())
}

/// Services that come late, go away, or are slow
#[test]
#[ignore = "needs KDE's wallet, which is made up"]
fn networks_in_trouble() -> Result<()> {
    let mut own = Side::new(OURS, "", 4, SPEED, &[])?;
    let shown = |event: &str| own.screen.0.lock().expect("screen").iter().filter(|(_, t)| t.contains(event)).count();
    let module = |what: &str| -> Result<bool> { Ok(own.bus.call_method(Some("org.kde.kded6"), "/kded", Some("org.kde.kded6"), what, &"networkmanagement")?.body().deserialize()?) };
    let agent = || own.agent.lock().expect("agent").name.clone();
    let names = DBusProxy::new(&own.nm.bus)?;

    // NetworkManager is there before it can take on somebody who asks.
    let anew = |refusals: u32| -> Result<()> {
        own.nm.bus.release_name(NM)?;
        *own.agent.lock().expect("agent") = Answerer { name: String::new(), refusals };
        thread::sleep(Duration::from_millis(100));
        Ok(own.nm.bus.request_name(NM)?)
    };
    anew(2)?;
    until("signing up after some time", 10, || Ok(!agent().is_empty()))?;
    let manager = format!("{ROOT}/AgentManager");
    own.nm.remove(&manager)?;
    anew(u32::MAX)?;
    thread::sleep(Duration::from_millis(500));
    ensure!(agent().is_empty(), "signed up nowhere");
    own.agent.lock().expect("agent").refusals = 0;
    own.nm.add(&manager, BTreeMap::from([(format!("{NM}.AgentManager"), Properties::new())]))?;
    until("signing up as soon as it's possible", 1, || Ok(!agent().is_empty()))?;

    // A module that is over has no connection any more, and leaves nothing behind.
    let files = || -> Result<usize> { Ok(fs::read_dir(format!("/proc/{}/fd", DBusProxy::new(&own.bus)?.get_connection_unix_process_id("org.kde.kded6".try_into()?)?))?.count()) };
    let mut before = 0;
    for round in 0..6 {
        let old = agent();
        ensure!(names.name_has_owner(old.as_str().try_into()?)?);
        ensure!(module("unloadModule")?);
        until("the end of its connection", 2, || Ok(!names.name_has_owner(old.as_str().try_into()?)?))?;
        own.agent.lock().expect("agent").name.clear();
        // The next one is there at once, and others can call it.
        ensure!(module("loadModule")?);
        let reply = own.bus.call_method(Some("org.kde.plasmanetworkmanagement"), "/org/kde/plasmanetworkmanagement", Some("org.kde.plasmanetworkmanagement"), "bluetoothConnectionExists", &("AA:BB:CC:DD:EE:FF", "nap"));
        ensure!(reply.is_ok(), "round {round}: {reply:?}");
        until("the next one", 2, || Ok(!agent().is_empty()))?;
        if round == 1 {
            before = files()?;
        }
    }
    ensure!(files()? <= before + 1, "{before} files were open, and now {}", files()?);

    // The page to log in stays, whatever starts anew.
    own.nm.set(ROOT, NM, "Connectivity", 2u32)?;
    until("the page to log in", 2, || Ok(shown("\"CaptivePortal\"") == 1))?;
    own.nm.bus.release_name(NM)?;
    until("its end", 2, || Ok(shown("\"CaptivePortal\"") == 0))?;
    own.nm.bus.request_name(NM)?;
    until("it again", 2, || Ok(shown("\"CaptivePortal\"") == 1))?;
    own.panel.release_name("org.freedesktop.Notifications")?;
    own.screen.0.lock().expect("screen").clear();
    thread::sleep(Duration::from_millis(100));
    own.panel.request_name("org.freedesktop.Notifications")?;
    until("it in the new panel", 2, || Ok(shown("\"CaptivePortal\"") == 1))?;
    own.nm.set(ROOT, NM, "Connectivity", 4u32)?;
    until("its end in the new panel", 2, || Ok(shown("\"CaptivePortal\"") == 0))?;

    // The panel is slow, and tells everybody a lot. That doesn't hold up anything else.
    *own.screen.2.lock().expect("pause") = Duration::from_secs(1);
    own.nm.set(ROOT, NM, "Connectivity", 2u32)?;
    thread::sleep(Duration::from_millis(100));
    for i in 0..300u32 {
        own.panel.emit_signal(None::<&str>, MESSAGES, "org.freedesktop.Notifications", "ActionInvoked", &(i, "1"))?;
    }
    let start = std::time::Instant::now();
    own.wake()?;
    ensure!(start.elapsed() < Duration::from_millis(500) && shown("\"CaptivePortal\"") == 0, "{:?}", start.elapsed());
    until("the message of the slow panel", 3, || Ok(shown("\"CaptivePortal\"") == 1))?;
    ensure!(!own.news()?.iter().any(|l| l.starts_with("starts")), "that was about other messages");
    *own.screen.2.lock().expect("pause") = Duration::ZERO;

    // A card that comes after its modem
    let mut late = new_modem(1, 2);
    late.get_mut(MODEM).context("no modem")?.insert("Sim".into(), path("/"));
    own.modems.add(&modem(1), late)?;
    thread::sleep(Duration::from_millis(200));
    ensure!(!own.news()?.iter().any(|l| l.starts_with("asks")), "nobody has a card");
    own.modems.set(&modem(1), MODEM, "Sim", path("/org/freedesktop/ModemManager1/SIM/1"))?;
    let mut lines = Vec::new();
    until("the question about the card", 3, || {
        lines.extend(own.news()?);
        Ok(lines.iter().any(|l| l.starts_with("asks")))
    })?;
    ensure!(own.world.running(), "{}", own.world.end());
    Ok(())
}
