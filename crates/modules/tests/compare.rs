// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our modules and those in KDE's kded6. Only for tests/services/compare.sh, which sets everything up.
#[path = "compare/accent.rs"]
mod accent;
#[path = "compare/bluetooth.rs"]
mod bluetooth;
#[path = "compare/disks.rs"]
mod disks;
#[path = "compare/donation.rs"]
mod donation;
#[path = "compare/folders.rs"]
mod folders;
#[path = "compare/geo.rs"]
mod geo;
#[path = "compare/gtk.rs"]
mod gtk;
#[path = "compare/host.rs"]
mod host;
#[path = "compare/looks.rs"]
mod looks;
#[path = "compare/media.rs"]
mod media;
#[path = "compare/menus.rs"]
mod menus;
#[path = "compare/networks.rs"]
mod networks;
#[path = "compare/plugs.rs"]
mod plugs;
#[path = "compare/printers.rs"]
mod printers;
#[path = "compare/questions.rs"]
mod questions;
#[path = "compare/session.rs"]
mod session;
#[path = "compare/shown.rs"]
mod shown;
#[path = "compare/small.rs"]
mod small;
#[path = "compare/sound.rs"]
mod sound;
#[path = "compare/space.rs"]
mod space;
// The compositor from the comparison of the power service
#[path = "../../power/tests/compare/stage.rs"]
#[allow(dead_code)]
mod stage;

use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World, interface};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator, connection, fdo::DBusProxy};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{MatchRule, fdo, interface};

const NAME: &str = "org.kde.StatusNotifierWatcher";
const PATH: &str = "/StatusNotifierWatcher";
/// The second only runs what the first leaves out.
const PROGRAMS: [&str; 2] = ["/usr/bin/kded6", "/work/target/release/saphirre-modules"];
/// In place of KDE's
const ALONE: &str = "/work/target/release/saphirre-modules --alone";
const MODULES: [&str; 12] = ["appmenu", "donationmessage", "freespacenotifier", "lookandfeelautoswitcher", "plasma_accentcolor_service", "statusnotifierwatcher", "ktimezoned", "oom_notifier", "mprisservice", "plasma_session_shortcuts", "trashdirnotify", "remotenotifier"];

fn world(program: &str) -> Result<World> { world_with(program, &MODULES) }

/// Both programs with only these modules. KDE's runs what ours doesn't, and the other way round.
fn world_with(program: &str, modules: &[&str]) -> Result<World> {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| drop(std::process::Command::new("localedef").args(["-i", "de_DE", "-f", "UTF-8", "de_DE.UTF-8"]).output()));
    let mut world = World::new("")?;
    world.variables = [("QT_QPA_PLATFORM", "offscreen"), ("TZ", ":/etc/localtime"), ("XDG_DATA_DIRS", "/usr/share"), ("_KDE_APPLICATIONS_AS_FORKING", "1"), ("LANG", "de_DE.UTF-8")].map(|(k, v)| (k.into(), v.into())).into();
    let mut off = String::new();
    for file in fs::read_dir("/usr/lib/qt6/plugins/kf6/kded")? {
        let name = file?.file_name().to_string_lossy().replace(".so", "");
        let is_on = modules.contains(&&*name) == (program != PROGRAMS[1]);
        off += &format!("[Module-{name}]\nautoload={is_on}\n");
    }
    // That is what kded6 calls its file.
    world.write("system/kded5rc", &off)?;
    symlink("/etc/xdg/menus", world.folder.join("system/menus"))?;
    fs::create_dir_all(world.folder.join("home/.local/share/applications"))?;
    fs::create_dir_all(world.folder.join("system/autostart"))?;
    ensure!(Path::new(program.split(' ').next().unwrap_or_default()).exists(), "no {program}");
    Ok(world)
}

fn begin(world: &mut World, program: &str) -> Result<Connection> { begin_with(world, program, &MODULES) }

fn begin_with(world: &mut World, program: &str, modules: &[&str]) -> Result<Connection> {
    let bus = world.start(program, NAME)?;
    let start = Instant::now();
    // Ours has everything as soon as it has its name.
    if program != PROGRAMS[1] {
        loop {
            let reply = bus.call_method(Some("org.kde.kded6"), "/kded", Some("org.kde.kded6"), "loadedModules", &());
            let loaded: Vec<String> = reply.map_or_else(|_| Ok(Vec::new()), |r| r.body().deserialize())?;
            if modules.iter().all(|m| loaded.iter().any(|l| l == m)) {
                break;
            }
            ensure!(start.elapsed() < Duration::from_secs(10), "only {loaded:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }
    thread::sleep(Duration::from_millis(200));
    Ok(bus)
}

type Log = Arc<Mutex<Vec<String>>>;

fn listen(bus: &Connection, rule: MatchRule<'static>, show: impl Fn(&zbus::Message) -> String + Send + 'static) -> Result<Log> {
    let log = Log::default();
    let (messages, out) = (MessageIterator::for_match_rule(rule, bus, Some(4096))?, log.clone());
    thread::spawn(move || {
        for m in messages.flatten() {
            out.lock().expect("log").push(show(&m));
        }
    });
    Ok(log)
}

/// What stays the same for a while.
fn settled<T: PartialEq>(mut look: impl FnMut() -> Result<T>, wanted: Option<&T>) -> Result<T> {
    let mut last = look()?;
    let mut same = 0;
    for _ in 0..200 {
        if wanted.is_some_and(|w| *w == last) || wanted.is_none() && same >= 6 {
            break;
        }
        thread::sleep(Duration::from_millis(5));
        let now = look()?;
        same = if now == last { same + 1 } else { 0 };
        last = now;
    }
    Ok(last)
}

#[derive(Clone, Debug)]
enum Step {
    /// Which program, and what it says.
    Item(usize, &'static str),
    /// Its own name on the bus.
    Itself(usize),
    Host(usize),
    Take(usize, &'static str),
    Release(usize, &'static str),
    End(usize),
    /// Says something and ends at once.
    Hurry(usize, &'static str),
}

const NAMES: [&str; 4] = ["org.example.One", "org.example.OneMore", "org.kde.StatusNotifierItem-77-1", "org.example"];
const ITEMS: [&str; 12] = ["/StatusNotifierItem", "/a", "/a/b", "/", "", "org.example.One", "org.example.OneMore", "org.kde.StatusNotifierItem-77-1", "org.example", "org.example.Nobody", "not a name", ":1.99999"];

fn steps(random: &mut Random) -> Vec<Step> {
    (0..60).map(|_| {
        let who = random.below(5) as usize;
        match random.below(12) {
            0..=4 => Step::Item(who, random.one(&ITEMS)),
            5 => Step::Itself(who),
            6 => Step::Host(who),
            7 | 8 => Step::Take(who, random.one(&NAMES)),
            9 => Step::Release(who, random.one(&NAMES)),
            10 => Step::End(who),
            _ => Step::Hurry(who, random.one(&ITEMS)),
        }
    }).collect()
}

struct Tray {
    world: World,
    bus: Connection,
    signals: Log,
    programs: Vec<Option<Connection>>,
    /// Names from the bus, and which program had them.
    known: Vec<(String, String)>,
    count: usize,
    /// Said by a program that ended right after it.
    hurried: Vec<String>,
}

type State = (Vec<String>, Vec<String>, bool, i32);

impl Tray {
    fn new(program: &str) -> Result<Self> {
        let mut world = world(program)?;
        let bus = begin(&mut world, program)?;
        let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).path(PATH)?.interface(NAME)?.build();
        let signals = listen(&bus, rule, |m| format!("{} {}", m.header().member().map(|m| m.to_string()).unwrap_or_default(), m.body().deserialize::<String>().unwrap_or_default()))?;
        Ok(Self { world, bus, signals, programs: (0..5).map(|_| None).collect(), known: Vec::new(), count: 0, hurried: Vec::new() })
    }

    fn program(&mut self, i: usize) -> Result<Connection> {
        if self.programs[i].is_none() {
            let new = self.world.session.connect()?;
            self.count += 1;
            self.known.push((new.unique_name().context("no name")?.to_string(), format!("<{}>", self.count)));
            self.programs[i] = Some(new);
        }
        self.programs[i].clone().context("gone")
    }

    fn plain(&self, text: &str) -> String {
        let (word, item) = text.rsplit_once(' ').map_or(("", text), |(a, b)| (a, b));
        let (name, path) = item.find('/').map_or((item, ""), |at| item.split_at(at));
        let name = self.known.iter().find(|(n, _)| n == name).map_or(name, |(_, n)| n);
        format!("{word} {name}{path}")
    }

    fn state(&self) -> Result<State> {
        let get = |what: &str| -> Result<OwnedValue> { Ok(self.bus.call_method(Some(NAME), PATH, Some("org.freedesktop.DBus.Properties"), "Get", &(NAME, what))?.body().deserialize()?) };
        let items: Vec<String> = get("RegisteredStatusNotifierItems")?.try_into()?;
        let signals = self.signals.lock().expect("log").clone();
        // Several that end together do so in any order.
        let mut signals: Vec<_> = signals.iter().map(|s| self.plain(s)).collect();
        signals.sort();
        // Whether such an icon is seen for a moment is luck. If it came, it has to go.
        for item in &self.hurried {
            let place = |signals: &[String], what: &str| signals.iter().position(|s| *s == format!("StatusNotifierItem{what} {item}"));
            while let (Some(came), Some(went)) = (place(&signals, "Registered"), place(&signals, "Unregistered")) {
                signals.remove(went.max(came));
                signals.remove(went.min(came));
            }
        }
        Ok((items.iter().map(|i| self.plain(i)).collect(), signals, get("IsStatusNotifierHostRegistered")?.try_into()?, get("ProtocolVersion")?.try_into()?))
    }

    fn step(&mut self, step: &Step) -> Result<()> {
        let call = |bus: &Connection, method: &str, what: &str| bus.call_method(Some(NAME), PATH, Some(NAME), method, &what).map(|_| ());
        match step {
            Step::Item(i, what) => call(&self.program(*i)?, "RegisterStatusNotifierItem", what)?,
            Step::Itself(i) => {
                let program = self.program(*i)?;
                call(&program, "RegisterStatusNotifierItem", program.unique_name().context("no name")?.as_str())?;
            }
            Step::Host(i) => call(&self.program(*i)?, "RegisterStatusNotifierHost", "org.example.Host")?,
            Step::Take(i, name) => {
                let _ = self.program(*i)?.request_name_with_flags(*name, fdo::RequestNameFlags::DoNotQueue.into());
            }
            Step::Release(i, name) => {
                let _ = self.program(*i)?.release_name(*name);
            }
            Step::End(i) => {
                if let Some(program) = self.programs[*i].take() {
                    program.close()?;
                }
            }
            Step::Hurry(i, what) => {
                let program = self.program(*i)?;
                let message = zbus::Message::method_call(PATH, "RegisterStatusNotifierItem")?.destination(NAME)?.interface(NAME)?.build(what)?;
                program.send(&message)?;
                let item = if what.starts_with('/') { format!("{}{what}", program.unique_name().context("no name")?) } else { format!("{what}/StatusNotifierItem") };
                self.hurried.push(self.plain(&item).trim_start().to_owned());
                self.programs[*i] = None;
                program.close()?;
            }
        }
        Ok(())
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_tray() -> Result<()> {
    let mut random = Random(0x7261_7931);
    let (mut count, mut most) = (0, 0);
    for round in 0..12 {
        let steps = steps(&mut random);
        let mut wanted = Vec::new();
        for program in PROGRAMS {
            let mut tray = Tray::new(program)?;
            let mut before = Vec::new();
            for (i, step) in steps.iter().enumerate() {
                tray.step(step)?;
                let state = settled(|| tray.state(), wanted.get(i))?;
                if program == PROGRAMS[0] {
                    most = most.max(state.0.len());
                    before.push(state);
                } else {
                    ensure!(state == wanted[i], "round {round}, step {i} {step:?}:\n{state:?}\n{:?}", wanted[i]);
                    count += 1;
                }
            }
            if program == PROGRAMS[0] {
                wanted = before;
            }
        }
    }
    println!("{count} steps, up to {most} icons, 0 differ");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_interface() -> Result<()> {
    let mut all = Vec::new();
    for program in PROGRAMS {
        let mut world = world(program)?;
        let bus = begin(&mut world, program)?;
        let mut lines = interface(&bus, NAME, PATH)?;
        lines.retain(|l| l.starts_with(NAME));
        all.push(lines);
    }
    ensure!(all[0].len() > 8, "{all:?}");
    assert_eq!(all[0], all[1]);
    Ok(())
}

/// The file that we install keeps KDE's modules out, and nothing else.
#[test]
#[ignore = "needs KDE's program"]
fn left_out() -> Result<()> {
    let mut world = world(PROGRAMS[0])?;
    fs::remove_file(world.folder.join("system/kded5rc"))?;
    fs::copy("/src/packages/saphirre-services/system.kdeglobals", world.folder.join("system/system.kdeglobals"))?;
    let bus = world.start(PROGRAMS[0], "org.kde.kded6")?;
    let loaded = || -> Result<Vec<String>> {
        let mut all: Vec<String> = bus.call_method(Some("org.kde.kded6"), "/kded", Some("org.kde.kded6"), "loadedModules", &())?.body().deserialize()?;
        all.sort();
        Ok(all)
    };
    thread::sleep(Duration::from_millis(1000));
    let loaded = settled(loaded, None)?;
    println!("still in kded6: {loaded:?}");
    ensure!(loaded.len() > 5 && MODULES.iter().all(|m| !loaded.iter().any(|l| l == m)), "{loaded:?}");
    // Now it has the tray's name, without a tray. That is how it is after ours ended unexpectedly.
    let names = DBusProxy::new(&bus)?;
    let owner = |name: &'static str| anyhow::Ok(names.get_name_owner(name.try_into()?)?);
    ensure!(owner(NAME)? == owner("org.kde.kded6")?);
    let daemon = names.get_connection_unix_process_id("org.kde.kded6".try_into()?)?;
    let systemd = connection::Builder::address(&*world.session.address)?.name("org.freedesktop.systemd1")?.serve_at("/org/freedesktop/systemd1", Restarts(daemon))?.build()?;
    let mut ours = world.command(PROGRAMS[1]).spawn()?;
    let there = settled(|| Ok(names.get_connection_unix_process_id(NAME.try_into()?).ok()), Some(&Some(ours.id())));
    let icons = bus.call_method(Some(NAME), "/StatusNotifierWatcher", Some("org.freedesktop.DBus.Properties"), "Get", &(NAME, "RegisteredStatusNotifierItems"));
    drop(systemd);
    ours.kill()?;
    ours.wait()?;
    ensure!(there? == Some(ours.id()) && icons.is_ok(), "{icons:?}");
    Ok(())
}

/// Ends KDE's daemon if somebody wants it to start again.
struct Restarts(u32);

#[interface(name = "org.freedesktop.systemd1.Manager")]
impl Restarts {
    fn subscribe(&self) {}

    fn restart_unit(&self, name: &str, _mode: &str) -> zbus::zvariant::OwnedObjectPath {
        if name == "plasma-kded6.service" {
            std::process::Command::new("kill").arg(self.0.to_string()).status().expect("kill");
        }
        zbus::zvariant::OwnedObjectPath::try_from("/job").expect("path")
    }
}

/// Two in one session: the second must not disturb the first.
#[test]
#[ignore = "needs KDE's program"]
fn only_one() -> Result<()> {
    let mut world = world(PROGRAMS[1])?;
    let bus = begin(&mut world, PROGRAMS[1])?;
    let owner = DBusProxy::new(&bus)?.get_name_owner(NAME.try_into()?)?;
    let mut second = world.command(PROGRAMS[1]).spawn()?;
    let end = settled(|| Ok(second.try_wait()?.map(|s| s.success())), Some(&Some(false)))?;
    second.kill()?;
    second.wait()?;
    ensure!(end == Some(false), "the second one goes on: {end:?}");
    ensure!(DBusProxy::new(&bus)?.get_name_owner(NAME.try_into()?)? == owner && world.running());
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_zone() -> Result<()> {
    const FILE: &str = "/etc/localtime";
    type Change = (&'static str, fn() -> Result<()>);
    fn link(to: &str) -> Result<()> { Ok(symlink(to, FILE)?) }
    /// The way of timedatectl.
    fn swap(to: &str) -> Result<()> {
        symlink(to, "/etc/.new")?;
        Ok(fs::rename("/etc/.new", FILE)?)
    }
    let changes: [Change; 10] = [
        ("swap", || swap("../usr/share/zoneinfo/Asia/Tokyo")),
        ("the same again", || swap("/usr/share/zoneinfo/Asia/Tokyo")),
        ("another", || swap("/usr/share/zoneinfo/America/Argentina/Salta")),
        ("deleted", || Ok(fs::remove_file(FILE)?)),
        ("new", || link("/usr/share/zoneinfo/Europe/Paris")),
        ("something else", || Ok(fs::write("/etc/other", "x")?)),
        ("over another link", || {
            let _ = fs::remove_file("/etc/my-zone");
            symlink("/usr/share/zoneinfo/Asia/Kolkata", "/etc/my-zone")?;
            swap("my-zone")
        }),
        ("the same as through that one", || swap("/usr/share/zoneinfo/Asia/Kolkata")),
        ("back", || swap("/usr/share/zoneinfo/Europe/Paris")),
        ("the same without a break", || {
            fs::remove_file(FILE)?;
            link("/usr/share/zoneinfo/Europe/Paris")
        }),
    ];
    let mut all = Vec::new();
    for program in PROGRAMS {
        swap("/usr/share/zoneinfo/Europe/Berlin")?;
        let mut world = world(program)?;
        world.write("config/ktimezonedrc", "[TimeZones]\nLocalZone=Europe/Berlin\n")?;
        let bus = begin(&mut world, program)?;
        let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).interface("org.kde.KTimeZoned")?.build();
        let log = listen(&bus, rule, |m| format!("{:?} {:?} {}", m.header().path(), m.header().member(), m.body().signature()))?;
        // KDE's looks at a file twice a second if something is wrong with it.
        thread::sleep(Duration::from_millis(1000));
        let mut heard = Vec::new();
        for (name, change) in changes {
            change()?;
            thread::sleep(Duration::from_millis(1200));
            // One that was gone for a moment may be reported as gone.
            let new: Vec<_> = log.lock().expect("log").drain(..).collect();
            heard.push(format!("{name}: {}", if name.contains("without") { "?".into() } else { format!("{new:?}") }));
        }
        all.push(heard);
    }
    ensure!(all[0].iter().filter(|l| l.contains("timeZoneChanged")).count() >= 4, "{all:#?}");
    for (theirs, ours) in all[0].iter().zip(&all[1]) {
        println!("{} {theirs}\n  {ours}", if theirs == ours { "same" } else { "DIFFERENT" });
    }
    assert_eq!(all[0], all[1]);
    Ok(())
}

struct Panel {
    log: Log,
    next: u32,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Panel {
    fn get_capabilities(&self) -> Vec<String> { vec!["body".into(), "actions".into()] }

    #[expect(clippy::too_many_arguments, reason = "that is how it is")]
    fn notify(&mut self, name: String, id: u32, icon: String, title: String, text: String, actions: Vec<String>, hints: HashMap<String, OwnedValue>, time: i32) -> u32 {
        let hints: BTreeMap<_, _> = hints.into_iter().filter(|(k, _)| k != "desktop-entry").collect();
        if id == 0 {
            self.log.lock().expect("log").push(format!("{name:?} {icon:?} {title:?} {text:?} {actions:?} {hints:?} {time}"));
            self.next += 1;
        }
        self.next
    }

    fn close_notification(&self, _id: u32) {}

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, key: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn notification_closed(emitter: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;
}

struct Systemd(Log);

#[interface(name = "org.freedesktop.systemd1.Manager")]
impl Systemd {
    fn subscribe(&self) { self.0.lock().expect("log").push("subscribe".into()); }

    fn restart_unit(&self, name: &str, mode: &str) -> zbus::zvariant::OwnedObjectPath {
        self.0.lock().expect("log").push(format!("restart {name} {mode}"));
        zbus::zvariant::OwnedObjectPath::try_from("/job").expect("path")
    }
}

fn escape(name: &str, mark: &str) -> String {
    name.bytes().map(|c| if c.is_ascii_alphanumeric() || mark == "\\x" && b":_.".contains(&c) { char::from(c).to_string() } else { format!("{mark}{c:02x}") }).collect()
}

struct Shortage {
    world: World,
    panel: Connection,
    shown: Log,
    systemd: Connection,
    calls: Log,
    count: u32,
}

impl Shortage {
    fn new(program: &str) -> Result<Self> {
        let mut world = world(program)?;
        let entry = |name: &str, more: &str| format!("[Desktop Entry]\nType=Application\nName={name}\nName[de]={name} (deutsch)\nIcon=icon-of-{name}\nExec={} {name}\n{more}", world.folder.join("start").display());
        for (id, more) in [("org.example.Editor", ""), ("my-tool", "NoDisplay=true\n"), ("org.example.gone", "Hidden=true\n"), ("plain", "Terminal=false\n")] {
            world.write(&format!("home/.local/share/applications/{id}.desktop"), &entry(id, more))?;
        }
        for (id, more) in [("org.example.Watcher", ""), ("org.example.Off", "Hidden=true\n")] {
            world.write(&format!("system/autostart/{id}.desktop"), &entry(id, more))?;
        }
        world.write("start", &format!("#!/bin/sh\necho \"$1\" >> {}\n", world.folder.join("started").display()))?;
        fs::set_permissions(world.folder.join("start"), fs::Permissions::from_mode(0o755))?;
        let (shown, calls) = (Log::default(), Log::default());
        let on = |place: &str| connection::Builder::address(&*world.session.address)?.name(place.to_owned());
        let panel = on("org.freedesktop.Notifications")?.serve_at("/org/freedesktop/Notifications", Panel { log: shown.clone(), next: 0 })?.build()?;
        let systemd = on("org.freedesktop.systemd1")?.serve_at("/org/freedesktop/systemd1", Systemd(calls.clone()))?.build()?;
        let _ = begin(&mut world, program)?;
        Ok(Self { world, panel, shown, systemd, calls, count: 0 })
    }

    /// Something in systemd is not as before.
    fn change(&self, unit: &str, kind: &str, changed: &[(&str, Value)]) -> Result<()> {
        let path = format!("/org/freedesktop/systemd1/unit/{}", escape(unit, "_"));
        let changed: HashMap<_, _> = changed.iter().map(|(k, v)| (*k, v)).collect();
        Ok(self.systemd.emit_signal(None::<&str>, path, "org.freedesktop.DBus.Properties", "PropertiesChanged", &(format!("org.freedesktop.systemd1.{kind}"), changed, Vec::<String>::new()))?)
    }

    /// What people see of it, and what happens if they click on the button.
    fn kill(&mut self, unit: &str, kind: &str, changed: &[(&str, Value)], click: bool) -> Result<Vec<String>> {
        self.change(unit, kind, changed)?;
        // This one always shows something, so that we know when the other is through.
        self.change("last.service", "Service", &[("Result", "oom-kill".into())])?;
        let start = Instant::now();
        while !self.shown.lock().expect("log").iter().any(|l| l.contains("last.service")) {
            ensure!(start.elapsed() < Duration::from_secs(10), "nothing for {unit}: {}", self.world.end());
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(100));
        let mut out: Vec<_> = self.shown.lock().expect("log").drain(..).collect();
        let emitter = SignalEmitter::new(self.panel.inner(), "/org/freedesktop/Notifications")?;
        for _ in 0..out.len() {
            self.count += 1;
            if click {
                zbus::block_on(Panel::action_invoked(&emitter, self.count, "1"))?;
            }
            zbus::block_on(Panel::notification_closed(&emitter, self.count, 2))?;
        }
        out.retain(|l| !l.contains("last.service"));
        // KDE's shows those without a button twice.
        out.dedup();
        if click && out.iter().any(|l| l.contains("[\"1\"")) {
            let start = Instant::now();
            while self.world.read("started").is_none() && !self.calls.lock().expect("log").iter().any(|l| l.starts_with("restart")) && start.elapsed() < Duration::from_secs(5) {
                thread::sleep(Duration::from_millis(5));
            }
        }
        thread::sleep(Duration::from_millis(if click { 300 } else { 50 }));
        out.extend(self.world.read("started").map(|s| format!("started {s:?}")));
        let _ = fs::remove_file(self.world.folder.join("started"));
        out.extend(self.calls.lock().expect("log").drain(..).filter(|c| c != "subscribe"));
        Ok(out)
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_shortage() -> Result<()> {
    let killed = || vec![("Result", Value::from("oom-kill")), ("MainPID", 77u32.into())];
    let ended = || vec![("Result", Value::from("oom-kill")), ("MainPID", 0u32.into())];
    let other = || vec![("Result", Value::from("exit-code")), ("MainPID", 77u32.into())];
    let scope = || vec![("Result", Value::from("oom-kill"))];
    let nothing = || vec![("MainPID", Value::from(77u32))];
    let unit = |id: &str, end: &str| format!("app-{}{end}", escape(id, "\\x"));
    let cases = [
        (unit("org.example.Editor", "@12ab.service"), "Service", killed(), true),
        (unit("org.example.Editor", "@12ab.service"), "Service", killed(), false),
        (unit("org.example.Editor", "@12ab.service"), "Service", ended(), true),
        (unit("org.example.Editor", "@12ab.service"), "Service", other(), true),
        (unit("org.example.Editor", "@12ab.service"), "Service", nothing(), true),
        (unit("org.example.Editor", "@12ab.service"), "Unit", killed(), true),
        (unit("org.example.Editor", "-4711.scope"), "Scope", scope(), true),
        ("app-flatpak-org.example.Editor-4711.scope".into(), "Scope", scope(), true),
        (unit("my-tool", "@1.service"), "Service", killed(), true),
        (unit("plain", "@1.service"), "Service", killed(), true),
        (unit("org.example.gone", "@1.service"), "Service", killed(), true),
        (unit("org.example.Nobody", "@1.service"), "Service", killed(), true),
        (unit("org.example.Off", "@autostart.service"), "Service", killed(), true),
        (unit("org.example.Watcher", "@1.service"), "Service", killed(), true),
        ("pipewire.service".into(), "Service", killed(), true),
        ("dbus-:1.2-org.example.Editor@0.service".into(), "Service", killed(), true),
        ("odd_name & more.service".into(), "Service", killed(), true),
        ("app-.service".into(), "Service", killed(), true),
    ];
    let mut both = [Shortage::new(PROGRAMS[0])?, Shortage::new(PROGRAMS[1])?];
    ensure!(both[1].calls.lock().expect("log").contains(&"subscribe".to_owned()), "systemd wouldn't say anything");
    let (mut shown, mut started) = (0, 0);
    for (unit, kind, changed, click) in &cases {
        let [theirs, ours] = &mut both;
        let theirs = theirs.kill(unit, kind, changed, *click).with_context(|| format!("KDE's {unit}"))?;
        let ours = ours.kill(unit, kind, changed, *click).with_context(|| format!("our {unit}"))?;
        assert_eq!(theirs, ours, "{unit} {kind} {changed:?} {click}");
        shown += usize::from(!theirs.is_empty());
        started += theirs.iter().filter(|l| l.starts_with("started")).count();
    }
    println!("{} cases, {shown} messages, {started} programs started again, 0 differ", cases.len());
    ensure!(shown >= 12 && started >= 5, "too little happened");
    // We leave this to systemd, which made the unit. KDE's starts the program without it.
    let unit = unit("org.example.Watcher", "@autostart.service");
    let [theirs, ours] = &mut both;
    let (theirs, ours) = (theirs.kill(&unit, "Service", &killed(), true)?, ours.kill(&unit, "Service", &killed(), true)?);
    assert_eq!(theirs[0], ours[0]);
    assert_eq!((&*theirs[1], &*ours[1]), ("started \"org.example.Watcher\\n\"", &*format!("restart {unit} replace")));
    Ok(())
}

/// After the panel has crashed, somebody else's message can have the same number.
#[test]
#[ignore = "needs KDE's program"]
fn new_panel() -> Result<()> {
    let mut one = Shortage::new(PROGRAMS[1])?;
    one.change("app-org.example.Editor@1.service", "Service", &[("Result", "oom-kill".into())])?;
    let start = Instant::now();
    while one.shown.lock().expect("log").is_empty() {
        ensure!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
    thread::sleep(Duration::from_millis(100));
    let new = one.world.session.connect()?;
    std::mem::replace(&mut one.panel, new).close()?;
    one.panel = connection::Builder::address(&*one.world.session.address)?.name("org.freedesktop.Notifications")?.serve_at("/org/freedesktop/Notifications", Panel { log: one.shown.clone(), next: 0 })?.build()?;
    zbus::block_on(Panel::action_invoked(&SignalEmitter::new(one.panel.inner(), "/org/freedesktop/Notifications")?, 1, "1"))?;
    thread::sleep(Duration::from_millis(700));
    ensure!(one.world.read("started").is_none(), "a click on another message started it");
    ensure!(one.world.running(), "{}", one.world.end());
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    for program in PROGRAMS {
        let mut world = world(program)?;
        let start = Instant::now();
        let bus = world.start(program, NAME)?;
        let ready = start.elapsed();
        let one = world.session.connect()?;
        thread::sleep(Duration::from_millis(1000));
        for i in 0..2000 {
            bus.call_method(Some(NAME), PATH, Some(NAME), "RegisterStatusNotifierItem", &format!("/{i}"))?;
        }
        drop(one);
        let (own, all, time) = world.cost()?;
        println!("{program}: ready after {} ms, {own} kB of its own, {all} kB in all, {time} ms for 2000 icons", ready.as_millis());
    }
    Ok(())
}
