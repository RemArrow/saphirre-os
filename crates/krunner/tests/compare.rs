// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The search field, KDE's and ours, with real windows on a screen that nobody sees. Only for tests/services/compare.sh,
//! which sets everything up. How it looks and behaves in the compositor is in tests/shell/krunner.sh.
//!
//! Different on purpose:
//! - A second start doesn't need a screen, and neither does `--list`. `--help` and complaints have other words.
//! - `Pinned` is written at once. KDE's forgets it if the session ends before something else is written.
//! - The window is always as wide as what is in it. KDE's only looks at that when the height changes, too: with a single
//!   runner, the button that keeps it open is often cut off.
//! - The text that is selected isn't searched any more once somebody has closed the window that waited for it.
//! - Calls with wrong types are other errors, and `/MainApplication` only has what other programs use.
use anyhow::{Context, Result, ensure};
use saphirre_kde::config::Config;
use saphirre_kde::testing::{Random, World, interface};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::*;
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use zbus::blocking::{Connection, connection};
use zbus::zvariant::{OwnedValue, Value};

// The C++ part of the window gets into this program as well, and wants the Rust part.
#[allow(dead_code)]
#[path = "../src/bus.rs"]
mod bus;
#[allow(dead_code)]
#[path = "../src/talk.rs"]
mod talk;
#[allow(dead_code)]
#[path = "../src/words.rs"]
mod words;
use {cxx_qt as _, cxx_qt_lib as _, cxx_qt_lib_extras as _};

const NAME: &str = "org.kde.krunner";
const PROGRAMS: [&str; 2] = ["/usr/bin/krunner", "/work/target/release/saphirre-krunner"];
const PLUGINS: &str = "/usr/lib/qt6/plugins/kf6/krunner";
const LANGUAGE: &str = "de_DE.UTF-8";
const SIZE: (u16, u16) = (900, 620);
const ACTIVITIES: [&str; 2] = ["11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222"];
const HISTORY: &str = "home/.local/share/krunnerstaterc";

const ENTER: u32 = 0xff0d;
const ESCAPE: u32 = 0xff1b;
const TAB: u32 = 0xff09;
const BACKSPACE: u32 = 0xff08;
const LEFT: u32 = 0xff51;
const UP: u32 = 0xff52;
const RIGHT: u32 = 0xff53;
const DOWN: u32 = 0xff54;
const END: u32 = 0xff57;

type Diary = Arc<Mutex<Vec<String>>>;

/// Finds whatever somebody types, unless there is a z in it, and writes down what it hears.
struct Runner(Diary);

impl Runner {
    fn note(&self, what: String) { self.0.lock().unwrap().push(what); }
}

type Match = (String, String, String, i32, f64, HashMap<String, OwnedValue>);

#[zbus::interface(name = "org.kde.krunner1")]
impl Runner {
    #[zbus(name = "Match")]
    fn find(&self, query: &str) -> Vec<Match> {
        self.note(format!("match {query:?}"));
        let count = if query.contains('z') { 0 } else { query.chars().count().min(3) };
        (0..count).map(|n| (format!("{query}-{n}"), format!("Result {n} for {query}"), "edit-find".into(), 100, 0.9 - n as f64 / 10., HashMap::new())).collect()
    }

    #[zbus(name = "Actions")]
    fn actions(&self) -> Vec<(String, String, String)> { vec![("more".into(), "More".into(), "list-add".into())] }

    #[zbus(name = "Run")]
    fn run(&self, id: &str, action: &str) { self.note(format!("run {id:?} {action:?}")); }

    #[zbus(name = "Teardown")]
    fn end(&self) {}
}

struct Kwin;

#[zbus::interface(name = "org.kde.KWin")]
impl Kwin {
    #[zbus(name = "activeOutputName")]
    fn output(&self) -> &str { "screen" }
}

struct Side {
    world: World,
    bus: Connection,
    diary: Diary,
    selected: Arc<Mutex<String>>,
    x: Arc<RustConnection>,
    root: Window,
    /// Somebody else's
    other: Window,
    keys: HashMap<u32, u8>,
    server: Child,
    activities: Child,
    _others: Connection,
}

impl Drop for Side {
    fn drop(&mut self) {
        self.world.stop();
        for child in [&mut self.activities, &mut self.server] {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn wait(what: &str, mut ready: impl FnMut() -> Result<bool>) -> Result<()> {
    let start = Instant::now();
    while !ready()? {
        ensure!(start.elapsed() < Duration::from_secs(15), "waited for {what}");
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Only ours, the calculator and the page with help. The others depend on the computer.
fn plugins() -> Result<String> {
    let mut out = "[Plugins]\nwindowsEnabled=false\nbaloosearchEnabled=false\norg.kde.activities2Enabled=false\n".to_owned();
    for file in fs::read_dir(PLUGINS)? {
        let name = file?.path().file_stem().context("a plugin")?.to_string_lossy().into_owned();
        if !["calculator", "helprunner", "kcms"].contains(&&*name) {
            out += &format!("{name}Enabled=false\n");
        }
    }
    Ok(out)
}

fn settings(more: &[(&str, &str)]) -> Result<String> {
    let lines = |of_plugins: bool| more.iter().filter(|(key, _)| key.ends_with("Enabled") == of_plugins).map(|(key, value)| format!("{key}={value}\n")).collect::<String>();
    Ok(format!("{}{}\n[General]\n{}", plugins()?, lines(true), lines(false)))
}

impl Side {
    fn new(more: &[(&str, &str)]) -> Result<Self> {
        // KDE's translates nothing without this. The system in here is thrown away afterwards.
        static GERMAN: Once = Once::new();
        GERMAN.call_once(|| assert!(Command::new("localedef").args(["-i", "de_DE", "-f", "UTF-8", LANGUAGE]).status().is_ok_and(|s| s.success()), "no German"));
        let mut world = World::new("UTC")?;
        // Nothing blinks or moves, so that pictures can be the same.
        world.write("config/kdeglobals", "[KDE]\nCursorBlinkRate=0\nAnimationDurationFactor=0\n")?;
        world.write("config/krunnerrc", &settings(more)?)?;
        world.write("config/kactivitymanagerdrc", &format!("[activities]\n{}=One\n{}=Two\n", ACTIVITIES[0], ACTIVITIES[1]))?;
        world.write("state/kactivitymanagerdstaterc", &format!("[main]\ncurrentActivity={}\n", ACTIVITIES[0]))?;
        let runners = world.folder.join("home/.local/share/krunner/dbusplugins");
        fs::create_dir_all(&runners)?;
        fs::write(runners.join("made-up.desktop"), "[Desktop Entry]\nName=Made up\nType=Service\nIcon=edit-find\nX-KDE-PluginInfo-Name=made-up\nX-KDE-PluginInfo-EnabledByDefault=true\nX-Plasma-API=DBus\nX-Plasma-DBusRunner-Service=org.saphirre.MadeUp\nX-Plasma-DBusRunner-Path=/runner\n")?;
        // One at a time, or two try the same number, and one removes the other's socket.
        static STARTING: Mutex<()> = Mutex::new(());
        let starting = STARTING.lock().unwrap();
        let mut server = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", &format!("{}x{}x24", SIZE.0, SIZE.1), "-nolisten", "tcp", "-noreset"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let mut number = String::new();
        BufReader::new(server.stdout.take().context("no output")?).read_line(&mut number)?;
        drop(starting);
        let display = format!(":{}", number.trim());
        let (x, screen) = x11rb::connect(Some(&display))?;
        let (x, root) = (Arc::new(x), x_root(&display, screen)?);
        let other = x.generate_id()?;
        x.create_window(0, other, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())?.check()?;
        x.map_window(other)?.check()?;
        let (first, last) = (x.setup().min_keycode, x.setup().max_keycode);
        let map = x.get_keyboard_mapping(first, last - first + 1)?.reply()?;
        let keys = map.keysyms.chunks(map.keysyms_per_keycode.into()).zip(first..).map(|(k, code)| (k[0], code)).collect();
        world.variables = [("DISPLAY", &*display), ("QT_QPA_PLATFORM", "xcb"), ("QT_QUICK_BACKEND", "software"), ("LANG", LANGUAGE), ("QT_HASH_SEED", "0")].map(|(k, v)| (k.into(), v.into())).into();
        let (diary, selected) = (Diary::default(), Arc::<Mutex<String>>::default());
        let others = connection::Builder::address(&*world.session.address)?.serve_at("/runner", Runner(diary.clone()))?.serve_at("/KWin", Kwin)?
            .name("org.saphirre.MadeUp")?.name("org.kde.KWin")?.build()?;
        let activities = world.command("/usr/lib/kactivitymanagerd").env("QT_QPA_PLATFORM", "offscreen").stderr(Stdio::null()).spawn()?;
        let bus = world.session.connect()?;
        wait("the activities", || Ok(bus.call_method(Some("org.kde.ActivityManager"), "/ActivityManager/Activities", Some("org.kde.ActivityManager.Activities"), "CurrentActivity", &()).is_ok()))?;
        answer_for_selection(&x, other, &selected);
        Ok(Self { world, bus, diary, selected, x, root, other, keys, server, activities, _others: others })
    }

    fn start(program: &str, more: &[(&str, &str)]) -> Result<Self> {
        let mut side = Self::new(more)?;
        drop(side.world.start(&format!("{program} --daemon"), NAME)?);
        // The name comes before the window.
        side.call("/App", "org.freedesktop.DBus.Peer", "Ping", &())?;
        thread::sleep(Duration::from_millis(700));
        Ok(side)
    }

    fn call(&self, path: &str, interface: &str, method: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Result<String> {
        Ok(match self.bus.call_method(Some(NAME), path, Some(interface), method, body) {
            Ok(reply) => format!("{:?}", reply.body().deserialize::<zbus::zvariant::Structure>().map_or_else(|_| "nothing".into(), |s| format!("{s:?}"))),
            Err(zbus::Error::MethodError(name, ..)) => format!("error {name}"),
            Err(e) => return Err(e.into()),
        })
    }

    fn press(&self, key: u32) -> Result<()> {
        let code = *self.keys.get(&key).with_context(|| format!("no key {key:x}"))?;
        for kind in [KEY_PRESS_EVENT, KEY_RELEASE_EVENT] {
            self.x.xtest_fake_input(kind, code, 0, self.root, 0, 0, 0)?.check()?;
        }
        Ok(())
    }

    fn click(&self, x: i16, y: i16) -> Result<()> {
        self.x.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, self.root, x, y, 0)?.check()?;
        for kind in [BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT] {
            self.x.xtest_fake_input(kind, 1, 0, self.root, x, y, 0)?.check()?;
        }
        // A hint next to the mouse is somewhere else if the window has another width.
        self.x.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, self.root, SIZE.0 as i16 - 1, SIZE.1 as i16 - 1, 0)?.check()?;
        Ok(())
    }

    /// Places of all windows, and whether they have the keyboard. The width is by itself.
    fn windows(&self) -> Result<Vec<(String, u16)>> {
        let focus = self.x.get_input_focus()?.reply()?.focus;
        let mut out = Vec::new();
        for window in self.x.query_tree(self.root)?.reply()?.children {
            let Some(looks) = self.x.get_window_attributes(window)?.reply().ok() else { continue };
            if looks.map_state != MapState::VIEWABLE || looks.class != WindowClass::INPUT_OUTPUT {
                continue;
            }
            let Ok(g) = self.x.get_geometry(window)?.reply() else { continue };
            let title = self.x.get_property(false, window, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 100)?.reply().map(|p| String::from_utf8_lossy(&p.value).into_owned()).unwrap_or_default();
            out.push((format!("{title:?} at {},{}, {} high{}", g.x, g.y, g.height, if focus == window { ", with the keyboard" } else { "" }), g.width));
        }
        Ok(out)
    }

    fn picture(&self) -> Result<Vec<u8>> { Ok(self.x.get_image(ImageFormat::Z_PIXMAP, self.root, 0, 0, SIZE.0, SIZE.1, !0)?.reply()?.data) }

    /// For people who want to know what it looks like
    fn save(&self, name: &str) -> Result<()> {
        let mut file = fs::File::create(format!("/work/krunner-{name}.ppm"))?;
        writeln!(file, "P6 {} {} 255", SIZE.0, SIZE.1)?;
        let points: Vec<u8> = self.picture()?.chunks(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        Ok(file.write_all(&points)?)
    }

    /// What was opened. What was searched is in the pictures: which one of two quick searches comes first is by chance.
    fn events(&self) -> Vec<String> { self.diary.lock().unwrap().iter().filter(|l| l.starts_with("run")).cloned().collect() }

    /// The history. Pinned is there at different times.
    fn remembers(&self) -> Vec<String> {
        let text = self.world.read(HISTORY).unwrap_or_default();
        text.lines().filter(|l| l.contains('=') && !l.starts_with("Pinned")).map(Into::into).collect()
    }

    fn state(&self) -> Result<State> {
        let (mut facts, widths): (Vec<_>, _) = self.windows()?.into_iter().unzip();
        facts.extend(self.events());
        facts.extend(self.remembers());
        Ok(State { facts, widths, picture: self.picture()? })
    }
}

#[derive(PartialEq)]
struct State {
    facts: Vec<String>,
    widths: Vec<u16>,
    picture: Vec<u8>,
}

impl State {
    /// If one is wider than the other, only what both have room for counts.
    fn is_like(&self, other: &Self) -> bool {
        if self.widths == other.widths || self.widths.len() != 1 || other.widths.len() != 1 {
            return self == other;
        }
        // Without the corner, and without the hints of the buttons, which have to fit into the window
        let common = usize::from(self.widths[0].min(other.widths[0])) - 170;
        let line = usize::from(SIZE.0) * 4;
        self.facts == other.facts && self.picture.chunks(line).zip(other.picture.chunks(line)).all(|(a, b)| a[..common * 4] == b[..common * 4])
    }
}

fn x_root(display: &str, screen: usize) -> Result<Window> { Ok(x11rb::connect(Some(display))?.0.setup().roots[screen].root) }

/// Somebody has selected something in another window, and other programs can have it.
fn answer_for_selection(x: &Arc<RustConnection>, window: Window, text: &Arc<Mutex<String>>) {
    let (x, text) = (x.clone(), text.clone());
    thread::spawn(move || -> Result<()> {
        let atom = |name: &str| anyhow::Ok(x.intern_atom(false, name.as_bytes())?.reply()?.atom);
        let (targets, utf8) = (atom("TARGETS")?, atom("UTF8_STRING")?);
        x.set_selection_owner(window, AtomEnum::PRIMARY.into(), x11rb::CURRENT_TIME)?.check()?;
        loop {
            let Event::SelectionRequest(ask) = x.wait_for_event()? else { continue };
            let mut property = ask.property;
            if ask.target == targets {
                x.change_property32(PropMode::REPLACE, ask.requestor, property, AtomEnum::ATOM, &[targets, utf8])?;
            } else if ask.target == utf8 {
                x.change_property8(PropMode::REPLACE, ask.requestor, property, utf8, text.lock().unwrap().as_bytes())?;
            } else {
                property = x11rb::NONE;
            }
            let answer = SelectionNotifyEvent { response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: ask.time, requestor: ask.requestor, selection: ask.selection, target: ask.target, property };
            x.send_event(false, ask.requestor, EventMask::NO_EVENT, answer)?;
            x.flush()?;
        }
    });
}

#[derive(Clone, Debug)]
enum Step {
    App(&'static str, Vec<&'static str>),
    /// Somebody starts the program again. It says how it ended.
    Start(Vec<&'static str>),
    Activate,
    Action(&'static str, Option<&'static str>),
    CommandLine(Vec<&'static str>),
    Key(u32),
    Type(&'static str),
    /// Somebody clicks on another window.
    Away,
    /// On the button that keeps it open
    Pin,
    Setting(&'static str, &'static str, &'static str),
    Activity(usize),
    Select(&'static str),
}

impl Step {
    fn any(r: &mut Random) -> Self {
        let word = |r: &mut Random| r.one(&["fire", "1+1", "a", "zebra", "?", "", "fi", "firefox", " space", "Ärger"]);
        let runner = |r: &mut Random| r.one(&["made-up", "calculator", "nobody", "", "helprunner"]);
        match r.below(30) {
            0..=2 => Self::App("display", vec![]),
            3..=5 => Self::App("toggleDisplay", vec![]),
            6 => Self::App("displaySingleRunner", vec![runner(r)]),
            7 => Self::App("displayWithClipboardContents", vec![]),
            8 | 9 => Self::App("query", vec![word(r)]),
            10 => Self::App("querySingleRunner", vec![runner(r), word(r)]),
            11 => Self::Start(r.one(&[vec![], vec!["--daemon"], vec!["-c"], vec!["fire"], vec!["--runner", "made-up"], vec!["--runner=calculator", "2*3"], vec!["--", "-x"]])),
            12 => Self::Activate,
            13 => r.one(&[Self::Action("RunClipboard", None), Self::Action("Query", Some("fire")), Self::Action("Query", None), Self::Action("Nonsense", None)]),
            14 => Self::CommandLine(r.one(&[vec![], vec!["krunner"], vec!["krunner", "--nonsense", "fire"], vec!["krunner", "--runner"], vec!["krunner", "-dc"]])),
            15..=19 => Self::Type(r.one(&["fire", "f", "a", "fo", "zz", "1", "ab"])),
            20 | 21 => Self::Key(ENTER),
            22 => Self::Key(r.one(&[ESCAPE, ESCAPE, TAB, END, LEFT, RIGHT])),
            23 => Self::Key(r.one(&[DOWN, DOWN, UP, BACKSPACE])),
            24 => Self::Away,
            25 => Self::Pin,
            26 | 27 => r.one(&[("FreeFloating", "true"), ("FreeFloating", "false"), ("RetainPriorSearch", "false"), ("RetainPriorSearch", "true"), ("historyBehavior", "Disabled"), ("historyBehavior", "ImmediateCompletion"),
                ("historyBehavior", "CompletionSuggestion"), ("historyBehavior", "nonsense")]).into(),
            28 => Self::Activity(r.below(2) as usize),
            _ => Self::Select(r.one(&["selected", "2+2", "two\nlines", ""])),
        }
    }

    fn run(&self, side: &Side) -> Result<String> {
        let app = "org.kde.krunner.App";
        let options = HashMap::<String, OwnedValue>::new();
        Ok(match self {
            Self::App(method, words) => match &**words {
                [] => side.call("/App", app, method, &())?,
                [one] => side.call("/App", app, method, one)?,
                [one, two] => side.call("/App", app, method, &(one, two))?,
                _ => unreachable!(),
            },
            Self::Start(words) => {
                let program = fs::read_link(format!("/proc/{}/exe", side.owner()?))?;
                let out = side.world.command(&program.to_string_lossy()).args(words).stderr(Stdio::null()).output()?;
                format!("{:?} {}", out.status.code(), String::from_utf8_lossy(&out.stdout))
            }
            Self::Activate => side.call("/org/kde/krunner", "org.freedesktop.Application", "Activate", &options)?,
            Self::Action(name, parameter) => side.call("/org/kde/krunner", "org.freedesktop.Application", "ActivateAction", &(name, parameter.iter().map(|p| Value::from(*p)).collect::<Vec<_>>(), options))?,
            Self::CommandLine(words) => side.call("/org/kde/krunner", "org.kde.KDBusService", "CommandLine", &(words, "/", options))?,
            Self::Key(key) => side.press(*key).map(|()| String::new())?,
            Self::Type(text) => text.chars().try_for_each(|c| side.press(c.into())).map(|()| String::new())?,
            Self::Away => {
                side.x.set_input_focus(InputFocus::POINTER_ROOT, side.other, x11rb::CURRENT_TIME)?.check()?;
                String::new()
            }
            Self::Pin => {
                // The last button of the upper row. Without a window manager, the window is in the corner.
                if let [(_, width)] = side.windows()?[..] {
                    side.click(width as i16 - 20, 20)?;
                }
                String::new()
            }
            Self::Setting(group, key, value) => {
                let mut config = Config::at("krunnerrc", side.world.folder.join("config"), Vec::new(), false);
                config.set(group, key, &(*value).to_owned());
                config.save()?;
                side.bus.emit_signal(None::<&str>, "/krunnerrc", "org.kde.kconfig.notify", "ConfigChanged", &(HashMap::from([(*group, vec![key.as_bytes().to_vec()])]),))?;
                String::new()
            }
            Self::Activity(number) => {
                side.bus.call_method(Some("org.kde.ActivityManager"), "/ActivityManager/Activities", Some("org.kde.ActivityManager.Activities"), "SetCurrentActivity", &ACTIVITIES[*number])?;
                String::new()
            }
            Self::Select(text) => {
                (*text).clone_into(&mut side.selected.lock().unwrap());
                String::new()
            }
        })
    }
}

impl From<(&'static str, &'static str)> for Step {
    fn from((key, value): (&'static str, &'static str)) -> Self { Self::Setting(if key == "helprunnerEnabled" { "Plugins" } else { "General" }, key, value) }
}

/// Waits until nothing changes any more, and both say the same. An error, if they don't. Whether they are equally wide.
fn same(sides: &[Side; 2], tag: &str) -> Result<bool> {
    let start = Instant::now();
    let (mut last, mut since) = (Vec::new(), Instant::now());
    loop {
        let now = sides.iter().map(Side::state).collect::<Result<Vec<_>>>()?;
        if now != last {
            (last, since) = (now, Instant::now());
        }
        let quiet = since.elapsed();
        if quiet > Duration::from_millis(250) && last[0].is_like(&last[1]) {
            return Ok(last[0].widths == last[1].widths);
        }
        if start.elapsed() > Duration::from_secs(5) {
            for (side, who) in sides.iter().zip(["kde", "ours"]) {
                side.save(&format!("{tag}-{who}"))?;
            }
            let [a, b] = [&last[0], &last[1]];
            let what = if a.facts == b.facts { "only the picture" } else { "" };
            anyhow::bail!("{tag}: {what}\nKDE's: {:#?} {:?}\nours: {:#?} {:?}", a.facts, a.widths, b.facts, b.widths);
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn both(settings: [&[(&str, &str)]; 2]) -> Result<[Side; 2]> {
    let [theirs, ours] = thread::scope(|s| [0, 1].map(|i| s.spawn(move || Side::start(PROGRAMS[i], settings[i]))).map(|t| t.join().expect("a side")));
    Ok([theirs.context("KDE's")?, ours.context("ours")?])
}

/// Several at a time, each with its own numbers
fn many(count: u64, at_once: u64, work: impl Fn(u64) -> Result<()> + Sync) -> Result<()> {
    let work = &work;
    thread::scope(|s| {
        let all: Vec<_> = (0..at_once).map(|t| s.spawn(move || (0..count).filter(|i| i % at_once == t).try_for_each(work))).collect();
        all.into_iter().try_for_each(|t| t.join().expect("a part"))
    })
}

#[test]
#[ignore = "needs KDE's krunner"]
fn same_windows() -> Result<()> {
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let count = Mutex::new([0; 4]);
    many(24, 3, |i| {
        let mut r = Random(0x6b72_756e + (seed * 1000 + i) * 104_729);
        let begin: &[(&str, &str)] = r.one(&[&[][..], &[("FreeFloating", "true")][..], &[("historyBehavior", "ImmediateCompletion")][..], &[("RetainPriorSearch", "false")][..], &[("helprunnerEnabled", "false")][..]]);
        let sides = both([begin; 2])?;
        let (mut log, mut are_wide) = (vec![format!("{begin:?}")], true);
        for n in 0..28 {
            let step = Step::any(&mut r);
            // In KDE's, the button may not be there.
            if matches!(step, Step::Pin) && !are_wide {
                continue;
            }
            log.push(format!("{step:?}"));
            let [a, b] = sides.each_ref().map(|s| step.run(s));
            let (a, b) = (a.context("KDE's")?, b.context("ours")?);
            ensure!(a == b, "session {i}, answers: {a} and {b} after\n    {}", log.join("\n    "));
            are_wide = same(&sides, &format!("{i}-{n}")).with_context(|| format!("session {i}, step {n}, after\n    {}", log.join("\n    ")))?;
            let is_open = !sides[1].windows()?.is_empty();
            for (sum, one) in count.lock().unwrap().iter_mut().zip([true, is_open, !are_wide, !sides[1].remembers().is_empty()]) {
                *sum += u32::from(one);
            }
        }
        Ok(())
    })?;
    let [all, open, other, history] = count.into_inner().unwrap();
    println!("{all} steps with the same windows, pictures, searches and history: {open} with an open window, {other} where KDE's had another width, {history} with something in the history");
    Ok(())
}

/// What somebody has searched for and opened, by itself for each activity
#[test]
#[ignore = "needs KDE's krunner"]
fn history() -> Result<()> {
    let sides = both([&[]; 2])?;
    for (activity, word) in [(0, "fire"), (1, "water"), (0, "earth"), (1, "air")] {
        for step in [Step::Activity(activity), Step::App("query", vec![word]), Step::Key(ENTER)] {
            for side in &sides {
                step.run(side)?;
            }
            same(&sides, &format!("history-{word}"))?;
        }
    }
    let found = sides[1].remembers();
    println!("{:#?}\n{found:#?}", sides[1].events());
    ensure!(found.len() == 2, "each activity has a history of its own: {:?}", sides.each_ref().map(|s| s.world.read(HISTORY)));
    Ok(())
}

/// The page with help comes and goes while ours is there. KDE's starts with the setting, and has the right width as soon as there is something to see.
#[test]
#[ignore = "needs KDE's krunner"]
fn width() -> Result<()> {
    for (help, runner) in [("true", ""), ("false", ""), ("true", "calculator"), ("false", "calculator")] {
        let sides = both([&[("helprunnerEnabled", help)], &[("helprunnerEnabled", if help == "true" { "false" } else { "true" })]])?;
        Step::App("display", vec![]).run(&sides[1])?;
        thread::sleep(Duration::from_millis(500));
        Step::from(("helprunnerEnabled", help)).run(&sides[1])?;
        for side in &sides {
            Step::App("querySingleRunner", vec![runner, "1+1"]).run(side)?;
        }
        ensure!(same(&sides, &format!("width-{help}-{runner}"))?, "the width is wrong");
    }
    Ok(())
}

/// Every program that is there when another one starts, with `--replace` and without
#[test]
#[ignore = "needs KDE's krunner"]
fn one_at_a_time() -> Result<()> {
    for (first, second) in [(0, 0), (0, 1), (1, 0), (1, 1)].map(|(a, b)| (PROGRAMS[a], PROGRAMS[b])) {
        let mut side = Side::start(first, &[])?;
        let old = side.owner()?;
        let out = side.world.command(second).arg("fire").output()?;
        ensure!(out.status.code() == Some(0), "{second} after {first} ends with {}: {}", out.status, String::from_utf8_lossy(&out.stderr));
        wait("the window", || Ok(!side.windows()?.is_empty()))?;
        ensure!(side.owner()? == old, "{second} took the place of {first}");
        wait("the search", || Ok(side.diary.lock().unwrap().iter().any(|e| e == "match \"fire\"")))?;
        let mut new = side.world.command(second).args(["--replace", "--daemon"]).stderr(Stdio::null()).spawn()?;
        let start = Instant::now();
        wait("the end of the first one", || Ok(!side.world.running()))?;
        wait("the second one", || Ok(side.owner().is_ok_and(|o| o == new.id())))?;
        println!("{second} takes the place of {first} after {} ms", start.elapsed().as_millis());
        ensure!(side.world.end().starts_with("Some(ExitStatus(unix_wait_status(0)))"), "{first}: {}", side.world.end());
        side.bus.call_method(Some(NAME), "/MainApplication", Some("org.qtproject.Qt.QCoreApplication"), "quit", &())?;
        let status = new.wait()?;
        ensure!(status.code() == Some(0), "{second} quits with {status}");
    }
    Ok(())
}

/// Somebody has the name and knows none of the calls. If they say nothing at all, KDE's waits for five minutes.
#[test]
#[ignore = "needs KDE's krunner"]
fn nobody_answers() -> Result<()> {
    let ends = thread::scope(|s| {
        let start = |program: &'static str, words: &'static [&'static str]| s.spawn(move || -> Result<_> {
            let side = Side::new(&[])?;
            let _rude = connection::Builder::address(&*side.world.session.address)?.serve_at("/nothing", Kwin)?.name(NAME)?.build()?;
            let start = Instant::now();
            let status = side.world.command(program).args(words).stderr(Stdio::null()).status()?;
            Ok((status.code(), start.elapsed().as_secs()))
        });
        PROGRAMS.map(|p| [start(p, &["fire"]), start(p, &["--replace"])]).map(|t| t.map(|t| t.join().expect("a program")))
    });
    let ends = ends.into_iter().flatten().collect::<Result<Vec<_>>>()?;
    println!("exit code and seconds: {ends:?}");
    ensure!(ends.iter().all(|(code, seconds)| *code == Some(1) && (7..10).contains(seconds)), "{ends:?}");
    Ok(())
}

#[test]
#[ignore = "needs KDE's krunner"]
fn same_words() -> Result<()> {
    let sides = both([&[]; 2])?;
    let [theirs, ours] = sides.each_ref().map(|s| ["/", "/App", "/org/kde/krunner"].map(|p| interface(&s.bus, NAME, p)));
    for (a, b) in theirs.into_iter().zip(ours) {
        let (a, b) = (a?, b?);
        ensure!(a == b, "KDE's: {a:#?}\nours: {b:#?}");
        println!("{} things in the description", a.len());
    }
    let ask = |words: &[&str], settings: &str| sides.iter().zip(PROGRAMS).map(|(s, p)| {
        s.world.write("config/kdeglobals", settings)?;
        let out = s.world.command(p).args(words).stderr(Stdio::null()).output()?;
        Ok((out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned()))
    }).collect::<Result<Vec<_>>>();
    let list = ask(&["--list"], "")?;
    ensure!(list[0] == list[1] && list[1].1.lines().count() > 10 && list[1].1.contains("Verfügbare"), "{list:#?}");
    let forbidden = ask(&["fire"], "[KDE Action Restrictions][$i]\nrun_command=false\n")?;
    ensure!(forbidden[0] == forbidden[1] && forbidden[1].0 == Some(255), "{forbidden:?}");
    let nonsense = ask(&["--nonsense"], "")?;
    ensure!(nonsense[0].0 == nonsense[1].0 && nonsense[1].0 == Some(1), "{nonsense:?}");
    for option in ["--help", "--version"] {
        let all = ask(&[option], "")?;
        ensure!(all.iter().all(|(code, text)| *code == Some(0) && !text.is_empty()), "{all:?}");
        println!("{}", all[1].1);
    }
    Ok(())
}

/// Opens it and pins it.
fn pin(side: &Side) -> Result<()> {
    for step in [Step::App("display", vec![]), Step::Pin] {
        thread::sleep(Duration::from_millis(700));
        step.run(side)?;
    }
    thread::sleep(Duration::from_millis(500));
    Ok(())
}

/// What is pinned stays pinned the next time.
#[test]
#[ignore = "needs KDE's krunner"]
fn pinned() -> Result<()> {
    let is_written = |side: &Side| side.world.read(HISTORY).is_some_and(|t| t.contains("[General]\nPinned=true"));
    for (first, second) in [(0, 0), (0, 1), (1, 0), (1, 1)].map(|(a, b)| (PROGRAMS[a], PROGRAMS[b])) {
        let mut side = Side::start(first, &[])?;
        pin(&side)?;
        side.call("/MainApplication", "org.qtproject.Qt.QCoreApplication", "quit", &())?;
        wait("the end", || Ok(!side.world.running()))?;
        ensure!(is_written(&side), "{first}: {:?}", side.world.read(HISTORY));
        drop(side.world.restart(second, NAME)?);
        wait("the window", || Ok(!side.windows()?.is_empty()))?;
        thread::sleep(Duration::from_millis(500));
        Step::Away.run(&side)?;
        thread::sleep(Duration::from_millis(500));
        ensure!(!side.windows()?.is_empty(), "{second} forgets what {first} has written");
    }
    // This is how a session ends. KDE's has only written it in the first case.
    let [theirs, ours] = PROGRAMS.map(|program| -> Result<bool> {
        let mut side = Side::start(program, &[])?;
        pin(&side)?;
        ensure!(side.world.quit()?, "{program} doesn't end");
        Ok(is_written(&side))
    });
    ensure!((theirs?, ours?) == (false, true), "somebody else forgets it now");
    Ok(())
}

impl Side {
    fn owner(&self) -> Result<u32> { Ok(zbus::blocking::fdo::DBusProxy::new(&self.bus)?.get_connection_unix_process_id(NAME.try_into()?)?) }
}

#[test]
#[ignore = "needs KDE's krunner"]
fn cost() -> Result<()> {
    for (program, who) in PROGRAMS.into_iter().zip(["KDE's", "ours"]) {
        let mut side = Side::new(&[])?;
        let start = Instant::now();
        drop(side.world.start(&format!("{program} --daemon"), NAME)?);
        let begins = start.elapsed().as_millis();
        side.call("/App", "org.kde.krunner.App", "display", &())?;
        wait("the window", || Ok(!side.windows()?.is_empty()))?;
        let opens = start.elapsed().as_millis();
        thread::sleep(Duration::from_millis(1500));
        let (own, all, time) = side.world.cost()?;
        let start = Instant::now();
        let status = side.world.command(program).arg("--daemon").stderr(Stdio::null()).status()?;
        println!("{who}: name after {begins} ms, window after {opens} ms, {own} kB of its own, {all} kB with libraries, {time} ms on the processor; a second start takes {} ms ({status})", start.elapsed().as_millis());
    }
    ensure!(Path::new(PLUGINS).exists(), "no runners");
    Ok(())
}
