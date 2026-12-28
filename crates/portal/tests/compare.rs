// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our portal next to KDE's xdg-desktop-portal-kde. The compositor and the power service are made up. Only for
//! tests/services/compare.sh, which sets everything up.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator, connection, fdo::DBusProxy, object_server::InterfaceRef};
use zbus::message::Type;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedFd as BusFd, OwnedObjectPath, OwnedValue, Value};
use zbus::{MatchRule, interface};

#[path = "compare/questions.rs"]
mod questions;
#[path = "compare/recordings.rs"]
mod recordings;
#[path = "compare/shortcuts.rs"]
mod shortcuts;

const KDE: [&str; 2] = ["/usr/lib/xdg-desktop-portal-kde", "org.freedesktop.impl.portal.desktop.kde"];
const OURS: [&str; 2] = ["/run/ours/portal 2", "org.freedesktop.impl.portal.desktop.saphirre"];
/// The other one, for programs that use GTK
const GTK: [&str; 2] = ["/usr/lib/xdg-desktop-portal-gtk", "org.freedesktop.impl.portal.desktop.gtk"];
const PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL: &str = "org.freedesktop.impl.portal";
/// Everything that a portal can have
const PARTS: [&str; 18] = [
    "Access", "Account", "AppChooser", "Background", "Clipboard", "DynamicLauncher", "Email", "FileChooser", "GlobalShortcuts", "Inhibit", "InputCapture", "Print",
    "RemoteDesktop", "ScreenCast", "Screenshot", "Settings", "Usb", "Wallpaper",
];

type All = BTreeMap<String, BTreeMap<String, String>>;

/// What the others have heard
type Heard = Arc<Mutex<Vec<String>>>;

struct Agent(Heard, u32);

#[interface(name = "org.kde.Solid.PowerManagement.PolicyAgent")]
impl Agent {
    #[zbus(name = "AddInhibition")]
    fn add(&mut self, what: u32, program: &str, reason: &str) -> u32 {
        self.1 += 1;
        self.0.lock().expect("heard").push(format!("add {} {what} {program} {reason}", self.1));
        self.1
    }

    #[zbus(name = "ReleaseInhibition")]
    fn release(&self, cookie: u32) { self.0.lock().expect("heard").push(format!("release {cookie}")); }
}

struct Screen(bool);

#[interface(name = "org.freedesktop.ScreenSaver")]
impl Screen {
    fn get_active(&self) -> bool { self.0 }

    #[zbus(signal)]
    async fn active_changed(to: &SignalEmitter<'_>, is_active: bool) -> zbus::Result<()>;
}

#[derive(Default)]
struct Keyboard([bool; 6]);

#[interface(name = "org.kde.kwin.VirtualKeyboard")]
impl Keyboard {
    #[zbus(property, name = "active")]
    fn active(&self) -> bool { self.0[0] }
    #[zbus(property, name = "activeClientSupportsTextInput")]
    fn supports(&self) -> bool { self.0[1] }
    #[zbus(property, name = "available")]
    fn available(&self) -> bool { self.0[2] }
    #[zbus(property, name = "enabled")]
    fn enabled(&self) -> bool { self.0[3] }
    #[zbus(property, name = "visible")]
    fn visible(&self) -> bool { self.0[4] }
    #[zbus(name = "willShowOnActive")]
    fn shows(&self) -> bool { self.0[5] }
}

#[derive(Default)]
struct Tablet([bool; 2]);

#[interface(name = "org.kde.KWin.TabletModeManager")]
impl Tablet {
    #[zbus(property, name = "tabletModeAvailable")]
    fn available(&self) -> bool { self.0[0] }
    #[zbus(property, name = "tabletMode")]
    fn on(&self) -> bool { self.0[1] }
}

struct Side {
    world: World,
    bus: Connection,
    /// The compositor, the power service and the lock screen
    others: Connection,
    name: &'static str,
    heard: Heard,
    signals: Mutex<Receiver<String>>,
}

fn plain(value: &Value) -> String { value.to_string() }

/// Signals as lines, those of our own objects only
fn listen(bus: &Connection, from: &str) -> Result<Receiver<String>> {
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(from)?.path_namespace(PATH)?.build();
    let news = MessageIterator::for_match_rule(rule, bus, Some(1000))?;
    let (sender, all) = channel();
    thread::spawn(move || {
        for message in news.flatten() {
            let (header, body) = (message.header(), message.body());
            let text = body.deserialize::<zbus::zvariant::Structure>().map(|s| s.fields().iter().map(sorted).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            let member = header.member().map(ToString::to_string).unwrap_or_default();
            let path = header.path().map(|p| p.as_str().trim_start_matches(PATH).to_owned()).unwrap_or_default();
            if sender.send(format!("{path} {member} {text}")).is_err() {
                break;
            }
        }
    });
    Ok(all)
}

/// Dictionaries have no order.
fn sorted(value: &Value) -> String {
    match value {
        Value::Dict(all) => {
            let mut all: Vec<_> = all.iter().map(|(k, v)| format!("{}={}", sorted(k), sorted(v))).collect();
            all.sort();
            format!("{{{}}}", all.join(" "))
        }
        Value::Value(v) => sorted(v),
        // Shortcuts have no order either.
        Value::Array(all) if all.element_signature() == "(sa{sv})" => {
            let mut all: Vec<_> = all.iter().filter_map(|one| if let Value::Structure(s) = one { Some(format!("({})", s.fields().iter().map(sorted).collect::<Vec<_>>().join(" "))) } else { None }).collect();
            all.sort();
            format!("[{}]", all.join(", "))
        }
        other => plain(other),
    }
}

/// Both programs of ours, next to each other
fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        fs::create_dir_all("/run/ours").expect("folder");
        for name in ["portal", "portal-window"] {
            // Not by ourselves: what another thread starts meanwhile would hold them open, and they'd be busy.
            let copied = Command::new("install").args([format!("/work/target/release/saphirre-{name}"), format!("/run/ours/{name}")]).status();
            assert!(copied.is_ok_and(|c| c.success()), "no {name}");
        }
    });
}

impl Side {
    fn new(which: [&'static str; 2], prepare: impl Fn(&World) -> Result<()>) -> Result<Self> { Self::with(which, "/tmp/clock.so", prepare) }

    fn with([program, name]: [&'static str; 2], libraries: &str, prepare: impl Fn(&World) -> Result<()>) -> Result<Self> {
        install();
        let mut world = World::new("UTC")?;
        // Without a screen, but with the colours of a KDE session
        for (key, value) in [("GDK_BACKEND", "broadway"), ("BROADWAY_DISPLAY", ":7"), ("QT_QPA_PLATFORM", "offscreen"), ("QT_QPA_PLATFORMTHEME", "kde"), ("KDE_SESSION_VERSION", "6"), ("KDE_FULL_SESSION", "true")] {
            world.variables.push((key.into(), value.into()));
        }
        world.variables.push(("XDG_RUNTIME_DIR".into(), world.folder.join("home").to_string_lossy().into()));
        world.variables.push(("LD_PRELOAD".into(), libraries.into()));
        world.variables.push(("PATH".into(), format!("{}/home/bin:/usr/bin", world.folder.display())));
        prepare(&world)?;
        let heard = Heard::default();
        let others = connection::Builder::address(&*world.session.address)?
            .serve_at("/org/kde/Solid/PowerManagement/PolicyAgent", Agent(heard.clone(), 0))?
            .serve_at("/ScreenSaver", Screen(false))?
            .serve_at("/VirtualKeyboard", Keyboard([true, false, true, true, false, true]))?
            .serve_at("/org/kde/KWin", Tablet([true, false]))?
            .name("org.kde.Solid.PowerManagement")?.name("org.freedesktop.ScreenSaver")?.name("org.kde.KWin")?.name("org.freedesktop.portal.Desktop")?
            .build()?;
        let bus = world.start(program, name)?;
        let signals = Mutex::new(listen(&bus, name)?);
        Ok(Self { world, bus, others, name, heard, signals })
    }

    fn call<B: serde::Serialize + zbus::zvariant::DynamicType>(&self, path: &str, interface: &str, member: &str, body: &B) -> String {
        match self.bus.call_method(Some(self.name), path, Some(interface), member, body) {
            Ok(reply) => reply.body().deserialize::<zbus::zvariant::Structure>().map(|s| s.fields().iter().map(sorted).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
            Err(zbus::Error::MethodError(name, text, _)) => format!("{name}: {}", text.unwrap_or_default()),
            Err(e) => e.to_string(),
        }
    }

    fn read_all(&self, groups: &[&str]) -> Result<All> {
        let reply = self.bus.call_method(Some(self.name), PATH, Some("org.freedesktop.impl.portal.Settings"), "ReadAll", &groups)?;
        let mut all: HashMap<String, HashMap<String, OwnedValue>> = reply.body().deserialize()?;
        // Usually, GTK's portal adds these. See `same_as_gtk`.
        if self.name != GTK[1] && !groups.contains(&GTK[1]) {
            all.retain(|group, _| !group.starts_with("org.gnome."));
            all.get_mut("org.freedesktop.appearance").map(|look| look.remove("contrast"));
        }
        Ok(all.into_iter().map(|(group, keys)| (group, keys.into_iter().map(|(k, v)| (k, sorted(&v))).collect())).collect())
    }

    /// Everything that has been said until it's quiet for a while
    fn said(&self) -> Vec<String> { std::iter::from_fn(|| self.next(Duration::from_millis(300))).collect() }

    fn next(&self, time: Duration) -> Option<String> { self.signals.lock().expect("signals").recv_timeout(time).ok() }

    fn heard(&self) -> Vec<String> { std::mem::take(&mut *self.heard.lock().expect("heard")) }

    fn object<T: zbus::object_server::Interface>(&self, path: &str) -> Result<InterfaceRef<T>> { Ok(self.others.object_server().interface(path)?) }

    fn signal(&self, path: &str, interface: &str, member: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Result<()> {
        Ok(self.others.emit_signal(None::<&str>, path, interface, member, body)?)
    }
}

fn both<T: Send>(what: impl Fn([&'static str; 2]) -> Result<T> + Sync) -> Result<[T; 2]> {
    thread::scope(|s| {
        let [a, b] = [KDE, OURS].map(|p| s.spawn({ let what = &what; move || what(p) }));
        Ok([a.join().expect("KDE's")?, b.join().expect("ours")?])
    })
}

fn difference(a: &All, b: &All) -> Vec<String> {
    let lines = |all: &All| all.iter().flat_map(|(g, keys)| keys.iter().map(move |(k, v)| format!("{g} {k} = {v}"))).collect::<BTreeSet<_>>();
    let (a, b) = (lines(a), lines(b));
    a.symmetric_difference(&b).map(|l| format!("{} {l}", if a.contains(l) { "KDE" } else { "ours" })).collect()
}

fn colors(random: &mut Random) -> String {
    let mut color = || [0; 3].map(|_: i32| random.below(256).to_string()).join(",");
    let [view, window, selection] = ["View", "Window", "Selection"].map(|set| format!("[Colors:{set}]\nBackgroundNormal={}\nForegroundNormal={}\n", color(), color()));
    let calm = random.one(&["", "AnimationDurationFactor=0\n", "AnimationDurationFactor=0.5\n"]);
    let effects = random.one(&["", "[ColorEffects:Inactive]\nEnable=true\nColorEffect=2\nColorAmount=0.5\nColor=1,2,3\n"]);
    format!("[General]\nColorScheme=Some{}\nfont=Noto Sans,{},-1,5\n{view}{window}{selection}{effects}[KDE]\nwidgetStyle=breeze\n{calm}[Icons]\nTheme=a\\sb\n[Toolbar style]\nToolButtonStyle=TextOnly\n[A][B]\nc=d\n", random.below(9), random.below(20))
}

#[test]
#[ignore = "needs KDE's program"]
fn same_settings() -> Result<()> {
    let start = Instant::now();
    let mut random = Random(77);
    let first = colors(&mut random);
    let sides = both(|p| Side::new(p, |w| {
        w.write("system/kdeglobals", "[General]\nXftHintStyle=hintslight\n[Colors:View]\nDecorationFocus=1,2,3\n")?;
        w.write("config/xdg-desktop-portal-kderc", "[Own]\nkey=$HOME/a\nother[$e]=$HOME/b\n")?;
        w.write("config/kdeglobals", &first)
    }))?;
    let mut checks = 0;
    let patterns: [&[&str]; 9] = [
        &[], &[""], &["org.freedesktop.appearance"], &["org.kde.*"], &["org.kde.kdeglobals.General", "org.kde.TabletMode"], &["org.kde.kdeglobals"], &["nothing"], &["org.kde.kdeglobals.Colors*"],
        &["org.kde.VirtualKeyboard", "org.freedesktop.appearance.x"],
    ];
    let home = |all: All, side: &Side| -> All { all.into_iter().map(|(g, keys)| (g, keys.into_iter().map(|(k, v)| (k, v.replace(&*side.world.folder.to_string_lossy(), "FOLDER"))).collect())).collect() };
    for round in 0..40 {
        for groups in patterns {
            let [a, b] = [home(sides[0].read_all(groups)?, &sides[0]), home(sides[1].read_all(groups)?, &sides[1])];
            ensure!(a == b, "{groups:?}: {:#?}", difference(&a, &b));
            ensure!(round > 0 || !groups.is_empty() || a.len() > 9, "too little: {a:?}");
            checks += 1;
        }
        for (group, key) in [
            ("org.freedesktop.appearance", "color-scheme"), ("org.freedesktop.appearance", "accent-color"), ("org.freedesktop.appearance", "reduced-motion"),
            ("org.kde.kdeglobals.General", "font"), ("org.kde.kdeglobals.General", "nothing"), ("org.kde.kdeglobals.Nothing", "a"),
            ("org.kde.VirtualKeyboard", "willShowOnActive"), ("org.kde.TabletMode", "enabled"), ("org.kde.TabletMode", "x"),
        ] {
            let [a, b] = sides.each_ref().map(|s| s.call(PATH, "org.freedesktop.impl.portal.Settings", "Read", &(group, key)));
            ensure!(a == b, "{group} {key}: KDE {a}, ours {b}");
            checks += 1;
        }
        // Something is new, and somebody says so.
        let new = colors(&mut random);
        let (kind, about) = random.one(&[(0, 0), (0, 0), (1, 0), (2, 0), (3, 1), (4, 0), (4, 3), (5, 0), (6, 0)]);
        let news = both_ref(&sides, |s| {
            s.world.write("config/kdeglobals", &new)?;
            s.signal("/KGlobalSettings", "org.kde.KGlobalSettings", "notifyChange", &(kind, about))?;
            // KDE's reads its settings again only after such a message.
            s.signal("/KGlobalSettings", "org.kde.KGlobalSettings", "notifyChange", &(0, 0))?;
            s.signal("/kdeglobals", "org.kde.kconfig.notify", "ConfigChanged", &HashMap::from([("KDE", vec![b"AnimationDurationFactor".to_vec()])]))?;
            Ok(s.said())
        })?;
        // KDE's says more than once what is new, and also what isn't.
        let [a, b] = news.map(|n| n.into_iter().collect::<BTreeSet<_>>());
        ensure!(b.is_subset(&a), "KDE {a:#?}, ours {b:#?}");
        ensure!(a.difference(&b).all(|l| l.contains("color-scheme") || l.contains("accent-color")), "KDE {a:#?}, ours {b:#?}");
        ensure!(b.iter().filter(|l| l.contains("accent-color")).count() == 1, "no accent colour: {b:?}");
        checks += 1;
    }
    println!("{checks} answers are the same, in {:?}", start.elapsed());
    Ok(())
}

fn both_ref<T: Send>(sides: &[Side; 2], what: impl Fn(&Side) -> Result<T> + Sync) -> Result<[T; 2]> {
    thread::scope(|s| {
        let [a, b] = sides.each_ref().map(|side| s.spawn({ let what = &what; move || what(side) }));
        Ok([a.join().expect("KDE's")?, b.join().expect("ours")?])
    })
}

#[test]
#[ignore = "needs KDE's program"]
fn same_compositor() -> Result<()> {
    let sides = both(|p| Side::new(p, |_| Ok(())))?;
    let mut random = Random(5);
    // After it has its name, KDE's needs a moment until it hears anything.
    both_ref(&sides, |s| {
        for _ in 0..50 {
            s.signal("/VirtualKeyboard", "org.kde.kwin.VirtualKeyboard", "activeChanged", &())?;
            if s.next(Duration::from_millis(300)).is_some() {
                break;
            }
        }
        s.said();
        Ok(())
    })?;
    for _ in 0..25 {
        let (which, value) = (random.below(7) as usize, random.below(2) == 0);
        let news = both_ref(&sides, |s| {
            const KEYS: [&str; 5] = ["active", "activeClientSupportsTextInput", "available", "enabled", "visible"];
            if let Some(key) = KEYS.get(which) {
                s.object::<Keyboard>("/VirtualKeyboard")?.get_mut().0[which] = value;
                s.signal("/VirtualKeyboard", "org.kde.kwin.VirtualKeyboard", &format!("{key}Changed"), &())?;
            } else {
                s.object::<Tablet>("/org/kde/KWin")?.get_mut().0[which - 5] = value;
                s.signal("/org/kde/KWin", "org.kde.KWin.TabletModeManager", ["tabletModeAvailableChanged", "tabletModeChanged"][which - 5], &value)?;
            }
            Ok((s.said(), s.read_all(&["org.kde.VirtualKeyboard", "org.kde.TabletMode"])?))
        })?;
        ensure!(news[0] == news[1] && news[0].0.len() == 1, "{news:#?}");
    }
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_properties() -> Result<()> {
    let sides = both(|p| Side::new(p, |_| Ok(())))?;
    let mut all = 0;
    for part in PARTS {
        let name = format!("{PORTAL}.{part}");
        let [a, b] = sides.each_ref().map(|s| s.call(PATH, "org.freedesktop.DBus.Properties", "GetAll", &&*name));
        ensure!(a == b, "{part}: KDE {a}, ours {b}");
        all += usize::from(a != "{}");
        for key in ["version", "AvailableSourceTypes", "nothing"] {
            let [a, b] = sides.each_ref().map(|s| s.call(PATH, "org.freedesktop.DBus.Properties", "Get", &(&*name, key)));
            ensure!(a == b || [&a, &b].iter().all(|t| t.contains("org.freedesktop.DBus.Error.")), "{part} {key}: KDE {a}, ours {b}");
        }
    }
    ensure!(all > 8, "only {all} parts have properties");
    // All of that without KDE's program
    ensure!(!DBusProxy::new(&sides[1].bus)?.name_has_owner(KDE[1].try_into()?)?);
    Ok(())
}

fn request(number: u64) -> String { format!("{PATH}/request/1_5/r{number}") }
fn monitor(number: u64) -> String { format!("{PATH}/session/1_5/s{number}") }

#[test]
#[ignore = "needs KDE's program"]
fn same_wishes() -> Result<()> {
    let sides = both(|p| Side::new(p, |_| Ok(())))?;
    let mut random = Random(9);
    let [inhibit, request_name, session_name] = ["Inhibit", "Request", "Session"].map(|n| format!("{PORTAL}.{n}"));
    let (mut requests, mut monitors, mut next) = (Vec::new(), Vec::new(), 0);
    let mut locked = false;
    for _ in 0..150 {
        next += 1;
        let step = random.below(7);
        let flags = random.below(16) as u32;
        let one = |all: &mut Vec<u64>, random: &mut Random| if all.is_empty() { 0 } else { all.swap_remove(random.below(all.len() as u64) as usize) };
        let gone = match step {
            0..=2 => { requests.push(next); 0 }
            3 => one(&mut requests, &mut random),
            4 => { monitors.push(next); 0 }
            5 => one(&mut monitors, &mut random),
            _ => { locked = !locked; 0 }
        };
        let results = both_ref(&sides, |s| {
            let path = |p: &str| ObjectPath::try_from(p.to_owned());
            let answer = match step {
                0..=2 => {
                    let options = HashMap::from([("reason", Value::from(format!("because {next}")))]);
                    s.call(PATH, &inhibit, "Inhibit", &(path(&request(next))?, "org.a.B", "wayland:x", flags, options))
                }
                3 if gone > 0 => s.call(&request(gone), &request_name, "Close", &()),
                4 => {
                    let first = s.call(PATH, &inhibit, "CreateMonitor", &(path(&request(next))?, path(&monitor(next))?, "org.a.B", ""));
                    format!("{first} {}", s.call(PATH, &inhibit, "CreateMonitor", &(path(&request(next))?, path(&monitor(next))?, "org.a.B", "")))
                }
                5 if gone > 0 => s.call(&monitor(gone), &session_name, "Close", &()),
                6 => {
                    s.object::<Screen>("/ScreenSaver")?.get_mut().0 = locked;
                    zbus::block_on(Screen::active_changed(s.object::<Screen>("/ScreenSaver")?.signal_emitter(), locked))?;
                    String::new()
                }
                _ => String::new(),
            };
            let mut said = s.said();
            said.sort();
            Ok((answer, said, s.heard()))
        })?;
        // We don't ask for nothing.
        let [a, b] = results.map(|(answer, said, heard)| (answer, said, heard.into_iter().map(|h| h.split(' ').enumerate().filter(|(i, _)| *i != 1).map(|(_, w)| w.to_owned()).collect::<Vec<_>>().join(" ")).filter(|h| !h.starts_with("add 0 ")).collect::<Vec<_>>()));
        let same_heard = a.2 == b.2 || (step == 3 && b.2.is_empty() && a.2 == ["release"]);
        ensure!(a.0 == b.0 && a.1 == b.1 && same_heard, "step {step} {flags}: KDE {a:#?}, ours {b:#?}");
    }
    Ok(())
}

/// Ours only: nobody asks KDE's, and it never goes back to normal when a program wants to stay.
#[test]
#[ignore = "needs a bus"]
fn the_end_of_the_session() -> Result<()> {
    let s = Side::new(OURS, |_| Ok(()))?;
    let inhibit = format!("{PORTAL}.Inhibit");
    let ask = || s.bus.call_method(Some(s.name), "/org/kde/SessionState", Some("org.kde.SessionState"), "queryCanEndSession", &()).and_then(|r| r.body().deserialize::<bool>());
    let path = |p: String| ObjectPath::try_from(p);
    ensure!(ask()?, "nobody is there");
    s.call(PATH, &inhibit, "CreateMonitor", &(path(request(1))?, path(monitor(1))?, "org.a.B", ""));
    // KDE's means this number, but forgets to say it.
    ensure!(s.call(&monitor(1), "org.freedesktop.DBus.Properties", "Get", &(format!("{PORTAL}.Session"), "version")) == "uint32 2");
    ensure!(s.said().len() == 1);
    // One that doesn't answer has a second.
    let start = Instant::now();
    ensure!(ask()? && start.elapsed() > Duration::from_millis(900) && start.elapsed() < Duration::from_millis(1500), "{:?}", start.elapsed());
    ensure!(s.said().iter().all(|l| l.contains("session-state\"=uint32 2")));
    // One that wants to stay
    let (bus, name) = (s.bus.clone(), s.name);
    let asked = thread::spawn(move || bus.call_method(Some(name), "/org/kde/SessionState", Some("org.kde.SessionState"), "queryCanEndSession", &()).and_then(|r| r.body().deserialize::<bool>()));
    let start = Instant::now();
    ensure!(s.next(Duration::from_millis(500)).is_some_and(|l| l.contains("session-state\"=uint32 2")));
    s.call(PATH, &inhibit, "Inhibit", &(path(request(2))?, "org.a.B", "", 1u32, HashMap::<&str, Value>::new()));
    s.call(PATH, &inhibit, "QueryEndResponse", &path(monitor(1))?);
    ensure!(!asked.join().expect("asked")? && start.elapsed() < Duration::from_millis(600), "it doesn't matter");
    ensure!(s.said().iter().any(|l| l.contains("session-state\"=uint32 1")), "still waiting");
    s.call(&request(2), &format!("{PORTAL}.Request"), "Close", &());
    ensure!(ask()?);
    // The front half has gone.
    s.call(PATH, &inhibit, "Inhibit", &(path(request(3))?, "org.a.B", "", 13u32, HashMap::<&str, Value>::new()));
    thread::sleep(Duration::from_millis(200));
    s.heard();
    s.others.release_name("org.freedesktop.portal.Desktop")?;
    thread::sleep(Duration::from_millis(200));
    ensure!(s.heard().len() == 1, "it keeps the computer awake for good");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_start_with_the_session() -> Result<()> {
    let sides = both(|p| Side::new(p, |_| Ok(())))?;
    let background = format!("{PORTAL}.Background");
    let commands: [&[&str]; 5] = [&["flatpak", "run", "org.a.B"], &["a b", "it's", "", "$x", "%u", "a=b", "ä"], &["x;y", "\\", "\"", "tab\there"], &["a"], &[]];
    for (program, starts, command, flags) in [
        ("org.a.B", true, 0, 0u32), ("org.a.B", true, 1, 1), ("org.a.B", true, 2, 0), ("c", true, 3, 1), ("c", false, 3, 1), ("c", false, 3, 1), ("d", true, 4, 0),
    ] {
        let results = both_ref(&sides, |s| {
            let answer = s.call(PATH, &background, "EnableAutostart", &(program, starts, commands[command], flags));
            Ok((answer, s.world.read(&format!("config/autostart/{program}.desktop"))))
        })?;
        ensure!(results[0] == results[1], "{program} {command}: {results:#?}");
    }
    let results = both_ref(&sides, |s| Ok(s.call(PATH, &background, "NotifyBackground", &(ObjectPath::try_from(format!("{PATH}/notify/background1"))?, "org.a.B", "B"))))?;
    println!("{results:?}");
    ensure!(results[0] == results[1]);
    Ok(())
}

/// In place of KDE's program: says what it has heard, and answers with it.
struct Pretend(Heard);

#[interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl Pretend {
    fn open_file(&self, handle: ObjectPath<'_>, program: &str, _window: &str, title: &str, options: HashMap<String, OwnedValue>) -> (u32, HashMap<String, OwnedValue>) {
        self.0.lock().expect("heard").push(format!("{handle} {program} {title}"));
        (0, options)
    }
}

struct Remote(Heard);

#[interface(name = "org.freedesktop.impl.portal.RemoteDesktop")]
impl Remote {
    fn create_session(&self, _handle: ObjectPath<'_>, _session: ObjectPath<'_>, program: &str, _options: HashMap<String, OwnedValue>) -> (u32, HashMap<String, OwnedValue>) {
        (if program == "refused" { 2 } else { 0 }, HashMap::new())
    }

    fn notify_pointer_motion(&self, _session: ObjectPath<'_>, _options: HashMap<String, OwnedValue>, dx: f64, _dy: f64) { self.0.lock().expect("heard").push(dx.to_string()); }

    #[zbus(name = "ConnectToEIS")]
    fn connect(&self, _session: ObjectPath<'_>, _program: &str, _options: HashMap<String, OwnedValue>) -> zbus::fdo::Result<BusFd> {
        let (read, mut write) = std::io::pipe().map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        write.write_all(b"hello").map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Ok(OwnedFd::from(read).into())
    }
}

struct Systemd(Connection, Heard);

#[interface(name = "org.freedesktop.systemd1.Manager")]
impl Systemd {
    fn stop_unit(&self, unit: &str, _mode: &str) -> ObjectPath<'static> {
        self.1.lock().expect("heard").push(format!("stop {unit}"));
        let bus = self.0.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            let _ = bus.release_name(KDE[1]);
        });
        ObjectPath::from_static_str_unchecked("/org/freedesktop/systemd1/job/1")
    }
}

#[test]
#[ignore = "needs a bus"]
fn calls_go_through() -> Result<()> {
    let s = Side::new(OURS, |_| Ok(()))?;
    let heard = Heard::default();
    let kde = connection::Builder::address(&*s.world.session.address)?.serve_at(PATH, Pretend(heard.clone()))?.serve_at(PATH, Remote(heard.clone()))?.serve_at(monitor(1), Remote(heard.clone()))?.name(KDE[1])?.build()?;
    let _systemd = connection::Builder::address(&*s.world.session.address)?.serve_at("/org/freedesktop/systemd1", Systemd(kde.clone(), heard.clone()))?.name("org.freedesktop.systemd1")?.build()?;
    let (files, remote) = (format!("{PORTAL}.FileChooser"), format!("{PORTAL}.RemoteDesktop"));
    let options = HashMap::from([("filters", Value::from(vec![("Images", vec![(0u32, "*.png"), (1, "image/png")])])), ("current_folder", Value::from(b"/home\0".to_vec()))]);
    let answer = s.call(PATH, &files, "OpenFile", &(ObjectPath::try_from(request(1))?, "org.a.B", "", "Open a File", &options));
    ensure!(answer.starts_with("uint32 0, ") && answer.contains("*.png") && answer.contains("current_folder"), "{answer}");
    ensure!(std::mem::take(&mut *heard.lock().expect("heard")) == [format!("{} org.a.B Open a File", request(1))]);
    let error = s.call(PATH, &files, "Nothing", &());
    ensure!(error.contains("UnknownMethod"), "{error}");
    // Movements keep their order.
    let session = ObjectPath::try_from(monitor(1))?;
    ensure!(s.call(PATH, &remote, "CreateSession", &(ObjectPath::try_from(request(2))?, &session, "org.a.B", HashMap::<&str, Value>::new())).starts_with("uint32 0, "));
    let empty = HashMap::<&str, Value>::new();
    for x in 0..2000 {
        let call = zbus::Message::method_call(PATH, "NotifyPointerMotion")?.destination(s.name)?.interface(&*remote)?.with_flags(zbus::message::Flags::NoReplyExpected)?;
        s.bus.send(&call.build(&(&session, &empty, f64::from(x), 0f64))?)?;
    }
    s.call(PATH, &files, "Nothing", &());
    let start = Instant::now();
    while heard.lock().expect("heard").len() < 2000 && start.elapsed() < Duration::from_secs(5) {
        thread::sleep(Duration::from_millis(10));
    }
    let moved = std::mem::take(&mut *heard.lock().expect("heard"));
    let wrong = moved.iter().enumerate().find(|(i, x)| i.to_string() != **x);
    ensure!(moved.len() == 2000 && wrong.is_none(), "{} movements, {wrong:?}", moved.len());
    // What is said to the session itself gets there as well.
    ensure!(s.call(&monitor(1), &remote, "NotifyPointerMotion", &(&session, &empty, 7f64, 0f64)).is_empty() && std::mem::take(&mut *heard.lock().expect("heard")) == ["7"]);
    // Open files, too
    let reply = s.bus.call_method(Some(s.name), PATH, Some(&*remote), "ConnectToEIS", &(&session, "org.a.B", &empty))?;
    let (mut text, body) = (String::new(), reply.body());
    let file: zbus::zvariant::Fd = body.deserialize()?;
    File::from(file.as_fd().try_clone_to_owned()?).read_to_string(&mut text)?;
    ensure!(text == "hello", "{text}");
    // It stays as long as the session, and its signals are ours.
    let signal = |path: &str, interface: &str, member: &str| kde.emit_signal(None::<&str>, path, interface, member, &());
    s.said();
    signal(PATH, &format!("{PORTAL}.InputCapture"), "Something")?;
    signal(PATH, &format!("{PORTAL}.GlobalShortcuts"), "ShortcutsChanged")?;
    signal(PATH, &format!("{PORTAL}.Settings"), "SettingChanged")?;
    thread::sleep(Duration::from_secs(3));
    ensure!(s.said() == [" Something "] && heard.lock().expect("heard").is_empty(), "it's gone although somebody needs it");
    signal(&monitor(1), &format!("{PORTAL}.Session"), "Closed")?;
    let start = Instant::now();
    ensure!(s.said() == ["/session/1_5/s1 Closed "]);
    while heard.lock().expect("heard").is_empty() {
        ensure!(start.elapsed() < Duration::from_secs(5), "it never goes");
        thread::sleep(Duration::from_millis(10));
    }
    // Somebody calls while it ends: this waits, and it starts again.
    let service = "[D-BUS Service]\nName=org.freedesktop.impl.portal.desktop.kde\nExec=/usr/bin/env QT_QPA_PLATFORM=offscreen XDG_CURRENT_DESKTOP=KDE /usr/lib/xdg-desktop-portal-kde\n";
    s.world.write("services/org.freedesktop.impl.portal.desktop.kde.service", service)?;
    s.bus.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "ReloadConfig", &())?;
    let capture = format!("{PORTAL}.InputCapture");
    let create = || -> Result<()> {
        let answer = s.call(PATH, &capture, "CreateSession2", &(ObjectPath::try_from(monitor(3))?, "org.a.B", &empty));
        ensure!(!answer.contains("Error") && s.call(&monitor(3), "org.freedesktop.DBus.Peer", "Ping", &()).is_empty(), "{answer}");
        Ok(())
    };
    create()?;
    println!("the real one starts in {:?}", start.elapsed());
    // Somebody closes a question at once, and again while the program starts.
    for is_there in [true, false] {
        if !is_there {
            let process = DBusProxy::new(&s.bus)?.get_connection_unix_process_id(KDE[1].try_into()?)?;
            ensure!(Command::new("kill").args(["-9", &process.to_string()]).status()?.success());
            thread::sleep(Duration::from_millis(100));
            s.said();
        }
        let open = |n: u64| -> Result<zbus::Message> {
            Ok(zbus::Message::method_call(PATH, "OpenFile")?.destination(s.name)?.interface(&*files)?.build(&(ObjectPath::try_from(request(n))?, "org.a.B", "", "Open a File", &empty))?)
        };
        let number = if is_there { 4 } else { 5 };
        let (question, start) = (open(number)?, Instant::now());
        let id = question.primary_header().serial_num();
        let mut answers = zbus::blocking::MessageIterator::from(&s.bus);
        s.bus.send(&question)?;
        let answer = s.call(&request(number), &format!("{PORTAL}.Request"), "Close", &());
        let closed = start.elapsed();
        ensure!(answer.is_empty() && closed < Duration::from_millis(300), "{closed:?} {answer}");
        let reply = answers.find(|m| m.as_ref().is_ok_and(|m| m.header().reply_serial() == Some(id))).context("no answer")??;
        println!("a question that is closed at once is over after {:?}: {:?}", start.elapsed(), reply.body().deserialize::<zbus::zvariant::Structure>().map(|s| s.to_string()));
        ensure!(start.elapsed() < Duration::from_secs(5));
    }
    create()?;
    // Without a compositor, nobody can control anything from afar.
    let answer = s.call(PATH, &remote, "CreateSession", &(ObjectPath::try_from(request(3))?, ObjectPath::try_from(monitor(4))?, "org.a.B", &empty));
    ensure!(answer == "uint32 2, {}", "{answer}");
    // It dies, and whoever has a session hears about it. Nobody else does.
    s.said();
    let names = DBusProxy::new(&s.bus)?;
    let process = names.get_connection_unix_process_id(KDE[1].try_into()?)?;
    ensure!(Command::new("kill").args(["-9", &process.to_string()]).status()?.success());
    ensure!(s.said() == ["/session/1_5/s3 Closed "]);
    // Nobody starts it only to close something.
    let answer = s.call(&monitor(3), &format!("{PORTAL}.Session"), "Close", &());
    ensure!(answer.contains("Error") && !names.name_has_owner(KDE[1].try_into()?)?, "{answer}");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_cost() -> Result<()> {
    let costs = both(|p| {
        let start = Instant::now();
        let s = Side::new(p, |w| w.write("config/kdeglobals", &colors(&mut Random(3))))?;
        s.read_all(&[])?;
        let time = start.elapsed();
        thread::sleep(Duration::from_secs(1));
        Ok((time, s.world.cost()?))
    })?;
    for (name, (time, (private, all, work))) in ["KDE's", "ours"].iter().zip(costs) {
        println!("{name}: ready after {time:?}, {private} kB of its own, {all} kB in all, {work} ms of work");
    }
    fs::metadata(OURS[0].split(' ').next().context("no program")?).map(|m| println!("the program has {} kB", m.len() / 1024))?;
    Ok(())
}

/// Settings of GTK's programs, and what nobody may do
#[test]
#[ignore = "needs GTK's program"]
fn same_as_gtk() -> Result<()> {
    let set = |world: &World, [group, key, value]: [&str; 3]| -> Result<()> {
        ensure!(world.command("/usr/bin/gsettings").args(["set", group, key, value]).status()?.success(), "{group} {key} {value}");
        Ok(())
    };
    let (interface, privacy) = ("org.gnome.desktop.interface", "org.gnome.desktop.privacy");
    let steps: [&[[&str; 3]]; 9] = [
        &[[interface, "gtk-theme", "Breeze Dark"], [interface, "font-name", "Noto Sans, 11"]],
        &[[interface, "text-scaling-factor", "1.25"], [interface, "scaling-factor", "2"]],
        &[["org.gnome.desktop.input-sources", "sources", "[('xkb', 'de'), ('ibus', 'a\\'b')]"]],
        &[["org.gnome.desktop.a11y.interface", "high-contrast", "true"]],
        &[[interface, "enable-animations", "false"], [interface, "enable-animations", "false"]],
        &[["org.gnome.desktop.privacy", "old-files-age", "7"], ["org.gnome.desktop.wm.preferences", "workspace-names", "['a', 'b c']"]],
        &[["org.gnome.system.location", "enabled", "true"], [privacy, "disable-camera", "true"]],
        &[["org.gnome.desktop.lockdown", "disable-printing", "true"], ["org.gnome.desktop.a11y.interface", "high-contrast", "false"]],
        &[["org.gnome.desktop.background", "picture-uri", "file:///x"]],
    ];
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs().cast_signed());
    let screen = Mutex::new(None);
    let results = thread::scope(|s| [GTK, OURS].map(|p| {
        let (screen, set, steps, now) = (&screen, &set, &steps, &now);
        s.spawn(move || -> Result<_> {
            let side = Side::new(p, |w| {
                // The bus doesn't know where the settings are.
                let f = w.folder.display();
                w.write("services/ca.desrt.dconf.service", &format!("[D-BUS Service]\nName=ca.desrt.dconf\nExec=/usr/bin/env XDG_CONFIG_HOME={f}/config XDG_RUNTIME_DIR={f}/home /usr/lib/dconf-service\n"))?;
                fs::create_dir_all(w.folder.join("home/.local/share/fonts"))?;
                set(w, [interface, "icon-theme", "Papirus"])?;
                w.set_clock(now())?;
                if p == GTK {
                    let home = w.folder.join("home");
                    let mut server = Command::new("broadwayd").arg(":7").env("XDG_RUNTIME_DIR", &home).env("HOME", &home).stdout(Stdio::piped()).spawn()?;
                    let mut line = String::new();
                    BufReader::new(server.stdout.take().context("no output")?).read_line(&mut line)?;
                    *screen.lock().expect("screen") = Some(server);
                    ensure!(line.starts_with("Listening"), "no screen: {line}");
                }
                Ok(())
            })?;
            let mut states = Vec::new();
            let mut look = |signals: Vec<String>| -> Result<()> {
                let mut all = side.read_all(&["org.gnome.*", "org.freedesktop.appearance", GTK[1]])?;
                if let Some(look) = all.get_mut("org.freedesktop.appearance") {
                    look.retain(|key, _| key == "contrast");
                }
                for (group, keys) in &all {
                    for (key, value) in keys {
                        let one = side.call(PATH, "org.freedesktop.impl.portal.Settings", "Read", &(group, key));
                        ensure!(one == *value, "{group} {key}: {one} {value}");
                    }
                }
                let locks = side.call(PATH, "org.freedesktop.DBus.Properties", "GetAll", &format!("{PORTAL}.Lockdown"));
                // KDE's settings say whether it's light or dark.
                let mut signals: Vec<_> = signals.into_iter().filter(|s| !s.contains("\"org.freedesktop.appearance\", \"color-scheme\"")).collect();
                // Ours says both at once if two of them have changed.
                let locked = |s: &String| s.split_once("{").filter(|_| s.contains("PropertiesChanged")).and_then(|(_, s)| Some(s.split_once("}")?.0.split(' ').map(str::to_owned).collect::<Vec<_>>()));
                signals = signals.into_iter().flat_map(|s| locked(&s).unwrap_or_else(|| vec![s])).collect();
                signals.sort();
                states.push((all, locks, signals));
                Ok(())
            };
            look(Vec::new())?;
            for step in steps {
                step.iter().try_for_each(|one| set(&side.world, *one))?;
                thread::sleep(Duration::from_millis(200));
                look(side.said())?;
            }
            // GTK's only looks at fonts again after half a minute.
            side.world.set_clock(now() + 60)?;
            fs::copy("/usr/share/fonts/noto/NotoSans-Regular.ttf", side.world.folder.join("home/.local/share/fonts/a.ttf"))?;
            let news = side.next(Duration::from_secs(8)).context("nobody notices the font")?;
            look(vec![news])?;
            Ok((states, side.world.cost()?))
        })
    }).map(|t| t.join().expect("a side")));
    if let Some(mut screen) = screen.into_inner().expect("screen") {
        screen.kill()?;
        screen.wait()?;
    }
    let [gtk, ours] = results;
    let ((gtk, gtk_cost), (ours, cost)) = (gtk.context("GTK's")?, ours.context("ours")?);
    for (step, (a, b)) in gtk.iter().zip(&ours).enumerate() {
        let wrong = difference(&a.0, &b.0);
        ensure!(wrong.is_empty() && a.1 == b.1 && a.2 == b.2, "step {step}: {wrong:#?}\n{}\n{}\n{:#?}\n{:#?}", a.1, b.1, a.2, b.2);
    }
    let count: usize = ours[0].0.values().map(BTreeMap::len).sum();
    let signals: usize = ours.iter().map(|s| s.2.len()).sum();
    ensure!(count > 80 && signals >= 12, "{count} settings, {signals} signals");
    println!("{count} settings and {signals} signals are the same. GTK's needs {gtk_cost:?}, ours {cost:?}");
    Ok(())
}
