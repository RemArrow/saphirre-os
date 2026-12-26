// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Menu bars outside of the windows: who has one, and the menu next to the title bar's button.
use super::{Log, PROGRAMS, begin, listen, settled, world};
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World, interface};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, CreateWindowAux, WindowClass};
use x11rb::rust_connection::RustConnection;
use zbus::blocking::{Connection, MessageIterator, connection, fdo::DBusProxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, Value};
use zbus::{MatchRule, Message, interface};

const NAME: &str = "org.kde.kappmenu";
const PATH: &str = "/KAppMenu";
const VIEW: &str = "org.kde.kappmenuview";
const REGISTRAR: &str = "com.canonical.AppMenu.Registrar";
const LIST: &str = "/com/canonical/AppMenu/Registrar";
const PATHS: [&str; 3] = ["/MenuBar/1", "/MenuBar/2", "/com/canonical/menu/1A"];
/// Of programs that put their menus on the bus
const WINDOWS: u32 = 4;

/// A program with a menu.
struct Menu(Log);

type Entry = (i32, HashMap<&'static str, Value<'static>>, Vec<Value<'static>>);

fn entry(id: i32, label: &'static str, inside: Vec<Entry>) -> Entry {
    let mut about = HashMap::from([("label", label.into())]);
    if !inside.is_empty() {
        about.insert("children-display", "submenu".into());
    }
    (id, about, inside.into_iter().map(Value::new).collect())
}

#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    fn get_layout(&self, parent: i32, _depth: i32, _names: Vec<String>) -> (u32, Entry) {
        let file = || entry(1, "_File", vec![entry(2, "_Open", Vec::new()), entry(3, "_Quit", Vec::new())]);
        (1, if parent == 0 { entry(0, "", vec![file(), entry(4, "_Help", Vec::new())]) } else { file() })
    }

    fn about_to_show(&self, _id: i32) -> bool { false }

    fn event(&self, id: i32, what: String, _data: Value<'_>, _time: u32) { self.0.lock().expect("log").push(format!("program: {id} {what}")); }

    #[zbus(property)]
    fn version(&self) -> u32 { 3 }
}

struct Side {
    world: World,
    bus: Connection,
    log: Log,
    view: Option<Connection>,
    programs: Vec<Option<Connection>>,
    /// Names from the bus, and which program had them.
    known: BTreeMap<String, String>,
    x: RustConnection,
    server: Child,
    windows: Vec<u32>,
}

impl Drop for Side {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

#[derive(Clone, Debug)]
enum Step {
    View(bool),
    /// Which program, which window, and where its menu is.
    Register(usize, usize, &'static str),
    Unregister(usize, usize),
    /// The program wants this entry to open.
    Wish(usize, &'static str, i32),
    /// The compositor doesn't know the place.
    Somewhere((i32, i32), usize, &'static str, i32),
    Reconfigure,
    End(usize),
}

fn steps(random: &mut Random) -> Vec<Step> {
    let mut all = vec![Step::Register(0, 0, PATHS[0]), Step::View(true)];
    all.extend((0..60).map(|_| {
        let (who, window, path) = (random.below(3) as usize, random.below(WINDOWS.into()) as usize, random.one(&PATHS));
        match random.below(14) {
            0 => Step::View(random.below(3) > 0),
            1..=5 => Step::Register(who, window, path),
            6 | 7 => Step::Unregister(who, window),
            8 | 9 => Step::Wish(who, path, random.below(5) as i32),
            10 => Step::Somewhere(random.one(&[(-1, -1), (-1, 40), (40, -1)]), who, path, random.below(5) as i32),
            11 => Step::Reconfigure,
            _ => Step::End(who),
        }
    }));
    all
}

/// What there is to know: the menu of each window, what the windows themselves say, and what was announced.
#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    registrar: bool,
    menus: Vec<String>,
    marks: Vec<String>,
    log: Vec<String>,
}

impl Side {
    fn new(program: &str) -> Result<Self> {
        let _ = symlink("saphirre-menu-window", "/work/target/release/menu-window");
        let mut world = world(program)?;
        let mut server = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", "320x240x24", "-nolisten", "tcp", "-noreset"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let mut number = String::new();
        BufReader::new(server.stdout.take().context("no output")?).read_line(&mut number)?;
        let display = format!(":{}", number.trim());
        world.variables.push(("DISPLAY".into(), display.clone()));
        let (x, _) = x11rb::connect(Some(&display))?;
        let mut windows = Vec::new();
        for _ in 0..WINDOWS {
            let window = x.generate_id()?;
            x.create_window(x11rb::COPY_DEPTH_FROM_PARENT, window, x.setup().roots[0].root, 0, 0, 9, 9, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new())?.check()?;
            windows.push(window);
        }
        let bus = begin(&mut world, program)?;
        let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).path(PATH)?.interface(NAME)?.build();
        let log = listen(&bus, rule, |m| {
            let what = m.header().member().map(|m| m.to_string()).unwrap_or_default();
            let body = m.body();
            match &*what {
                "showRequest" => format!("{what} {:?}", body.deserialize::<(String, OwnedObjectPath, i32)>()),
                "reconfigured" => what,
                _ => format!("{what} {:?}", body.deserialize::<(String, OwnedObjectPath)>()),
            }
        })?;
        Ok(Self { world, bus, log, view: None, programs: vec![None, None, None], known: BTreeMap::new(), x, server, windows })
    }

    fn program(&mut self, i: usize) -> Result<Connection> {
        if self.programs[i].is_none() {
            let mut new = connection::Builder::address(&*self.world.session.address)?;
            for path in PATHS {
                new = new.serve_at(path, Menu(self.log.clone()))?;
            }
            let new = new.build()?;
            self.known.insert(new.unique_name().context("no name")?.to_string(), format!("<{i}:{}>", self.known.len()));
            self.programs[i] = Some(new);
        }
        self.programs[i].clone().context("gone")
    }

    fn plain(&self, text: &str) -> String {
        // The longest first, so that `:1.10` isn't taken for `:1.1`.
        let mut names: Vec<_> = self.known.iter().collect();
        names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
        names.into_iter().fold(text.to_owned(), |t, (name, plain)| t.replace(name, plain))
    }

    /// KDE's says nothing at all about a window that it doesn't know. So this asks for something else at the end, and
    /// what hasn't come until then won't come.
    fn menus(&self) -> Result<Vec<String>> {
        let bus = self.world.session.connect()?;
        let answers = MessageIterator::from(&bus);
        let ask = |method: &str, window: u32| -> Result<_> {
            let call = Message::method_call(LIST, method)?.destination(REGISTRAR)?.interface(REGISTRAR)?.build(&window)?;
            bus.send(&call)?;
            Ok(call.primary_header().serial_num())
        };
        let asked = self.windows.iter().map(|w| ask("GetMenuForWindow", *w)).collect::<Result<Vec<_>>>()?;
        let last = ask("UnregisterWindow", 0)?;
        let mut menus = vec![NOTHING.to_owned(); asked.len()];
        for answer in answers {
            let answer = answer?;
            let to = answer.header().reply_serial();
            if to == Some(last) {
                break;
            }
            if let Some(at) = asked.iter().position(|a| Some(*a) == to) {
                menus[at] = self.plain(&format!("{:?}", answer.body().deserialize::<(String, OwnedObjectPath)>()?));
            }
        }
        Ok(menus)
    }

    fn state(&self) -> Result<State> {
        let registrar = DBusProxy::new(&self.bus)?.name_has_owner(REGISTRAR.try_into()?)?;
        let menus = if registrar { self.menus()? } else { Vec::new() };
        let mut marks = Vec::new();
        for window in &self.windows {
            for name in ["_KDE_NET_WM_APPMENU_SERVICE_NAME", "_KDE_NET_WM_APPMENU_OBJECT_PATH"] {
                let name = self.x.intern_atom(false, name.as_bytes())?.reply()?.atom;
                let text = self.x.get_property(false, *window, name, AtomEnum::STRING, 0, 1000)?.reply()?.value;
                marks.push(self.plain(&String::from_utf8(text)?));
            }
        }
        let log = self.log.lock().expect("log").iter().map(|l| self.plain(l)).collect();
        Ok(State { registrar, menus, marks, log })
    }

    fn show(&mut self, x: i32, y: i32, who: usize, path: &str, id: i32) -> Result<()> {
        let program = self.program(who)?;
        let name = program.unique_name().context("no name")?.to_string();
        self.bus.call_method(Some(NAME), PATH, Some(NAME), "showMenu", &(x, y, name, ObjectPath::try_from(path)?, id))?;
        Ok(())
    }

    fn view(&mut self, on: bool) -> Result<()> {
        if on != self.view.is_some() {
            self.view = if on { Some(connection::Builder::address(&*self.world.session.address)?.name(VIEW)?.build()?) } else { None };
        }
        let names = DBusProxy::new(&self.bus)?;
        settled(|| Ok(names.name_has_owner(REGISTRAR.try_into()?)?), Some(&on)).map(|_| ())
    }

    fn step(&mut self, step: &Step) -> Result<()> {
        match step {
            Step::View(on) => self.view(*on)?,
            Step::Register(who, window, path) => {
                let (program, window) = (self.program(*who)?, self.windows[*window]);
                // Nobody may be there.
                let _ = program.call_method(Some(REGISTRAR), LIST, Some(REGISTRAR), "RegisterWindow", &(window, ObjectPath::try_from(*path)?));
            }
            Step::Unregister(who, window) => {
                let (program, window) = (self.program(*who)?, self.windows[*window]);
                let _ = program.call_method(Some(REGISTRAR), LIST, Some(REGISTRAR), "UnregisterWindow", &window);
            }
            Step::Wish(who, path, id) => self.program(*who)?.emit_signal(None::<&str>, *path, "com.canonical.dbusmenu", "ItemActivationRequested", &(*id, 0u32))?,
            Step::Somewhere((x, y), who, path, id) => self.show(*x, *y, *who, path, *id)?,
            Step::Reconfigure => drop(self.bus.call_method(Some(NAME), PATH, Some(NAME), "reconfigure", &())?),
            Step::End(who) => {
                if let Some(program) = self.programs[*who].take() {
                    program.close()?;
                }
            }
        }
        Ok(())
    }
}

/// KDE's forgets only one window of a program that has ended. The others keep a menu that isn't there any more.
fn excused(theirs: &State, there: &[String]) -> State {
    let mut state = theirs.clone();
    for menu in &mut state.menus {
        if menu.contains('<') && !there.iter().any(|t| menu.contains(&**t)) {
            *menu = NOTHING.into();
        }
    }
    state
}

const NOTHING: &str = "(\"\", OwnedObjectPath(ObjectPath(\"/\")))";

#[test]
#[ignore = "needs KDE's program"]
fn same_menu_bars() -> Result<()> {
    let one = |seed: u64| -> Result<[usize; 2]> {
        let steps = steps(&mut Random(seed));
        let (mut theirs, mut ours) = (Side::new(PROGRAMS[0])?, Side::new(PROGRAMS[1])?);
        ensure!(interface(&theirs.bus, NAME, PATH)? == interface(&ours.bus, NAME, PATH)?);
        let mut forgotten = 0;
        for (i, step) in steps.iter().enumerate() {
            theirs.step(step)?;
            ours.step(step)?;
            let there: Vec<_> = theirs.programs.iter().flatten().filter_map(|p| theirs.known.get(p.unique_name()?.as_str()).cloned()).collect();
            let seen = settled(|| theirs.state(), None)?;
            let wanted = excused(&seen, &there);
            forgotten += usize::from(wanted != seen);
            let got = settled(|| ours.state(), Some(&wanted))?;
            ensure!(wanted == got, "seed {seed}, step {i}, {step:?}:\n{wanted:#?}\n{got:#?}");
        }
        theirs.view(true)?;
        ours.view(true)?;
        ensure!(interface(&theirs.bus, REGISTRAR, LIST)? == interface(&ours.bus, REGISTRAR, LIST)?);
        let said = ours.log.lock().expect("log").len();
        Ok([said, forgotten])
    };
    let results: Vec<_> = thread::scope(|s| (1..=6).map(|seed| s.spawn(move || one(seed))).collect::<Vec<_>>().into_iter().map(|t| t.join().expect("side")).collect());
    let mut sum = [0; 2];
    for r in results {
        let r = r?;
        sum = [sum[0] + r[0], sum[1] + r[1]];
    }
    println!("6 sessions, 372 steps, {} signals, 0 differ; {} times KDE's had not forgotten a program that was gone", sum[0], sum[1]);
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_popups() -> Result<()> {
    let mut seen = Vec::new();
    for program in PROGRAMS {
        let mut side = Side::new(program)?;
        // Nobody wants menus yet.
        side.show(50, 50, 0, PATHS[0], 0)?;
        thread::sleep(Duration::from_millis(300));
        ensure!(side.state()?.log.is_empty());
        side.view(true)?;
        let mut parts = Vec::new();
        for id in [0, 1, 4, 99] {
            for wanted in ["menuShown", "menuHidden"] {
                side.show(50, 50, 0, PATHS[0], id)?;
                settled(|| Ok(side.state()?.log.iter().any(|l| l.starts_with(wanted))), Some(&true))?;
                thread::sleep(Duration::from_millis(300));
                let mut log = side.state()?.log;
                // The menu says it to the program, and the signal goes to everybody. Nobody can see in which order.
                log.sort();
                if program == PROGRAMS[0] {
                    // KDE's says some things twice.
                    log.dedup();
                }
                parts.push(log);
                side.log.lock().expect("log").clear();
            }
        }
        let said = side.world.end();
        seen.push((parts, said));
    }
    ensure!(seen[0].0 == seen[1].0, "{seen:#?}");
    Ok(())
}

/// The menu's window hangs and reads nothing. Everybody else can go on, and once it's gone, nothing is left of it. Only ours.
#[test]
#[ignore = "needs the finished system"]
fn window_that_hangs() -> Result<()> {
    let folder = std::env::temp_dir().join("window-that-hangs");
    fs::create_dir_all(&folder)?;
    let (program, window) = (folder.join("modules"), folder.join("menu-window"));
    fs::copy(PROGRAMS[1], &program)?;
    fs::write(&window, "#!/bin/sh\necho $$ >> \"$0.log\"\nexec sleep 1000\n")?;
    fs::set_permissions(&window, fs::Permissions::from_mode(0o755))?;
    let mut side = Side::new(program.to_str().context("a strange folder")?)?;
    side.view(true)?;
    // That's more than its pipe can hold.
    (0..3000).try_for_each(|_| side.show(50, 50, 0, PATHS[0], 1))?;
    let log = || fs::read_to_string(folder.join("menu-window.log")).unwrap_or_default();
    ensure!(settled(|| Ok(log().lines().count()), Some(&2))? == 2, "{:?}", log());
    for number in log().lines() {
        ensure!(Command::new("kill").arg(number).status()?.success());
        ensure!(!settled(|| Ok(std::path::Path::new("/proc").join(number).exists()), Some(&false))?, "nobody waits for its end");
    }
    fs::remove_dir_all(folder)?;
    Ok(())
}
