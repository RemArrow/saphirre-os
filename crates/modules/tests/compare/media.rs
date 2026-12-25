// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The keys for music and videos, with players in processes of their own: Plasma's extension for browsers says for
//! which process it speaks.
use super::{Log, PROGRAMS, begin, settled, world};
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::collections::HashMap;
use std::env;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;
use zbus::blocking::{Connection, MessageIterator, connection};
use zbus::message::Type;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Message, interface};

const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";
const NAMES: [&str; 5] = ["vlc", "firefox.instance_1_52", "plasma-browser-integration", "spotify", "odd"];
const BROWSER: usize = 1;
const EXTENSION: usize = 2;
const KEYS: [&str; 12] = ["playpausemedia", "nextmedia", "previousmedia", "seekforwardmedia", "seekbackwardmedia", "seekforwardmedialong", "seekbackwardmedialong", "stopmedia", "pausemedia", "playmedia", "mediavolumeup", "mediavolumedown"];

type Properties = HashMap<String, OwnedValue>;

/// One player. It does what the test tells it over the bus, and remembers what others want.
#[test]
#[ignore = "the others start it"]
fn player() -> Result<()> {
    let Ok(name) = env::var("PLAYER") else { return Ok(()) };
    let bus = connection::Builder::session()?.build()?;
    let messages = MessageIterator::from(&bus);
    bus.request_name(format!("test.{}", name.replace(['.', '-'], "_")))?;
    let none = Properties::new();
    let (mut all, mut log, mut asked, mut refuse) = (HashMap::<String, Properties>::new(), Vec::new(), 0u32, false);
    for message in messages {
        let message = message?;
        let (header, body) = (message.header(), message.body());
        if message.message_type() != Type::MethodCall {
            continue;
        }
        let tell = |interface: &str, changes: &Properties, unknown: &[String]| bus.emit_signal(None::<&str>, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", &(interface, changes, unknown));
        match header.member().context("no member")?.as_str() {
            "GetAll" => {
                asked += 1;
                bus.reply(&header, &all.entry(body.deserialize()?).or_default())?;
            }
            // KDE's wants to know the position, but only the panel shows it.
            "Get" => bus.reply(&header, &Value::from(0i64))?,
            "Set" => {
                let (interface, key, value): (String, String, OwnedValue) = body.deserialize()?;
                log.push(format!("{key} = {:?}", *value));
                if refuse {
                    bus.reply_error(&header, "org.example.No", &"no")?;
                } else {
                    let changes = HashMap::from([(key, value)]);
                    tell(&interface, &changes, &[])?;
                    all.entry(interface).or_default().extend(changes);
                    bus.reply(&header, &())?;
                }
            }
            "Change" => {
                let (interface, changes, unknown, quiet): (String, Properties, Vec<String>, bool) = body.deserialize()?;
                if !quiet {
                    tell(&interface, if unknown.is_empty() { &changes } else { &none }, &unknown)?;
                }
                all.entry(interface).or_default().extend(changes);
                bus.reply(&header, &())?;
            }
            "Refuse" => {
                refuse = body.deserialize()?;
                bus.reply(&header, &())?;
            }
            "Come" => {
                bus.request_name(format!("{ROOT}.{name}"))?;
                bus.reply(&header, &())?;
            }
            "Go" => {
                bus.release_name(format!("{ROOT}.{name}"))?;
                all.clear();
                bus.reply(&header, &())?;
            }
            "Log" => bus.reply(&header, &(std::mem::take(&mut log), asked))?,
            "Seek" => log.push(format!("Seek {}", body.deserialize::<i64>()?)),
            other => log.push(other.to_owned()),
        }
    }
    Ok(())
}

/// The part of the window manager that knows the keys.
pub struct Manager(pub Log);

#[interface(name = "org.kde.KGlobalAccel")]
impl Manager {
    #[zbus(name = "doRegister")]
    fn register(&self, action: Vec<String>) { self.0.lock().expect("log").push(format!("register {action:?}")); }

    #[zbus(name = "setShortcutKeys")]
    fn set(&self, action: Vec<String>, keys: Vec<(Vec<i32>,)>, flags: u32) -> Vec<(Vec<i32>,)> {
        self.0.lock().expect("log").push(format!("set {action:?} {keys:x?} {flags}"));
        keys
    }

    #[zbus(name = "getComponent")]
    fn component(&self, name: &str) -> OwnedObjectPath { OwnedObjectPath::try_from(format!("/component/{name}")).expect("path") }
}

struct Panel(Log);

#[interface(name = "org.kde.osdService")]
impl Panel {
    #[zbus(name = "mediaPlayerVolumeChanged")]
    fn volume(&self, percent: i32, name: String, icon: String) { self.0.lock().expect("log").push(format!("panel: {percent} {name:?} {icon:?}")); }
}

struct Stage {
    world: World,
    bus: Connection,
    manager: Connection,
    registered: Log,
    panel: Log,
    _panel: Connection,
    players: Vec<Child>,
}

impl Drop for Stage {
    fn drop(&mut self) {
        for p in &mut self.players {
            let _ = p.kill();
            let _ = p.wait();
        }
    }
}

#[derive(Clone, Debug)]
enum Step {
    Come(usize, Vec<(&'static str, &'static str, What)>),
    Go(usize),
    Change(usize, Vec<(&'static str, &'static str, What)>),
    /// It only says that these are not as before.
    Unknown(usize, Vec<(&'static str, &'static str, What)>),
    Refuse(usize, bool),
}

#[derive(Clone, Debug)]
enum What {
    Text(&'static str),
    Yes(bool),
    Number(f64),
    /// Whom it speaks for.
    Process(usize),
}

impl Stage {
    fn new(program: &str) -> Result<Self> {
        let mut world = world(program)?;
        for (id, icon) in [("vlc", "Icon=vlc-icon"), ("spotify", "Name=Without")] {
            world.write(&format!("home/.local/share/applications/{id}.desktop"), &format!("[Desktop Entry]\nType=Application\nExec=true\n{icon}\n"))?;
        }
        let (registered, panel) = (Log::default(), Log::default());
        let on = |name: &str| connection::Builder::address(&*world.session.address)?.name(name.to_owned());
        let manager = on("org.kde.kglobalaccel")?.serve_at("/kglobalaccel", Manager(registered.clone()))?.build()?;
        let shell = on("org.kde.plasmashell")?.serve_at("/org/kde/osdService", Panel(panel.clone()))?.build()?;
        let bus = begin(&mut world, program)?;
        let start = |name: &&str| {
            let mut c = Command::new(env::current_exe()?);
            c.args(["media::player", "--exact", "--ignored", "--nocapture"]).env("PLAYER", name).env("DBUS_SESSION_BUS_ADDRESS", &world.session.address);
            Ok(c.stdin(Stdio::null()).stdout(Stdio::null()).spawn()?)
        };
        let players = NAMES.iter().map(start).collect::<Result<_>>()?;
        let stage = Self { bus, manager, registered, panel, _panel: shell, players, world };
        for i in 0..NAMES.len() {
            for _ in 0..500 {
                if stage.tell(i, "Log", &()).is_ok() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        Ok(stage)
    }

    fn tell(&self, i: usize, method: &str, what: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Result<Message> {
        Ok(self.bus.call_method(Some(format!("test.{}", NAMES[i].replace(['.', '-'], "_"))), "/test", Some("test.Player"), method, what)?)
    }

    fn change(&self, i: usize, what: &[(&str, &str, What)], unknown: bool, quiet: bool) -> Result<()> {
        for interface in [ROOT, PLAYER] {
            let mut all: HashMap<&str, Value> = HashMap::new();
            for (_, key, value) in what.iter().filter(|(place, ..)| *place == interface) {
                all.insert(key, match value {
                    What::Text(t) => Value::from(*t),
                    What::Yes(b) => Value::from(*b),
                    What::Number(n) => Value::from(*n),
                    What::Process(p) => Value::from(HashMap::from([("kde:pid", Value::from(self.players[*p].id())), ("xesam:title", "A song".into())])),
                });
            }
            let names: Vec<_> = all.keys().filter(|_| unknown).map(|k| (*k).to_owned()).collect();
            if !all.is_empty() {
                self.tell(i, "Change", &(interface, all, names, quiet))?;
            }
        }
        Ok(())
    }

    fn step(&self, step: &Step) -> Result<()> {
        match step {
            Step::Come(i, what) => {
                self.change(*i, what, false, true)?;
                self.tell(*i, "Come", &())?;
            }
            Step::Go(i) => drop(self.tell(*i, "Go", &())?),
            Step::Change(i, what) => self.change(*i, what, false, false)?,
            Step::Unknown(i, what) => self.change(*i, what, true, false)?,
            Step::Refuse(i, no) => drop(self.tell(*i, "Refuse", no)?),
        }
        // Until nobody asks it about anything any more.
        let asked = || (0..NAMES.len()).map(|i| Ok(self.tell(i, "Log", &())?.body().deserialize::<(Vec<String>, u32)>()?.1)).collect::<Result<Vec<_>>>();
        settled(asked, None).map(|_| ())
    }

    fn press(&self, key: &str, held: bool, wanted: Option<&Vec<String>>) -> Result<Vec<String>> {
        let signal = if held { "globalShortcutRepeated" } else { "globalShortcutPressed" };
        self.manager.emit_signal(None::<&str>, "/component/mediacontrol", "org.kde.kglobalaccel.Component", signal, &("mediacontrol", key, 0i64))?;
        let mut seen: Vec<Vec<String>> = vec![Vec::new(); NAMES.len()];
        let look = || {
            for (i, seen) in seen.iter_mut().enumerate() {
                let (new, _): (Vec<String>, u32) = self.tell(i, "Log", &())?.body().deserialize()?;
                seen.extend(new.into_iter().map(|l| format!("{}: {l}", NAMES[i])));
            }
            let mut all = seen.concat();
            all.extend(self.panel.lock().expect("log").iter().cloned());
            Ok(all)
        };
        let all = settled(look, wanted);
        self.panel.lock().expect("log").clear();
        all
    }
}

fn some(random: &mut Random, i: usize, all: bool) -> Vec<(&'static str, &'static str, What)> {
    const CAN: [&str; 6] = ["CanControl", "CanPlay", "CanPause", "CanSeek", "CanGoNext", "CanGoPrevious"];
    let mut out = Vec::new();
    let mut maybe = |random: &mut Random, place, key, what| if all || random.below(3) == 0 { out.push((place, key, what)) };
    let status = random.one(&["Playing", "Paused", "Paused", "Stopped", "Dancing"]);
    maybe(random, PLAYER, "PlaybackStatus", What::Text(status));
    let volume = random.one(&[0., 0.02, 0.5, 0.97, 1., 1.3]);
    maybe(random, PLAYER, "Volume", What::Number(volume));
    for can in CAN {
        let yes = random.below(6) > 0;
        maybe(random, PLAYER, can, What::Yes(yes));
    }
    if all {
        // Those without a name don't count.
        out.extend((i != 4 || random.below(2) == 0).then_some((ROOT, "Identity", What::Text(NAMES[i]))));
        out.push((ROOT, "DesktopEntry", What::Text(NAMES[i])));
    }
    if i == EXTENSION && random.below(2) == 0 {
        out.push((PLAYER, "Metadata", What::Process(BROWSER)));
    }
    out
}

fn steps(random: &mut Random) -> Vec<(Step, &'static str, bool)> {
    let mut there = [false; NAMES.len()];
    (0..70).map(|_| {
        let i = random.below(NAMES.len() as u64) as usize;
        let step = match random.below(10) {
            _ if !there[i] => {
                there[i] = true;
                Step::Come(i, some(random, i, true))
            }
            0 => {
                there[i] = false;
                Step::Go(i)
            }
            1 => Step::Unknown(i, some(random, i, false)),
            2 => Step::Refuse(i, random.below(2) == 0),
            _ => Step::Change(i, some(random, i, false)),
        };
        (step, random.one(&KEYS), random.below(4) == 0)
    }).collect()
}

#[test]
#[ignore = "needs KDE's program"]
fn same_media_keys() -> Result<()> {
    let round = |seed: u64| -> Result<(usize, usize)> {
        let steps = steps(&mut Random(0x6d65_6469 + seed * 7919));
        let mut wanted: Vec<Vec<String>> = Vec::new();
        for program in PROGRAMS {
            let stage = Stage::new(program)?;
            for (n, (step, key, held)) in steps.iter().enumerate() {
                stage.step(step)?;
                let seen = stage.press(key, *held, wanted.get(n))?;
                if program == PROGRAMS[0] {
                    wanted.push(seen);
                } else {
                    ensure!(seen == wanted[n], "round {seed}, step {n} {step:?}, then {key} {held}:\n{seen:?}\n{:?}", wanted[n]);
                }
            }
        }
        Ok((steps.len(), wanted.iter().filter(|w| !w.is_empty()).count()))
    };
    let results: Vec<_> = thread::scope(|s| (0..12).map(|seed| s.spawn(move || round(seed))).collect::<Vec<_>>().into_iter().map(|t| t.join().expect("round")).collect());
    let mut sum = (0, 0);
    for r in results {
        let (steps, orders) = r?;
        sum = (sum.0 + steps, sum.1 + orders);
    }
    println!("{} keys pressed, {} did something, 0 differ", sum.0, sum.1);
    ensure!(sum.1 * 3 > sum.0, "too little happened");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_keys() -> Result<()> {
    let mut both = Vec::new();
    for program in PROGRAMS {
        let stage = Stage::new(program)?;
        // There are other keys, too.
        let get = || Ok(stage.registered.lock().expect("log").iter().filter(|l| l.contains("\"mediacontrol\"")).cloned().collect::<Vec<_>>());
        let mut seen = vec![settled(get, None)?];
        // The window manager starts again.
        stage.registered.lock().expect("log").clear();
        stage.manager.release_name("org.kde.kglobalaccel")?;
        thread::sleep(Duration::from_millis(50));
        stage.manager.request_name("org.kde.kglobalaccel")?;
        thread::sleep(Duration::from_millis(300));
        // KDE's goes through them in no order.
        let mut again = settled(get, None)?;
        again.sort();
        seen.push(again);
        ensure!(stage.world.folder.exists());
        both.push(seen);
    }
    ensure!(both[0][0].len() == 36 && both[0][1].len() == 24, "{both:#?}");
    assert_eq!(both[0], both[1]);
    Ok(())
}
