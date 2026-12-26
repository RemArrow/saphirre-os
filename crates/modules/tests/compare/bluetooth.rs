// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bluetooth without any: adapters, devices, their questions, files and the user are made up. The switch for the radio is
//! a pipe, in which each program hears what it says itself.
use super::disks::{OURS, asked, say};
use super::questions::{MESSAGES, Panel, answer};
use super::{Log, PROGRAMS, begin_with, settled, world_with};
use anyhow::{Context, Result, ensure};
use saphirre_kde::config::Config;
use saphirre_kde::testing::pretend::{Objects, Pretend, Properties, properties};
use saphirre_kde::testing::{Random, World, windows};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex, Once};
use std::thread;
use std::time::Duration;
use zbus::blocking::{Connection, connection};
use zbus::message::Message;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};
use zbus::interface;

const ONLY: [&str; 2] = ["statusnotifierwatcher", "bluedevil"];
const APART: &str = "/usr/bin/unshare --mount /tmp/radio";
const DAEMON: &str = "org.kde.kded6";
const MODULE: &str = "/modules/bluedevil";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const TRANSFER: &str = "org.bluez.obex.Transfer1";
const FILES: &str = "00001106-0000-1000-8000-00805f9b34fb";
const NOKIA: &str = "00005005-0000-1000-8000-0002ee000001";
const PLACES: &str = "home/.local/share/user-places.xbel";

/// Address, name, class, icon, what it can do
const DEVICES: [(&str, &str, u32, &str, &[&str]); 4] = [
    ("11:22:33:44:55:01", "Phone & <Co>", 0x5a_020c, "phone", &["0000110a-0000-1000-8000-00805f9b34fb", FILES]),
    ("11:22:33:44:55:02", "Kopfhörer", 0x24_0418, "audio-card", &["0000110b-0000-1000-8000-00805f9b34fb"]),
    ("11:22:33:44:55:03", "Old \"Nokia\"", 0, "", &[FILES, NOKIA]),
    ("11:22:33:44:55:04", "Mouse", 0x2580, "input-mouse", &[]),
];

fn adapter(number: usize) -> String { format!("/org/bluez/hci{number}") }

fn device(number: usize, on: usize) -> String { format!("{}/dev_{}", adapter(on), DEVICES[number].0.replace(':', "_")) }

fn new_adapter(number: usize, powered: bool) -> BTreeMap<String, Properties> {
    BTreeMap::from([(ADAPTER.into(), properties([("Address", format!("AA:BB:CC:DD:EE:0{number}").into()), ("Name", "computer".into()), ("Alias", "computer".into()), ("Class", 0u32.into()), ("Powered", powered.into()), ("Discovering", false.into())]))])
}

fn new_device(number: usize, on: usize, connected: bool) -> BTreeMap<String, Properties> {
    let (address, name, class, icon, services) = DEVICES[number];
    let services: Vec<_> = services.iter().map(|s| (*s).to_owned()).collect();
    let mut all = properties([
        ("Address", address.into()), ("Name", format!("{name}!").into()), ("Alias", name.into()), ("Connected", connected.into()), ("Trusted", (number == 1).into()), ("Paired", true.into()),
        ("UUIDs", services.into()), ("Adapter", ObjectPath::try_from(adapter(on)).expect("path").into()),
    ]);
    if class > 0 {
        all.insert("Class".into(), class.into());
    }
    if !icon.is_empty() {
        all.insert("Icon".into(), icon.into());
    }
    BTreeMap::from([(DEVICE.into(), all)])
}

/// What our panel shows about files that are on their way
#[derive(Clone, Default)]
struct Jobs {
    /// The folder of its world, which is not the same for both
    home: String,
    views: Arc<Mutex<BTreeMap<u32, BTreeMap<String, String>>>>,
    log: Log,
}

struct JobServer(Jobs);
/// KDE's programs ask whether they have to show it themselves.
struct Shows;
struct JobView(Jobs, u32);

impl Jobs {
    fn update(&self, id: u32, state: HashMap<String, OwnedValue>) {
        let shown = state.into_iter().filter(|(k, _)| !["immediate", "speed", "elapsedTime"].contains(&&**k)).map(|(k, v)| (k, format!("{:?}", *v).replace("file://", "").replace(&self.home, "")));
        self.views.lock().expect("views").entry(id).or_default().extend(shown);
    }
}

#[interface(name = "org.kde.kuiserver")]
impl Shows {
    #[zbus(name = "requiresJobTracker")]
    fn requires_job_tracker(&self) -> bool { false }
}

#[interface(name = "org.kde.JobViewServerV2")]
impl JobServer {
    #[zbus(name = "requestView")]
    async fn request_view(&self, program: &str, abilities: i32, hints: HashMap<String, OwnedValue>, #[zbus(object_server)] server: &zbus::ObjectServer) -> OwnedObjectPath {
        let id = self.0.views.lock().expect("views").len() as u32 + 1;
        self.0.log.lock().expect("log").push(format!("job {program} {abilities} {:?}", hints.get("immediate").map(|v| (**v).to_string())));
        self.0.update(id, hints);
        let path = format!("/view/{id}");
        server.at(&*path, JobView(self.0.clone(), id)).await.expect("view");
        OwnedObjectPath::try_from(path).expect("path")
    }
}

#[interface(name = "org.kde.JobViewV3")]
impl JobView {
    #[zbus(name = "update")]
    fn update(&self, state: HashMap<String, OwnedValue>) { self.0.update(self.1, state); }

    #[zbus(name = "terminate")]
    fn terminate(&self, error: u32, text: &str, _hints: HashMap<String, OwnedValue>) {
        // The number for "that went wrong" is not always the same.
        let all = self.0.views.lock().expect("views").get(&self.1).cloned();
        self.0.log.lock().expect("log").push(format!("job over: {} {text:?} {all:?}", error.min(100)));
    }

    #[zbus(signal, name = "cancelRequested")]
    async fn cancel_requested(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

struct Side {
    world: World,
    bluez: Pretend,
    login: Connection,
    obex: Pretend,
    bus: Connection,
    panel: Connection,
    messages: Log,
    calls: Log,
    jobs: Jobs,
    radio: File,
    /// Messages on the screen
    open: Vec<(String, u32)>,
    /// How many questions we know already
    asked: usize,
}

/// Writes down what a program wants, and answers.
fn helper(bus: &Arc<Mutex<Option<Connection>>>, log: &Log, message: &Message) -> bool {
    let (header, body) = (message.header(), message.body());
    let member = header.member().map(|m| m.to_string()).unwrap_or_default();
    let path = header.path().map(|p| p.to_string()).unwrap_or_default();
    let what = match &*member {
        "RegisterAgent" if body.signature().to_string() == "(os)" => format!("{:?}", body.deserialize::<(ObjectPath, String)>().map(|(p, c)| (p.to_string(), c)).ok()),
        "RegisterAgent" | "RequestDefaultAgent" => format!("{:?}", body.deserialize::<ObjectPath>().map(|p| p.to_string()).ok()),
        "StartDiscovery" | "StopDiscovery" | "Connect" | "Cancel" => String::new(),
        "CreateSession" => format!("{:?}", body.deserialize::<(String, HashMap<String, OwnedValue>)>().map(|(a, o)| (a, o.values().map(|v| (**v).to_string()).collect::<Vec<_>>())).ok()),
        "Set" => format!("{:?}", body.deserialize::<(String, String, OwnedValue)>().map(|(_, k, v)| (k, (*v).to_string())).ok()),
        _ => return false,
    };
    log.lock().expect("log").push(format!("{path} {member} {what}"));
    // It has to be there before anybody can ask.
    let bus = bus.lock().expect("bus").clone();
    let Some(bus) = bus else { return false };
    let done = match &*member {
        "CreateSession" if what.contains("55:04") => bus.reply_error(&header, "org.bluez.obex.Error.Failed", &"no"),
        "CreateSession" => {
            thread::sleep(Duration::from_millis(30));
            bus.reply(&header, &ObjectPath::try_from("/org/bluez/obex/client/session7").expect("path"))
        }
        "Cancel" if path.contains("bad") => bus.reply_error(&header, "org.bluez.obex.Error.Failed", &"no"),
        _ => bus.reply(&header, &()),
    };
    done.is_ok()
}

fn pretend(bus: &saphirre_kde::testing::Bus, service: &str, log: &Log, objects: Objects) -> Result<Pretend> {
    let (own, calls) = (Arc::new(Mutex::new(None)), log.clone());
    let (inside, all) = (own.clone(), Pretend::with(bus, service, "/", &[], objects, move |m| helper(&own, &calls, m))?);
    *inside.lock().expect("bus") = Some(all.bus.clone());
    Ok(all)
}

const EMPTY: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xbel>\n<xbel xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\">\n <info>\n  <metadata owner=\"http://www.kde.org\">\n   <kde_places_version>4</kde_places_version>\n  </metadata>\n </info>\n <bookmark href=\"file:///tmp\">\n  <title>Temp</title>\n </bookmark>\n</xbel>\n";

fn side(program: &str, start: &Objects, settings: &str, off: bool) -> Result<Side> {
    static ONCE: Once = Once::new();
    windows("modules")?;
    ONCE.call_once(|| {
        fs::write("/tmp/radio", "#!/bin/sh\nmount --bind \"$HOME/radio\" /dev/rfkill && exec \"$@\"\n").expect("script");
        fs::set_permissions("/tmp/radio", fs::Permissions::from_mode(0o755)).expect("script");
    });
    let mut world = world_with(program, &ONLY)?;
    let library = if program == PROGRAMS[0] { "/tmp/clock.so:/tmp/ask.so" } else { "/tmp/clock.so" };
    world.variables.push(("LD_PRELOAD".into(), library.into()));
    let pipe = world.folder.join("home/radio");
    ensure!(std::process::Command::new("mkfifo").arg(&pipe).status()?.success(), "no pipe");
    let mut radio = File::options().read(true).write(true).open(&pipe)?;
    radio.write_all(&[3, 0, 0, 0, 2, 0, off.into(), 0])?;
    fs::create_dir_all(world.folder.join("home/.local/share"))?;
    fs::create_dir_all(world.folder.join("home/.cache/obexd"))?;
    fs::create_dir_all(world.folder.join("home/Downloads"))?;
    world.write(PLACES, EMPTY)?;
    world.write("config/bluedevilglobalrc", settings)?;
    let (messages, calls, jobs) = (Log::default(), Log::default(), Jobs { home: world.folder.to_string_lossy().into(), ..Jobs::default() });
    let objects = |all: &Objects| -> Result<Objects> {
        all.iter().map(|(p, o)| Ok((p.clone(), o.iter().map(|(i, k)| Ok((i.clone(), k.iter().map(|(k, v)| Ok((k.clone(), v.try_clone()?))).collect::<Result<_>>()?))).collect::<Result<_>>()?))).collect()
    };
    let none = || Properties::new();
    let mut all = objects(start)?;
    all.insert("/org/bluez".into(), BTreeMap::from([("org.bluez.AgentManager1".into(), none()), ("org.bluez.ProfileManager1".into(), none())]));
    let bluez = pretend(&world.system, "org.bluez", &calls, all)?;
    let login = world.system.connect()?;
    // It knows nothing, but says so.
    login.object_server();
    login.request_name("org.freedesktop.login1")?;
    let session = properties([("Source", "AA:BB:CC:DD:EE:00".into()), ("Destination", DEVICES[0].0.into())]);
    let mut all = Objects::from([("/org/bluez/obex".into(), BTreeMap::from([("org.bluez.obex.Client1".into(), none()), ("org.bluez.obex.AgentManager1".into(), none())]))]);
    all.insert("/org/bluez/obex/server/session0".into(), BTreeMap::from([("org.bluez.obex.Session1".into(), session)]));
    for (i, device) in DEVICES.iter().enumerate().skip(1) {
        let session = properties([("Source", format!("AA:BB:CC:DD:EE:0{}", if i == 3 { 9 } else { 0 }).into()), ("Destination", device.0.into())]);
        all.insert(format!("/org/bluez/obex/server/session{i}"), BTreeMap::from([("org.bluez.obex.Session1".into(), session)]));
    }
    all.insert("/org/bluez/obex/client/session7".into(), BTreeMap::from([("org.bluez.obex.Session1".into(), properties([("Destination", "x".into())]))]));
    let obex = pretend(&world.session, "org.bluez.obex", &calls, all)?;
    let panel = connection::Builder::address(&*world.session.address)?.name("org.freedesktop.Notifications")?.name("org.kde.JobViewServer")?.name("org.kde.kuiserver")?.serve_at(MESSAGES, Panel { log: messages.clone(), next: 0 })?.serve_at("/JobViewServer", JobServer(jobs.clone()))?.serve_at("/JobViewServer", Shows)?.build()?;
    let bus = begin_with(&mut world, &format!("{APART} {program}"), &ONLY)?;
    Ok(Side { world, bluez, login, obex, bus, panel, messages, calls, jobs, radio, open: Vec::new(), asked: 0 })
}

impl Side {
    fn news(&mut self) -> Result<Vec<String>> {
        let mut all: Vec<_> = self.calls.lock().expect("log").drain(..).collect();
        all.append(&mut self.jobs.log.lock().expect("log"));
        for line in self.messages.lock().expect("log").drain(..) {
            if let Some(id) = line.strip_prefix("close ") {
                let id: u32 = id.parse()?;
                if let Some(at) = self.open.iter().position(|(_, i)| *i == id) {
                    all.push(format!("closes {}", self.open.remove(at).0));
                }
            } else {
                let (id, text) = line.split_once(": ").context("no number")?;
                self.open.push((text.into(), id.parse()?));
                all.push(text.into());
            }
        }
        for one in asked(&self.world, &mut self.asked)? {
            all.push(format!("asks {} {} {}", one["title"], one["text"], one["fields"]));
        }
        all.sort();
        self.open.sort();
        Ok(all)
    }

    /// What everybody can see
    fn state(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        let ask = |interface, method, body: &str| -> Result<String> {
            let place = (Some(DAEMON), MODULE, Some(interface));
            let reply = if body.is_empty() { self.bus.call_method(place.0, place.1, place.2, method, &()) } else { self.bus.call_method(place.0, place.1, place.2, method, &body) };
            let reply = reply?.body();
            Ok(match reply.signature().to_string().as_str() {
                "b" => reply.deserialize::<bool>()?.to_string(),
                "s" => reply.deserialize::<String>()?,
                "a{ss}" => format!("{:?}", reply.deserialize::<BTreeMap<String, String>>()?),
                _ => format!("{:?}", reply.deserialize::<BTreeMap<String, BTreeMap<String, String>>>()?),
            })
        };
        out.push(ask("org.kde.BlueDevil", "isOnline", "")?);
        out.push(ask("org.kde.BlueDevil", "allDevices", "")?);
        for (address, ..) in DEVICES {
            out.push(ask("org.kde.BlueDevil", "device", address)?);
            out.push(ask("org.kde.BlueDevil.ObexFtp", "preferredTarget", address)?);
        }
        out.push(ask("org.kde.BlueDevil.ObexFtp", "isOnline", "")?);
        let places = self.world.read(PLACES).context("no places")?.replace("&gt;", ">").replace("&quot;", "\"").replace("\"Nokia\"", "Nokia");
        // KDE's library also puts in usual places, whatever this is about.
        for part in places.split("<bookmark href=\"").skip(1).filter(|p| p.starts_with("obexftp")) {
            let inside = |start: &str, end: char| part.split_once(start).map(|(_, r)| r.split(end).next().unwrap_or_default().to_owned());
            out.push(format!("{:?} {:?} {:?}", part.split('"').next(), inside("<title>", '<'), inside("icon name=\"", '"')));
        }
        let mut files: Vec<_> = fs::read_dir(self.world.folder.join("home/Downloads"))?.map(|f| Ok(format!("{:?} {:?}", f.as_ref().map(|f| f.file_name()).ok(), fs::read_to_string(f?.path())?))).collect::<Result<_>>()?;
        files.sort();
        out.append(&mut files);
        Ok(out)
    }

    fn saved(&self) -> Vec<String> {
        let config = Config::at("bluedevilglobalrc", self.world.folder.join("config"), Vec::new(), false);
        let mut all: Vec<_> = config.groups().iter().flat_map(|g| config.keys(g).into_iter().map(|k| {
            // KDE's puts devices in any order.
            let mut parts: Vec<_> = config.text(g, &k).unwrap_or_default().split(',').map(str::to_owned).collect();
            parts.sort();
            format!("{g} {k}={parts:?}")
        }).collect::<Vec<_>>()).collect();
        // KDE's also writes down that nothing is connected.
        all.retain(|l| !l.ends_with("=[\"\"]"));
        all.sort();
        all
    }

    /// Asks the program like bluez or obexd would. The answer comes into the log.
    fn question(&self, by: &Connection, path: &str, interface: &str, method: &str, body: impl serde::Serialize + zbus::zvariant::DynamicType + Send + 'static) {
        let (by, log) = (by.clone(), self.calls.clone());
        let (path, interface, method) = (path.to_owned(), interface.to_owned(), method.to_owned());
        let owner = if interface.contains("obex") { DAEMON.to_owned() } else { self.owner() };
        thread::spawn(move || {
            let reply = by.call_method(Some(&*owner), &*path, Some(&*interface), &*method, &body);
            let text = match reply {
                Ok(r) if r.body().signature().to_string() == "s" => format!("{:?}", r.body().deserialize::<String>().map(|s| s.rsplit('/').next().unwrap_or_default().to_owned())),
                Ok(r) => format!("{:?}", r.body().deserialize::<u32>().ok()),
                Err(zbus::Error::MethodError(name, text, _)) => format!("{name} {text:?}"),
                Err(e) => format!("{e:?}"),
            };
            log.lock().expect("log").push(format!("answer to {method}: {text}"));
        });
    }

    /// Its name on the bus of the system. Only one is there that offers this.
    fn owner(&self) -> String {
        let daemon = zbus::blocking::fdo::DBusProxy::new(&self.bluez.bus).expect("bus");
        let names = daemon.list_names().expect("names");
        let has = |n: &str| self.bluez.bus.call_method(Some(n), "/modules/bluedevil/Agent", Some("org.freedesktop.DBus.Introspectable"), "Introspect", &()).is_ok_and(|r| r.body().deserialize::<String>().is_ok_and(|x| x.contains("org.bluez.Agent1")));
        names.iter().map(|n| n.to_string()).filter(|n| n.starts_with(':') && Some(n) != self.bluez.bus.unique_name().map(|u| u.to_string()).as_ref()).find(|n| has(n)).unwrap_or_default()
    }
}

/// Files that are on their way: number, name, whether it has been accepted
type Way = (usize, String, u64);

/// What happens with these settings, and how it ends
fn story(seed: u64, settings: &str, off: bool, steps: usize) -> Result<BTreeMap<String, usize>> {
    let mut r = Random(seed);
    let mut start = Objects::from([(adapter(0), new_adapter(0, r.below(2) == 0))]);
    for i in 0..2 {
        start.insert(device(i, 0), new_device(i, 0, r.below(2) == 0));
    }
    let mut sides = [side(PROGRAMS[0], &start, settings, off)?, side(OURS, &start, settings, off)?];
    let mut shown = BTreeMap::<String, usize>::new();
    let (mut there, mut ways, mut done) = (vec![(0, 0), (1, 0)], Vec::<Way>::new(), vec!["start".to_owned()]);
    let (mut second, mut asking, mut files) = (false, false, 0);
    // The first second is for adapters that have just come.
    thread::sleep(Duration::from_millis(1300));
    for step in 0..=steps {
        if step > 0 {
            let which = r.below(there.len() as u64) as usize;
            let what = match r.below(16) {
                0 => {
                    let (number, new) = if there.len() < 4 { (there.len(), true) } else { (3, false) };
                    for side in &sides {
                        if new { side.bluez.add(&device(number, 0), new_device(number, 0, step % 2 == 0))? } else { side.bluez.remove(&device(number, 0))? }
                    }
                    if new { there.push((number, 0)) } else { there.pop().map_or((), drop) }
                    format!("device {number} {new}")
                }
                1..=3 => {
                    let (number, on) = there[which];
                    let is_connected = r.below(2) == 0;
                    for side in &sides {
                        side.bluez.set(&device(number, on), DEVICE, "Connected", is_connected)?;
                    }
                    format!("device {number} connected {is_connected}")
                }
                4 => {
                    let on = r.below(3) > 0;
                    for side in &sides {
                        side.bluez.set(&adapter(0), ADAPTER, "Powered", on)?;
                    }
                    format!("power {on}")
                }
                5 => {
                    second = !second;
                    for side in &sides {
                        if second { side.bluez.add(&adapter(1), new_adapter(1, false))? } else { side.bluez.remove(&adapter(1))? }
                    }
                    // They wait before they do something.
                    thread::sleep(Duration::from_millis(1100));
                    format!("second adapter {second}")
                }
                6 => {
                    let off = r.below(3) == 0;
                    for side in &mut sides {
                        side.radio.write_all(&[3, 0, 0, 0, 2, 2, 0, off.into()])?;
                    }
                    format!("radio off {off}")
                }
                7 => {
                    let (sleeps, is_true) = (r.below(2) == 0, r.below(4) > 0);
                    for side in &sides {
                        // Not everybody who says so knows.
                        let by = if is_true { &side.login } else { &side.bluez.bus };
                        by.emit_signal(None::<&str>, "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "PrepareForSleep", &sleeps)?;
                    }
                    format!("sleep {sleeps}, {is_true}")
                }
                8 | 9 if !asking && sides[0].open.is_empty() => {
                    asking = true;
                    let (path, kind) = (device(there[which].0, 0), r.below(6));
                    for side in &sides {
                        let ask = |method: &str| side.question(&side.bluez.bus, "/modules/bluedevil/Agent", "org.bluez.Agent1", method, ObjectPath::try_from(path.clone()).expect("path"));
                        match kind {
                            0 => ask("RequestPinCode"),
                            1 => ask("RequestPasskey"),
                            2 => ask("RequestAuthorization"),
                            3 => side.question(&side.bluez.bus, "/modules/bluedevil/Agent", "org.bluez.Agent1", "AuthorizeService", (ObjectPath::try_from(path.clone())?, "0000110a")),
                            4 => side.question(&side.bluez.bus, "/modules/bluedevil/Agent", "org.bluez.Agent1", "RequestConfirmation", (ObjectPath::try_from(path.clone())?, 1234u32)),
                            _ => side.question(&side.bluez.bus, "/modules/bluedevil/Agent", "org.bluez.Agent1", "RequestAuthorization", ObjectPath::try_from("/org/bluez/nobody")?),
                        }
                    }
                    format!("question {kind} from {path}")
                }
                // Nothing above 4 GB, where KDE's library counts wrong, and no names with parts of HTML, which KDE shows as such.
                10 if ways.is_empty() && sides[0].open.is_empty() => {
                    let from = r.below(4) as usize;
                    files += 1;
                    let (name, size) = (r.one(&["photo.jpg", "Grüße, Co.txt", "a.tar.gz"]).to_owned() + &files.to_string(), r.one(&[0u64, 1000, 1 << 31]));
                    let path = format!("/org/bluez/obex/server/session{from}/transfer{files}");
                    let accept = r.below(3).to_string();
                    for side in &sides {
                        side.world.write("config/bluedevilreceiverrc", &format!("[General]\nautoAccept={accept}\n"))?;
                        side.obex.add(&path, BTreeMap::from([(TRANSFER.into(), properties([("Status", "queued".into()), ("Name", name.clone().into()), ("Size", size.into()), ("Transferred", 0u64.into()), ("Filename", "".into())]))]))?;
                        side.question(&side.obex.bus, "/modules/bluedevil/ObexAgent", "org.bluez.obex.Agent1", "AuthorizePush", ObjectPath::try_from(path.clone())?);
                    }
                    ways.push((from, name.clone(), size));
                    format!("file {name:?} {size} from {from}, accepted {accept}")
                }
                11 => {
                    let time = r.one(&[0u32, 150]);
                    let place = (Some(DAEMON), MODULE, Some("org.kde.BlueDevil"));
                    for side in &sides {
                        if time == 0 && step % 2 == 0 {
                            side.bus.call_method(place.0, place.1, place.2, "stopDiscovering", &())?;
                        } else {
                            side.bus.call_method(place.0, place.1, place.2, "startDiscovering", &time)?;
                        }
                    }
                    format!("look for devices {time}")
                }
                12 => {
                    let address = r.one(&DEVICES).0;
                    for side in &sides {
                        side.question(&side.bus, MODULE, "org.kde.BlueDevil.ObexFtp", "session", (address, "ftp"));
                        side.question(&side.bus, MODULE, "org.kde.BlueDevil.ObexFtp", "session", (address, "ftp"));
                        side.question(&side.bus, MODULE, "org.kde.BlueDevil.ObexFtp", "cancelTransfer", r.one(&["/a/bad", "/a/good"]));
                    }
                    format!("session {address}")
                }
                _ => continue,
            };
            done.push(what);
        }
        thread::sleep(Duration::from_millis(250));
        let mut all = [Vec::new(), Vec::new()];
        // Then somebody answers everything that is open.
        for _ in 0..4 {
            settled(|| {
                thread::sleep(Duration::from_millis(15));
                for (side, all) in sides.iter_mut().zip(&mut all) {
                    all.extend(side.news()?);
                }
                Ok((all.clone(), all[0] == all[1]))
            }, None)?;
            let asks = all[1].iter().filter(|l| l.starts_with("asks")).count() > all[1].iter().filter(|l| l.contains("answer to RequestP")).count();
            if asks && asking {
                let reply = r.one(&["1234", "", "007", "x y"]);
                let reply = if reply.is_empty() { json!({}) } else { json!({"texts": [reply], "kept": false}) };
                for side in &sides {
                    say(&side.world, &reply)?;
                }
                done.push(format!("says {reply}"));
                thread::sleep(Duration::from_millis(100));
                continue;
            }
            if sides[0].open.is_empty() || sides[1].open.is_empty() {
                break;
            }
            let text = sides[0].open[0].0.clone();
            let button = match r.below(8) {
                0 => None,
                n if n < 3 && text.contains("\"2\"") => Some("2"),
                n if n < 4 && text.contains("\"3\"") => Some("3"),
                _ => Some("1"),
            };
            done.push(format!("{button:?} on {text}"));
            for side in &mut sides {
                let (_, id) = side.open.remove(0);
                answer(&side.panel, id, button)?;
            }
            thread::sleep(Duration::from_millis(100));
        }
        asking = false;
        // A file that somebody wants comes, or doesn't.
        if let Some((from, name, size)) = ways.pop() {
            let path = format!("/org/bluez/obex/server/session{from}/transfer{files}");
            if all[1].iter().any(|l| l.starts_with("answer to AuthorizePush: Ok")) {
                let how = r.below(4);
                done.push(format!("the file comes, {how}"));
                for side in &sides {
                    // Ours has a folder for each of them.
                    let place = side.world.folder.join("home/.cache/obexd");
                    let own = fs::read_dir(&place)?.flatten().map(|f| f.path()).find(|p| p.is_dir());
                    fs::write(own.unwrap_or(place).join(&name), "content")?;
                    side.obex.set(&path, TRANSFER, "Status", "active")?;
                    thread::sleep(Duration::from_millis(30));
                    side.obex.set(&path, TRANSFER, "Transferred", size / 3)?;
                    thread::sleep(Duration::from_millis(30));
                    match how {
                        0 => side.obex.set(&path, TRANSFER, "Status", "error")?,
                        1 => {
                            let id = side.jobs.views.lock().expect("views").len();
                            let emitter = SignalEmitter::new(side.panel.inner(), format!("/view/{id}"))?;
                            zbus::block_on(JobView::cancel_requested(&emitter))?;
                        }
                        _ => {
                            side.obex.set(&path, TRANSFER, "Transferred", size)?;
                            side.obex.set(&path, TRANSFER, "Status", "complete")?;
                        }
                    }
                }
                // KDE's waits half a second before it says that something went wrong.
                thread::sleep(Duration::from_millis(700));
            }
            for side in &sides {
                side.obex.remove(&path)?;
                // Another file within two seconds would be welcome without a question. KDE's looks at this clock, ours
                // at one that nobody can set.
                side.world.set_clock(1_800_000_000 + 10 * (step as i64 + 1))?;
            }
            thread::sleep(Duration::from_millis(2100));
        }
        for (side, all) in sides.iter_mut().zip(&mut all) {
            all.extend(side.news()?);
            all.sort();
        }
        let states = sides.each_ref().map(|s| s.state().with_context(|| s.world.read("log").unwrap_or_default()));
        let [theirs, ours] = states;
        let states = [theirs?, ours?];
        let saved = [sides[0].saved(), sides[1].saved()];
        let [theirs, ours] = &all;
        ensure!(theirs == ours && states[0] == states[1] && saved[0] == saved[1], "seed {seed}: {done:#?}\nKDE's: {theirs:#?} {:#?} {:#?}\nours: {ours:#?} {:#?} {:#?}\n{}", states[0], saved[0], states[1], saved[1], sides[1].world.read("log").unwrap_or_default());
        for line in ours {
            let kind = if line.starts_with('"') { "message" } else { line.split(':').next().unwrap_or_default().rsplit(' ').next().unwrap_or_default() };
            *shown.entry(kind.into()).or_default() += 1;
        }
    }
    // The end of the session
    for side in &mut sides {
        ensure!(side.world.quit()?, "it doesn't end");
    }
    let saved = [sides[0].saved(), sides[1].saved()];
    ensure!(saved[0] == saved[1], "seed {seed}: {done:#?}\nin the end\nKDE's: {:#?}\nours: {:#?}", saved[0], saved[1]);
    Ok(shown)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_bluetooth() -> Result<()> {
    let steps = std::env::var("STEPS").ok().and_then(|s| s.parse().ok()).unwrap_or(40_usize);
    let saved = "[Adapters]\nAA:BB:CC:DD:EE:00_powered=true\nAA:BB:CC:DD:EE:01_powered=false\n\n[Devices]\nconnectedDevices=11:22:33:44:55:02,11:22:33:44:55:09\n";
    let cases = [(1, "", false), (2, saved, true), (3, "[General]\nbluetoothBlocked=true\n", false)];
    let results: Vec<_> = thread::scope(|s| cases.map(|(seed, settings, off)| s.spawn(move || story(seed, settings, off, steps))).map(|t| t.join().expect("story")).into_iter().collect());
    let mut all = BTreeMap::<String, usize>::new();
    for result in results {
        for (kind, count) in result? {
            *all.entry(kind).or_default() += count;
        }
    }
    println!("{} steps, 0 differ: {all:?}", steps * cases.len());
    Ok(())
}

#[test]
#[ignore = "needs the finished system"]
fn again_discovery() -> Result<()> {
    let side = side(OURS, &Objects::from([(adapter(0), new_adapter(0, false)), (adapter(1), new_adapter(1, true))]), "", false)?;
    thread::sleep(Duration::from_millis(700));
    side.bus.call_method(Some(DAEMON), MODULE, Some("org.kde.BlueDevil"), "startDiscovering", &600u32)?;
    side.bluez.set(&adapter(1), ADAPTER, "Discovering", true)?;
    side.bluez.set(&adapter(0), ADAPTER, "Powered", true)?;
    thread::sleep(Duration::from_secs(1));
    let log = side.calls.lock().expect("log");
    ensure!(log.iter().any(|l| l.contains("hci1 StopDiscovery")), "{log:?}");
    Ok(())
}

#[test]
#[ignore = "needs the finished system"]
fn again_pairing() -> Result<()> {
    let side = side(OURS, &Objects::from([(adapter(0), new_adapter(0, true)), (device(0, 0), new_device(0, 0, false))]), "", false)?;
    thread::sleep(Duration::from_millis(700));
    side.question(&side.bluez.bus, "/modules/bluedevil/Agent", "org.bluez.Agent1", "RequestAuthorization", ObjectPath::try_from(device(0, 0))?);
    thread::sleep(Duration::from_millis(500));
    ensure!(!side.messages.lock().expect("messages").is_empty(), "it doesn't ask");
    side.bluez.bus.release_name("org.bluez")?;
    thread::sleep(Duration::from_millis(500));
    ensure!(side.messages.lock().expect("messages").iter().any(|s| s.starts_with("close")), "it still asks");
    Ok(())
}
