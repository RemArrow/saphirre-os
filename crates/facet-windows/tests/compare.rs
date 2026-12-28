// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The compositor's windows, KDE's and ours, on a screen that nobody sees. We read and press them the way that screen
//! readers do. The programs that don't answer are made up, and so is who ends them with root's rights. Only for
//! tests/services/compare.sh, which sets everything up. What the windows look like is in tests/shell/helpers.sh.
//!
//! Different on purpose:
//! - A window without a title or without the name of its program can be ended, too. KDE's only prints how to call it then.
//! - Without the time of the last click, X programs get a window as well.
//! - A title with two spaces in a row keeps them, and a name with & in it doesn't change the key of the button.
//! - KDE's always waits four seconds, even if the program ends at once, because only parents can wait for a program like that.
//! - With an X window as its parent, KDE's never ends: Qt only ends by itself with a window that has none. The compositor
//!   thinks that the question is still there, and doesn't ask again. Most tests here have no parent for that reason.
//! - If `xon` isn't there, the program on the other computer goes on. KDE's closes its window as if all were well.
//! - `--help` and complaints have other words.
use anyhow::{Context, Result, ensure};
use saphirre_kde::qt;
use saphirre_kde::testing::{World, limit};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::*;
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use zbus::blocking::{Connection, connection};
use zbus::interface;
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedFd, OwnedObjectPath, OwnedValue};

// The C++ part of the window gets into this program as well, and wants the Rust part.
#[allow(dead_code)]
#[path = "../src/ask.rs"]
mod ask;
#[allow(dead_code)]
#[path = "../src/killer.rs"]
mod killer;
#[allow(dead_code)]
#[path = "../src/talk.rs"]
mod talk;
#[allow(dead_code)]
#[path = "../src/undo.rs"]
mod undo;
#[allow(dead_code)]
#[path = "../src/words.rs"]
mod words;
use {cxx_qt as _, cxx_qt_lib as _, cxx_qt_lib_extras as _, rustix as _, serde as _, serde_json as _};

const KDE: &str = "/work/kwin-helpers/bin";
const OURS: &str = "/work/target/release/saphirre-facet-windows";
const LANGUAGES: [&str; 2] = ["C.UTF-8", "de_DE.UTF-8"];
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const REPORTS: &str = "home/.cache/drkonqi/application-not-responding";
const ENTER: u32 = 0xff0d;
const ESCAPE: u32 = 0xff1b;
const TAB: u32 = 0xff09;
const ALT: u32 = 0xffe9;

type Shared<T> = Arc<Mutex<T>>;

/// Where screen readers find programs
struct Reader(String);

#[interface(name = "org.a11y.Bus")]
impl Reader {
    fn get_address(&self) -> &str { &self.0 }
}

/// Every program with a window says hello here. We keep its name on the bus.
struct Registry(Shared<Option<String>>);

#[interface(name = "org.a11y.atspi.Socket")]
impl Registry {
    fn embed(&self, _who: (String, OwnedObjectPath), #[zbus(header)] header: Header<'_>) -> ((String, OwnedObjectPath),) {
        *self.0.lock().unwrap() = header.sender().map(ToString::to_string);
        (("org.a11y.atspi.Registry".into(), ROOT.try_into().unwrap()),)
    }
}

/// Knows the keys: for each action a number, as Qt has them.
struct Keys(Shared<HashMap<String, i32>>);

#[interface(name = "org.kde.KGlobalAccel")]
impl Keys {
    #[zbus(name = "shortcutKeys")]
    fn keys(&self, action: Vec<String>) -> Vec<(Vec<i32>,)> {
        assert_eq!(action[0], "kwin");
        self.0.lock().unwrap().get(&action[1]).map(|k| (vec![*k, 0, 0, 0],)).into_iter().collect()
    }
}

struct Polkit;

#[interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Polkit {
    fn check_authorization(&self, _who: (String, HashMap<String, OwnedValue>), _action: &str, _details: HashMap<String, String>, _flags: u32, _cancel: &str) -> ((bool, bool, HashMap<String, String>),) {
        ((true, false, HashMap::new()),)
    }

    #[allow(clippy::type_complexity)]
    fn enumerate_actions(&self, _language: &str) -> Vec<(String, String, String, String, String, String, u32, u32, u32, HashMap<String, String>)> { Vec::new() }

    #[zbus(property)]
    fn backend_name(&self) -> &str { "made up" }

    #[zbus(property)]
    fn backend_version(&self) -> &str { "1" }

    #[zbus(property)]
    fn backend_features(&self) -> u32 { 0 }
}

#[derive(Default)]
struct Rooted {
    /// What it was asked to do
    asked: Vec<String>,
    /// How often the password is wrong
    refuses: usize,
}

/// Ends programs with root's rights.
struct Helper(Shared<Rooted>);

#[interface(name = "org.kde.kf6auth")]
impl Helper {
    #[zbus(name = "performAction")]
    async fn act(&self, action: &str, _who: Vec<u8>, _details: HashMap<String, OwnedValue>, arguments: Vec<u8>, _files: HashMap<String, OwnedFd>, #[zbus(signal_emitter)] to: SignalEmitter<'_>) -> Vec<u8> {
        let arguments = qt::read(&arguments).unwrap_or_default();
        let pid = match arguments.get("pid0") {
            Some(qt::Value::Number(pid)) => *pid,
            _ => 0,
        };
        let refuses = {
            let mut facts = self.0.lock().unwrap();
            facts.asked.push(format!("{action} {arguments:?}").replace(&pid.to_string(), "PID"));
            facts.refuses = facts.refuses.wrapping_sub(1);
            if facts.refuses == usize::MAX {
                facts.refuses = 0;
                false
            } else {
                true
            }
        };
        if !refuses {
            let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
        }
        let (error, from) = if refuses { (-1i32, 1u32) } else { (0, 2) };
        let mut bytes = Vec::new();
        qt::write(&mut bytes, &qt::Map::default());
        bytes.extend(error.to_be_bytes());
        bytes.extend(from.to_be_bytes());
        qt::write_text(&mut bytes, None);
        let _ = Self::remote_signal(&to, 0, action, &[]).await;
        let _ = Self::remote_signal(&to, 1, action, &bytes).await;
        bytes
    }

    #[zbus(signal, name = "remoteSignal")]
    async fn remote_signal(to: &SignalEmitter<'_>, kind: i32, action: &str, what: &[u8]) -> zbus::Result<()>;
}

/// Something in a window, as a screen reader sees it
#[derive(Debug, Clone)]
struct Part {
    path: OwnedObjectPath,
    role: u32,
    name: String,
    state: u64,
}

impl Part {
    fn has(&self, bit: u32) -> bool { self.state >> bit & 1 == 1 }
    fn is_button(&self) -> bool { matches!(self.role, 43 | 62) }
    fn is_text(&self) -> bool { matches!(self.role, 29 | 116 | 61 | 79) }
    fn is_visible(&self) -> bool { self.has(25) }
}

struct Side {
    is_ours: bool,
    world: World,
    x: RustConnection,
    root: Window,
    keys: HashMap<u32, u8>,
    server: Child,
    bus: Connection,
    program: Shared<Option<String>>,
    shortcuts: Shared<HashMap<String, i32>>,
    rooted: Shared<Rooted>,
    _others: [Connection; 2],
}

impl Drop for Side {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

/// A program that is ended whatever happens to the test
struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait<T>(what: &str, mut ready: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(found) = ready()? {
            return Ok(found);
        }
        ensure!(start.elapsed() < Duration::from_secs(20), "waited for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

impl Side {
    fn new(is_ours: bool, language: &str) -> Result<Self> {
        // KDE's translates nothing without this. The system in here is thrown away afterwards.
        static GERMAN: Once = Once::new();
        GERMAN.call_once(|| assert!(Command::new("localedef").args(["-i", "de_DE", "-f", "UTF-8", LANGUAGES[1]]).status().is_ok_and(|s| s.success()), "no German"));
        limit(Duration::from_mins(10));
        let mut world = World::new("UTC")?;
        world.write("config/kdeglobals", "[KDE]\nCursorBlinkRate=0\nAnimationDurationFactor=0\n")?;
        let programs = world.folder.join("home/bin");
        fs::create_dir_all(&programs)?;
        std::os::unix::fs::symlink(OURS, programs.join("kwin_dialog_helper"))?;
        // It would call the other computer.
        fs::write(programs.join("xon"), "#!/bin/sh\necho \"$@\" >> $HOME/xon\n")?;
        fs::set_permissions(programs.join("xon"), fs::Permissions::from_mode(0o755))?;
        // One at a time, or two try the same number, and one removes the other's socket.
        static STARTING: Mutex<()> = Mutex::new(());
        let starting = STARTING.lock().unwrap();
        let mut server = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", "1000x700x24", "-nolisten", "tcp", "-noreset"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let mut number = String::new();
        BufReader::new(server.stdout.take().context("no output")?).read_line(&mut number)?;
        drop(starting);
        let display = format!(":{}", number.trim());
        let (x, screen) = x11rb::connect(Some(&display))?;
        let root = x.setup().roots[screen].root;
        let (first, last) = (x.setup().min_keycode, x.setup().max_keycode);
        let map = x.get_keyboard_mapping(first, last - first + 1)?.reply()?;
        let keys = map.keysyms.chunks(map.keysyms_per_keycode.into()).zip(first..).map(|(k, code)| (k[0], code)).collect();
        let path = format!("{}:/usr/bin", programs.display());
        world.variables = [("DISPLAY", &*display), ("QT_QPA_PLATFORM", "xcb"), ("QT_QUICK_BACKEND", "software"), ("LANG", language), ("PATH", &path), ("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1")].map(|(k, v)| (k.into(), v.into())).into();
        let (program, shortcuts, rooted) = (Shared::default(), Shared::default(), Shared::default());
        let address = world.session.address.clone();
        let others = connection::Builder::address(&*address)?.serve_at("/org/a11y/bus", Reader(address.clone()))?.serve_at(ROOT, Registry(Arc::clone(&program)))?.serve_at("/kglobalaccel", Keys(Arc::clone(&shortcuts)))?
            .name("org.a11y.Bus")?.name("org.a11y.atspi.Registry")?.name("org.kde.kglobalaccel")?.build()?;
        let system = connection::Builder::address(&*world.system.address)?.serve_at("/org/freedesktop/PolicyKit1/Authority", Polkit)?.serve_at("/", Helper(Arc::clone(&rooted)))?
            .name("org.freedesktop.PolicyKit1")?.name("org.kde.ksysguard.processlisthelper")?.build()?;
        let bus = world.session.connect()?;
        Ok(Self { is_ours, world, x, root, keys, server, bus, program, shortcuts, rooted, _others: [others, system] })
    }

    /// Which program of the two, killer or dialog
    fn path(&self, is_undo: bool) -> String {
        match (self.is_ours, is_undo) {
            (false, _) => format!("{KDE}/kwin_{}_helper", if is_undo { "dialog" } else { "killer" }),
            (true, false) => OURS.into(),
            (true, true) => self.world.folder.join("home/bin/kwin_dialog_helper").display().to_string(),
        }
    }

    fn open(&self, before: &str, is_undo: bool, options: &[(&str, &str)]) -> Result<Guard> {
        *self.program.lock().unwrap() = None;
        let _ = fs::remove_file(self.world.folder.join("home/xon"));
        let _ = fs::remove_dir_all(self.world.folder.join(REPORTS));
        self.rooted.lock().unwrap().asked.clear();
        let mut command = self.world.command(&format!("{before}{}", self.path(is_undo)));
        for (name, value) in options {
            command.args([format!("--{name}"), (*value).to_owned()]);
        }
        Ok(Guard(command.stdout(fs::File::create(self.world.folder.join("out"))?).stderr(fs::File::create(self.world.folder.join("log"))?).spawn()?))
    }

    fn call<T: serde::de::DeserializeOwned + zbus::zvariant::Type>(&self, path: &OwnedObjectPath, interface: &str, method: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Result<T> {
        let program = self.program.lock().unwrap().clone().context("no program")?;
        Ok(self.bus.call_method(Some(&*program), path, Some(interface), method, body)?.body().deserialize()?)
    }

    fn look(&self) -> Result<Vec<Part>> {
        let mut out = Vec::new();
        let mut next: Vec<OwnedObjectPath> = vec![ROOT.try_into()?];
        while let Some(path) = next.pop() {
            let name: OwnedValue = self.call(&path, "org.freedesktop.DBus.Properties", "Get", &(ACCESSIBLE, "Name"))?;
            let state: Vec<u32> = self.call(&path, ACCESSIBLE, "GetState", &())?;
            let children: Vec<(String, OwnedObjectPath)> = self.call(&path, ACCESSIBLE, "GetChildren", &())?;
            next.extend(children.into_iter().rev().map(|(_, path)| path));
            let state = u64::from(state[0]) | u64::from(*state.get(1).unwrap_or(&0)) << 32;
            out.push(Part { role: self.call(&path, ACCESSIBLE, "GetRole", &())?, name: String::try_from(name)?, state, path });
        }
        Ok(out)
    }

    /// Until there is a window and one of its buttons has the keyboard
    fn ready(&self, window: &mut Guard) -> Result<Vec<Part>> {
        let found = wait("the window", || {
            ensure!(window.0.try_wait()?.is_none(), "it's over: {}", self.world.read("log").unwrap_or_default());
            if self.program.lock().unwrap().is_none() {
                return Ok(None);
            }
            let Some((id, _)) = self.window()? else { return Ok(None) };
            // The compositor does that for new windows, and there is none here.
            if self.x.get_input_focus()?.reply()?.focus != id {
                self.x.set_input_focus(InputFocus::PARENT, id, x11rb::CURRENT_TIME)?.check()?;
            }
            Ok(self.look().ok().filter(|all| all.iter().any(|p| p.is_button() && p.has(12) && p.is_visible())))
        });
        found.with_context(|| format!("{:#?}", self.look()))
    }

    fn press(&self, part: &Part) -> Result<()> {
        let actions: Vec<(String, String, String)> = self.call(&part.path, "org.a11y.atspi.Action", "GetActions", &())?;
        let which = actions.iter().position(|(name, ..)| ["Press", "Toggle"].contains(&&**name)).with_context(|| format!("can't press {}: {actions:?}", part.name))?;
        match self.call::<bool>(&part.path, "org.a11y.atspi.Action", "DoAction", &(which as i32)) {
            Err(e) if !matches!(e.downcast_ref(), Some(zbus::Error::MethodError(name, ..)) if *name == "org.freedesktop.DBus.Error.NoReply") => Err(e),
            // Without an answer, it has ended because of it.
            _ => Ok(()),
        }
    }

    /// All of them together, like Alt and a letter
    fn keys(&self, all: &[u32]) -> Result<()> {
        let codes = all.iter().map(|k| self.keys.get(k).copied().with_context(|| format!("no key {k:x}"))).collect::<Result<Vec<_>>>()?;
        for code in &codes {
            self.x.xtest_fake_input(KEY_PRESS_EVENT, *code, 0, self.root, 0, 0, 0)?.check()?;
        }
        for code in codes.iter().rev() {
            self.x.xtest_fake_input(KEY_RELEASE_EVENT, *code, 0, self.root, 0, 0, 0)?.check()?;
        }
        Ok(())
    }

    /// The one that people see: its number and its title
    fn window(&self) -> Result<Option<(Window, String)>> {
        for window in self.x.query_tree(self.root)?.reply()?.children {
            let Ok(looks) = self.x.get_window_attributes(window)?.reply() else { continue };
            if looks.map_state != MapState::VIEWABLE || looks.class != WindowClass::INPUT_OUTPUT {
                continue;
            }
            let name = self.x.intern_atom(false, b"_NET_WM_NAME")?.reply()?.atom;
            // It can go at any time.
            let Ok(title) = self.x.get_property(false, window, name, AtomEnum::ANY, 0, 1000)?.reply() else { continue };
            return Ok(Some((window, String::from_utf8(title.value)?)));
        }
        Ok(None)
    }

    fn property(&self, window: Window, name: &str) -> Result<Vec<u32>> {
        let atom = self.x.intern_atom(false, name.as_bytes())?.reply()?.atom;
        let answer = self.x.get_property(false, window, atom, AtomEnum::ANY, 0, 1000)?.reply()?;
        Ok(answer.value32().map(Iterator::collect).unwrap_or_default())
    }

    /// Qt leaves some place for a frame above KDE's.
    fn is_in_the_middle(&self) -> Result<bool> {
        let (window, _) = self.window()?.context("no window")?;
        let [all, it] = [self.x.get_geometry(self.root)?.reply()?, self.x.get_geometry(window)?.reply()?];
        let off = |all: u16, place: i16, size: u16| (i32::from(all) / 2 - i32::from(place) - i32::from(size) / 2).abs();
        Ok(off(all.width, it.x, it.width) < 60 && off(all.height, it.y, it.height) < 60)
    }

    /// The button in the corner of the frame
    fn close(&self) -> Result<()> {
        let (window, _) = self.window()?.context("no window")?;
        let atom = |name: &str| anyhow::Ok(self.x.intern_atom(false, name.as_bytes())?.reply()?.atom);
        let event = ClientMessageEvent::new(32, window, atom("WM_PROTOCOLS")?, [atom("WM_DELETE_WINDOW")?, 0, 0, 0, 0]);
        self.x.send_event(false, window, EventMask::NO_EVENT, event)?.check()?;
        Ok(())
    }
}

/// What is in the window. The order of the texts is up to each.
fn contents(parts: &[Part]) -> BTreeSet<String> {
    let texts = parts.iter().filter(|p| p.is_text()).flat_map(|p| p.name.lines()).map(str::trim).filter(|l| !l.is_empty() && !["ICON", "HOSTNAME"].contains(l));
    // KDE's texts are HTML, which has no place for two spaces.
    let texts = texts.map(|l| format!("text: {}", l.split_whitespace().collect::<Vec<_>>().join(" ")));
    let name = |p: &Part| p.name.replace("Gimp  Friends &beenden", "Gimp & Friends beenden");
    let what = |p: &Part| if p.is_button() { "button" } else { "box" };
    let is_there = |p: &&Part| p.is_button() && p.is_visible() || p.role == 7 && p.is_visible();
    let controls = parts.iter().filter(is_there).map(|p| format!("{}: {:?}{}{}", what(p), name(p), if p.has(12) { ", with the keyboard" } else { "" }, if p.has(8) { "" } else { ", off" }));
    texts.chain(controls).collect()
}

/// Both at the same time
fn both<T: Send>(language: &str, script: impl Fn(&Side) -> Result<T> + Sync) -> Result<[T; 2]> {
    thread::scope(|s| {
        let sides = [false, true].map(|is_ours| {
            let script = &script;
            s.spawn(move || script(&Side::new(is_ours, language)?).with_context(|| if is_ours { "ours" } else { "KDE's" }))
        });
        let [kde, ours] = sides.map(|s| s.join().expect("a panic"));
        Ok([kde?, ours?])
    })
}

fn same<T: PartialEq + std::fmt::Debug>(name: &str, [kde, ours]: &[T; 2]) -> Result<()> {
    let [kde_says, ours_say] = [kde, ours].map(|s| format!("{s:#?}"));
    let only = |a: &str, b: &str| a.lines().filter(|l| !b.contains(l)).take(40).collect::<Vec<_>>().join("\n");
    ensure!(kde == ours, "{name} aren't the same\nonly KDE's:\n{}\nonly ours:\n{}", only(&kde_says, &ours_say), only(&ours_say, &kde_says));
    Ok(())
}

fn end(window: &mut Guard) -> Result<String> {
    let status = wait("the end", || Ok(window.0.try_wait()?))?;
    Ok(format!("{:?} {:?}", status.code(), status.signal()))
}

#[test]
#[ignore = "needs KDE's program"]
fn same_questions() -> Result<()> {
    let apps = ["org.kde.konsole", "firefox", "systemsettings", "org.example.nothing", "Gimp & Friends", "<b>x</b>", "%1"];
    let titles = ["Notes — Konsole", "News – Firefox", "a - b - org.example.nothing", "org.example.nothing", "Konsole", "Firefox", "100 %1 of %2", "a <b>&amp; \"c\" & d", "ü € 🔋", "two  words"];
    let mut count = 0;
    for language in LANGUAGES {
        let results = both(language, |side| {
            let mut out = Vec::new();
            for (i, app) in apps.iter().enumerate() {
                for (j, title) in titles.iter().enumerate() {
                    // All of them would take long, and languages have nothing to do with titles.
                    if language != LANGUAGES[0] && (i + j) % 4 != 0 {
                        continue;
                    }
                    let host = if (i + j) % 3 == 0 { "far.example" } else { "localhost" };
                    let owner = side.root.to_string();
                    let mut window = side.open("", false, &[("pid", "99999999"), ("hostname", host), ("windowname", title), ("applicationname", app), ("wid", &owner), ("timestamp", "5")])?;
                    let mut parts = side.ready(&mut window)?;
                    let mut facts = contents(&parts);
                    facts.insert(format!("in the middle: {}", side.is_in_the_middle()?));
                    if side.is_ours {
                        // KDE's has the facts all the time, only invisible.
                        let details = parts.iter().find(|p| p.name == "Details").context("no details")?;
                        if j % 2 == 0 { side.press(details)? } else { side.keys(&[ALT, u32::from(b'd')])? }
                        parts = wait("the facts", || Ok(Some(side.look()?).filter(|all| all.iter().any(|p| p.name.contains("99999999")))))?;
                    }
                    let (id, name) = side.window()?.context("no window")?;
                    // The button for the facts has the keyboard after that.
                    facts.extend(contents(&parts).into_iter().filter(|f| f.starts_with("text")));
                    facts.retain(|f| !f.contains("\"Details\""));
                    facts.insert(format!("title: {name}"));
                    facts.insert(format!("belongs to it: {:?}, since {:?}", side.property(id, "WM_TRANSIENT_FOR")? == [side.root], side.property(id, "_NET_WM_USER_TIME")?.iter().all(|t| *t > 0)));
                    side.keys(&[ESCAPE])?;
                    // See above: KDE's is still there without its window.
                    wait("the end", || Ok(side.window()?.is_none().then_some(())))?;
                    if (i, j) == (0, 0) {
                        thread::sleep(Duration::from_secs(1));
                        ensure!(window.0.try_wait()?.is_some() == side.is_ours, "KDE's has always stayed, and ours never");
                    }
                    out.push((format!("{app:?} {title:?}"), facts));
                }
            }
            Ok(out)
        })?;
        same(language, &results)?;
        count += results[1].len();
        println!("{language}: {:#?}", results[1][0]);
    }
    println!("{count} questions are the same");
    Ok(())
}

/// What a program does that doesn't answer
const FROZEN: [(&str, &str); 5] = [
    ("ends at once", "exec sleep 600"),
    ("takes a second", "trap 'sleep 1; exit 3' ABRT; while :; do sleep 0.1; done"),
    ("ignores it", "trap '' ABRT; while :; do sleep 0.1; done"),
    ("is stopped", "kill -STOP $$; sleep 600"),
    ("is somebody else's", "exec setpriv --reuid 1 --regid 1 --clear-groups sleep 600"),
];
/// Without root's rights over the programs of others
const NOBODY: &str = "setpriv --bounding-set -kill,-sys_ptrace ";

fn frozen(script: &str) -> Result<Guard> {
    // With this limit, nobody keeps a picture of it.
    let child = Command::new("prlimit").args(["--core=1:1", "bash", "-c", script]).stdin(Stdio::null()).spawn()?;
    thread::sleep(Duration::from_millis(150));
    Ok(Guard(child))
}

/// What has become of everything after the click
fn after(side: &Side, pid: u32) -> Vec<String> {
    let mut out: Vec<_> = fs::read_dir(side.world.folder.join(REPORTS)).into_iter().flatten().flatten().map(|f| f.file_name().to_string_lossy().replace(&format!(".{pid}."), ".PID.")).collect();
    out.push(format!("xon: {:?}", side.world.read("home/xon").map(|t| t.replace(&pid.to_string(), "PID"))));
    out.extend(side.rooted.lock().unwrap().asked.clone());
    out
}

fn options(pid: u32, host: &str) -> [(&'static str, String); 6] {
    [("pid", pid.to_string()), ("hostname", host.into()), ("windowname", "Title".into()), ("applicationname", "org.kde.konsole".into()), ("wid", "nobody".into()), ("timestamp", "5".into())]
}

#[test]
#[ignore = "needs KDE's program"]
fn same_ends() -> Result<()> {
    let results = both(LANGUAGES[0], |side| {
        let mut out = Vec::new();
        for (name, script) in FROZEN {
            for how in ["button", "keys", "wait", "enter", "escape", "close", "far", "twice"] {
                // Only the one of somebody else asks for a password.
                if how == "twice" && name != FROZEN[4].0 {
                    continue;
                }
                side.rooted.lock().unwrap().refuses = usize::from(how == "twice");
                let mut victim = frozen(script)?;
                let pid = victim.0.id();
                let all = options(pid, if how == "far" { "far.example" } else { "localhost" });
                let mut window = side.open(if name == FROZEN[4].0 { NOBODY } else { "" }, false, &all.each_ref().map(|(k, v)| (*k, &**v)))?;
                let parts = side.ready(&mut window)?;
                let button = |name: &str| parts.iter().find(|p| p.is_button() && p.name.starts_with(name)).context("no such button");
                match how {
                    "button" | "far" => side.press(button("Terminate")?)?,
                    "keys" => side.keys(&[ALT, u32::from(b't')])?,
                    "wait" => side.press(button("Wait")?)?,
                    "enter" => side.keys(&[ENTER])?,
                    "escape" => side.keys(&[ESCAPE])?,
                    "close" => side.close()?,
                    _ => {
                        side.press(button("Terminate")?)?;
                        // The window can be used again after a wrong password.
                        wait("the first answer", || Ok((side.rooted.lock().unwrap().asked.len() == 1).then_some(())))?;
                        let again = wait("the buttons", || Ok(side.look()?.into_iter().find(|p| p.is_button() && p.name.starts_with("Terminate") && p.is_visible() && p.has(8))))?;
                        side.press(&again)?;
                    }
                }
                let ended = end(&mut window)?;
                // It has started this one and doesn't wait for it.
                thread::sleep(Duration::from_millis(if how == "far" { 300 } else { 50 }));
                let state = victim.0.try_wait()?.map(|s| format!("{:?} {:?}", s.code(), s.signal()));
                let mut facts = after(side, pid);
                facts.push(format!("the window: {ended}, the program: {state:?}"));
                out.push((format!("{name}, {how}"), facts));
            }
        }
        Ok(out)
    })?;
    // KDE's kills a program that is ending: it has no way to see that. What is left of it is the same.
    same("ends", &results)?;
    for (name, facts) in &results[1] {
        println!("{name}: {}", facts.join(", "));
    }
    println!("{} ends are the same", results[1].len());
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn no_way_to_the_other_computer() -> Result<()> {
    let [kde, ours] = both(LANGUAGES[0], |side| {
        fs::remove_file(side.world.folder.join("home/bin/xon"))?;
        let mut window = side.open("", false, &options(99_999_999, "far.example").each_ref().map(|(k, v)| (*k, &**v)))?;
        let parts = side.ready(&mut window)?;
        side.press(parts.iter().find(|p| p.name.starts_with("Terminate") && p.is_button()).context("no button")?)?;
        if side.is_ours {
            // It can be tried again.
            wait("the complaint", || {
                let all = contents(&side.look()?);
                Ok((all.contains("text: Could not start process xon.") && all.iter().any(|l| l.starts_with("button: \"Terminate") && !l.ends_with("off"))).then_some(()))
            })?;
            side.keys(&[ESCAPE])?;
        }
        end(&mut window)
    })?;
    ensure!([&*kde, &*ours] == ["Some(0) None"; 2], "{kde} {ours}");
    Ok(())
}

/// The window goes away at once, but the click still counts.
#[test]
#[ignore = "needs KDE's program"]
fn same_when_closed_early() -> Result<()> {
    let results = both(LANGUAGES[0], |side| {
        let mut victim = frozen(FROZEN[2].1)?;
        let pid = victim.0.id();
        let mut window = side.open("", false, &options(pid, "localhost").each_ref().map(|(k, v)| (*k, &**v)))?;
        let parts = side.ready(&mut window)?;
        side.press(parts.iter().find(|p| p.name.starts_with("Terminate") && p.is_button()).context("no button")?)?;
        let busy = wait("busy", || Ok(Some(contents(&side.look()?)).filter(|c| !c.iter().any(|l| l.starts_with("button: \"Terminate")))))?;
        side.close()?;
        let ended = end(&mut window)?;
        let state = wait("the end of the program", || Ok(victim.0.try_wait()?))?;
        Ok((busy.into_iter().filter(|l| !l.contains("Details") && !l.contains("Process ID")).map(|l| l.replace(", with the keyboard", "")).collect::<Vec<_>>(), ended, state.signal()))
    })?;
    same("closed early", &results)?;
    ensure!(results[1].2 == Some(9), "{results:?}");
    println!("{:?}", results[1]);
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_undo() -> Result<()> {
    const META_F: i32 = 0x1000_0046;
    const ALT_F3: i32 = 0x0800_0000 | 0x0100_0032;
    let own = ["Window Fullscreen", "Window No Border"];
    let mut count = 0;
    for language in LANGUAGES {
        let results = both(language, |side| {
            let mut out = Vec::new();
            let settings = side.world.folder.join("config/kwin_dialogsrc");
            for (message, action) in [("fullscreen", own[0]), ("noborder", own[1])] {
                for keys in [vec![], vec![("Window Operations Menu", ALT_F3)], vec![(action, META_F)], vec![(action, META_F), ("Window Operations Menu", ALT_F3)]] {
                    *side.shortcuts.lock().unwrap() = keys.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect();
                    for how in ["ok", "never", "undo", "never undo", "enter", "escape", "close", "tab"] {
                        let _ = fs::remove_file(&settings);
                        let owner = side.root.to_string();
                        let mut window = side.open("", true, &[("wid", &owner), ("timestamp", "5"), ("message", message)])?;
                        let parts = side.ready(&mut window)?;
                        let mut facts = contents(&parts);
                        facts.insert(format!("title: {}", side.window()?.context("no window")?.1));
                        let buttons: Vec<_> = parts.iter().filter(|p| p.is_button() && p.is_visible()).collect();
                        let ok = buttons.iter().find(|p| p.name == "OK").context("no OK")?;
                        let undo = buttons.iter().find(|p| p.name != "OK").context("no undo")?;
                        if how.starts_with("never") {
                            side.press(parts.iter().find(|p| p.role == 7).context("no box")?)?;
                            wait("the box", || Ok(side.look()?.iter().any(|p| p.role == 7 && p.has(4)).then_some(())))?;
                        }
                        match how {
                            "ok" | "never" => side.press(ok)?,
                            "undo" | "never undo" => side.press(undo)?,
                            "enter" => side.keys(&[ENTER])?,
                            "escape" => side.keys(&[ESCAPE])?,
                            "close" => side.close()?,
                            _ => {
                                side.keys(&[TAB])?;
                                wait("the other button", || Ok(side.look()?.iter().any(|p| p.name == undo.name && p.has(12)).then_some(())))?;
                                side.keys(&[ENTER])?;
                            }
                        }
                        facts.insert(format!("ends: {}", end(&mut window)?));
                        facts.insert(format!("settings: {:?}", fs::read_to_string(&settings).ok()));
                        out.push((format!("{message} {keys:?} {how}"), facts));
                    }
                }
            }
            Ok(out)
        })?;
        same(language, &results)?;
        count += results[1].len();
        println!("{language}: {:#?}", results[1][1]);
    }
    println!("{count} answers are the same");
    Ok(())
}

/// How it's called wrong, and where ours is more helpful
#[test]
#[ignore = "needs KDE's program"]
fn same_refusals() -> Result<()> {
    let good = [("pid", "99999999"), ("hostname", "localhost"), ("windowname", "x"), ("applicationname", "y"), ("wid", "77"), ("timestamp", "5")];
    let results = both(LANGUAGES[0], |side| {
        let mut out = Vec::new();
        let mut refused = |is_undo: bool, options: &[(&str, &str)]| -> Result<()> {
            let mut window = side.open("", is_undo, options)?;
            let ended = end(&mut window)?;
            out.push(format!("{is_undo} {options:?}: {ended} {:?}", side.world.read("out").unwrap_or_default().lines().next()));
            Ok(())
        };
        refused(false, &[])?;
        refused(true, &[])?;
        for (name, wrong) in [("pid", "0"), ("pid", "x"), ("pid", ""), ("hostname", ""), ("wid", "")] {
            refused(false, &good.map(|(k, v)| if k == name { (k, wrong) } else { (k, v) }))?;
            refused(false, &good.iter().filter(|(k, _)| *k != name).copied().collect::<Vec<_>>())?;
        }
        for all in [&[("wid", "77"), ("timestamp", "5")][..], &[("wid", "77"), ("timestamp", "5"), ("message", "other")], &[("timestamp", "5"), ("message", "noborder")]] {
            refused(true, all)?;
        }
        Ok(out)
    })?;
    same("refusals", &results)?;
    println!("{} refusals are the same", results[1].len());
    let odd = [("windowname", ""), ("applicationname", ""), ("timestamp", "0"), ("timestamp", "")];
    let [kde, ours] = both(LANGUAGES[0], |side| {
        odd.iter().map(|(name, value)| {
            let mut window = side.open("", false, &good.map(|(k, v)| if k == *name { (k, *value) } else { (k, v) }))?;
            if side.is_ours {
                let found = contents(&side.ready(&mut window)?);
                side.keys(&[ESCAPE])?;
                return Ok(format!("{} {found:?}", end(&mut window)?));
            }
            end(&mut window)
        }).collect::<Result<Vec<_>>>()
    })?;
    ensure!(kde.iter().all(|k| k == "Some(1) None") && ours.iter().all(|o| o.starts_with("Some(0) None") && o.contains("not responding")), "{kde:?}\n{ours:#?}");
    println!("only ours has a window for: {ours:#?}");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    for is_undo in [false, true] {
        for is_ours in [false, true] {
            let side = Side::new(is_ours, LANGUAGES[0])?;
            let all: &[(&str, &str)] = if is_undo { &[("wid", "77"), ("timestamp", "5"), ("message", "noborder")] } else { &[("pid", "99999999"), ("hostname", "localhost"), ("windowname", "x"), ("applicationname", "org.kde.konsole"), ("wid", "77"), ("timestamp", "5")] };
            let mut times = Vec::new();
            let mut memory = String::new();
            for _ in 0..8 {
                let start = Instant::now();
                let mut window = side.open("", is_undo, all)?;
                wait("the window", || side.window())?;
                times.push(start.elapsed());
                side.ready(&mut window)?;
                thread::sleep(Duration::from_millis(300));
                let map = fs::read_to_string(format!("/proc/{}/smaps_rollup", window.0.id()))?;
                memory = map.lines().filter(|l| ["Pss:", "Anonymous:"].iter().any(|k| l.starts_with(k))).map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(", ");
            }
            times.sort();
            println!("{}: open after {:.0?}, {memory}", side.path(is_undo), times[4]);
        }
    }
    Ok(())
}
