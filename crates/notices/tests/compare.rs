// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our server for notifications and jobs next to the two that are inside KDE's plasmashell. Theirs run in a program
//! without windows (tests/services/notices.cpp), with the same lists that the popups and the history show. Made-up
//! programs say the same to both, and hear what each of them answers. Only for tests/services/compare.sh.
//!
//! Left out or made the same on purpose, because ours is different there (the limits and the rest are in docs/PORTING.md):
//! - Watchers get the text without what isn't allowed in it (`notices::same`), and the page that KDE's puts around a text
//!   makes no difference.
//! - Numbers of our jobs begin elsewhere (`same_numbers`), and jobs of a program that ends can end in any order in KDE's.
//! - The order in which a program hears about jobs and about "Do not disturb" after a change of the settings (`Pair::same`).
//! - What only one of the two lists says (`notices::ASIDE`), and what KDE's list says about every job although no job has
//!   it (`NO_JOB_HAS`).
//! - Where KDE's is wrong, the random sequences don't go (see `shell::better_than_kde`): a second wish of a program not to
//!   be disturbed that ends first, and a number that is used again right after its notification was closed.
//! - What goes to the task bar (`com.canonical.Unity`) stays KDE's.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World, limit};
use serde::Serialize;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;
use std::fs;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};
use zbus::Message;
use zbus::blocking::{Connection, MessageIterator, fdo::DBusProxy};
use zbus::message::Type;
use zbus::zvariant::{DynamicType, OwnedValue, Structure, Value};

#[path = "compare/jobs.rs"]
mod jobs;
#[path = "compare/limits.rs"]
mod limits;
#[path = "compare/notices.rs"]
mod notices;
#[path = "compare/shell.rs"]
mod shell;
#[path = "compare/texts.rs"]
mod texts;

const OURS: &str = "/work/target/release/saphirre-notices";
const NAMES: &str = "/work/target/release/libsaphirre_panel_names.so";
const PANEL: &str = "/tmp/panel";
const SERVICE: &str = "org.freedesktop.Notifications";
const NOTICES: &str = "/org/freedesktop/Notifications";
const OWN: [&str; 2] = ["/org/saphirre/Notices", "org.saphirre.Notices1"];

/// Builds KDE's part.
fn prepare() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let flags = Command::new("pkg-config").args(["--cflags", "--libs", "Qt6Gui", "Qt6DBus", "Qt6Qml"]).output().expect("pkg-config");
        let flags = String::from_utf8_lossy(&flags.stdout).into_owned();
        let kde = ["-I/usr/include/KF6/KConfig", "-I/usr/include/KF6/KConfigCore", "-lnotificationmanager"];
        let built = Command::new("g++").args(["-O1", "-fPIC", "-o", PANEL, "/src/tests/services/notices.cpp"]).args(flags.split_whitespace()).args(kde).status();
        assert!(built.is_ok_and(|b| b.success()), "KDE's part can't be built");
        let _ = Command::new("localedef").args(["-i", "de_DE", "-f", "UTF-8", "de_DE.UTF-8"]).output();
    });
}

/// They all run at the same time.
fn hurry() { limit(Duration::from_secs(1500)); }

fn seed() -> u64 { std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1) }

/// Made-up programs, or what happens on the bus because of one
struct Program {
    bus: Connection,
    all: MessageIterator,
}

impl Program {
    fn new(world: &World) -> Result<Self> { Self::with(world.session.connect()?) }

    fn with(bus: Connection) -> Result<Self> {
        bus.inner().clone().set_max_queued(10_000);
        let all = MessageIterator::from(&bus);
        let names = DBusProxy::new(&bus)?;
        for rule in [format!("type='signal',path='{NOTICES}'"), "type='signal',path='/JobViewServer'".into(), "type='signal',path_namespace='/org/kde/notificationmanager'".into()] {
            names.add_match_rule(rule.as_str().try_into()?)?;
        }
        Ok(Self { bus, all })
    }

    /// Everything it hears until the answer has come, and the answer
    fn call(&mut self, to: [&str; 3], method: &str, what: &(impl Serialize + DynamicType)) -> Result<(Vec<Message>, Message)> {
        let mut call = Message::method_call(to[1], method)?.destination(to[0])?;
        if !to[2].is_empty() {
            call = call.interface(to[2])?;
        }
        let call = call.build(what)?;
        self.bus.send(&call)?;
        let mut before = Vec::new();
        loop {
            let message = self.all.next().context("the bus is gone")??;
            if message.header().reply_serial() == Some(call.primary_header().serial_num()) {
                return Ok((before, message));
            }
            before.push(message);
        }
    }
}

/// Numbers of our jobs begin elsewhere.
fn same_numbers(text: &str) -> String {
    let mut parts = text.split("JobView_");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let len = part.find(|c: char| !c.is_ascii_digit()).unwrap_or(part.len());
        let number: u64 = part[..len].parse().unwrap_or(0);
        out += &format!("JobView_{}{}", number % 1_000_000, &part[len..]);
    }
    out
}

/// A message in one line. Nothing if it is about the bus itself, or if it is for the bars in the panel, which stay KDE's.
fn told(message: &Message) -> Option<String> {
    let header = message.header();
    if header.sender().is_some_and(|s| s == "org.freedesktop.DBus") || header.interface().is_some_and(|i| i.starts_with("com.canonical.Unity")) {
        return None;
    }
    let body = message.body();
    let what = if body.signature() == &zbus::zvariant::Signature::Unit { "[]".into() } else { body.deserialize::<Structure>().map_or_else(|e| e.to_string(), |s| s.fields().iter().map(plain).collect::<Json>().to_string()) };
    let member = header.member().map(ToString::to_string).unwrap_or_default();
    // Everybody makes another one.
    let what = if member == "ActivationToken" { what.split(',').next().unwrap_or_default().to_owned() } else { what };
    Some(same_numbers(&match message.message_type() {
        Type::Error => format!("no: {}", header.error_name().map(ToString::to_string).unwrap_or_default()),
        Type::MethodReturn => format!("yes: {what}"),
        kind => format!("{kind:?} {} {} {member} {what}", header.path().map(ToString::to_string).unwrap_or_default(), header.interface().map(ToString::to_string).unwrap_or_default()),
    }))
}

fn plain(value: &Value) -> Json {
    match value {
        Value::U8(v) => (*v).into(),
        Value::Bool(v) => (*v).into(),
        Value::I16(v) => (*v).into(),
        Value::U16(v) => (*v).into(),
        Value::I32(v) => (*v).into(),
        Value::U32(v) => (*v).into(),
        Value::I64(v) => (*v).into(),
        Value::U64(v) => (*v).into(),
        Value::F64(v) => (*v).into(),
        Value::Str(v) => v.as_str().into(),
        Value::ObjectPath(v) => v.as_str().into(),
        Value::Signature(v) => v.to_string().into(),
        Value::Value(v) => plain(v),
        Value::Array(v) => v.iter().map(plain).collect(),
        Value::Dict(v) => v.iter().map(|(k, v)| (plain(k).as_str().unwrap_or("?").to_owned(), plain(v))).collect::<Map<_, _>>().into(),
        Value::Structure(v) => v.fields().iter().map(plain).collect(),
        _ => "?".into(),
    }
}

type Rows = BTreeMap<String, Json>;

/// One of the two, with its own world and the same made-up programs
struct Side {
    world: World,
    programs: Vec<Program>,
    /// Somebody who looks at what people see
    eye: Program,
    /// A panel of its own next to ours
    panel: Option<Child>,
    /// Its connection. Programs hear what it says to ours, too, but they look who says it.
    aside: String,
    is_ours: bool,
}

impl Drop for Side {
    fn drop(&mut self) { self.end_panel(); }
}

impl Side {
    /// `prepare` fills the home folder and the settings.
    fn new(is_ours: bool, prepare: &dyn Fn(&World) -> Result<()>) -> Result<Self> {
        self::prepare();
        let mut world = World::new("Europe/Vienna")?;
        world.variables.push(("QT_QPA_PLATFORM".into(), "offscreen".into()));
        world.variables.push(("XDG_RUNTIME_DIR".into(), world.folder.display().to_string()));
        fs::create_dir_all(world.folder.join("home/.local/share/applications"))?;
        fs::create_dir_all(world.folder.join("home/.local/share/knotifications6"))?;
        prepare(&world)?;
        drop(world.start(if is_ours { OURS } else { PANEL }, if is_ours { "org.kde.kuiserver" } else { "test.Panel" })?);
        Ok(Self { eye: Program::with(world.session.connect()?)?, programs: Vec::new(), panel: None, aside: String::new(), is_ours, world })
    }

    fn has_panel(&self) -> bool { !self.is_ours || self.panel.is_some() }

    /// The one that ours feeds
    fn start_panel(&mut self) -> Result<()> {
        let mut panel = self.world.command(PANEL);
        self.panel = Some(panel.env("LD_PRELOAD", format!("{NAMES}:/tmp/clock.so")).stderr(fs::File::create(self.world.folder.join("panel"))?).spawn()?);
        let names = DBusProxy::new(&self.eye.bus)?;
        eventually("the panel starts", || Ok(names.name_has_owner("test.Panel".try_into()?)?.then_some(())))?;
        let owner = names.get_name_owner("test.Panel".try_into()?)?;
        self.aside = owner.to_string();
        ensure!(names.get_name_owner("org.saphirre.panel.Notifications".try_into()?)? == owner && names.get_name_owner(SERVICE.try_into()?)? != owner, "the names of the panel");
        Ok(())
    }

    fn end_panel(&mut self) {
        if let Some(mut panel) = self.panel.take() {
            let _ = panel.kill();
            let _ = panel.wait();
        }
    }

    fn told(&self, all: &[Message]) -> Vec<String> { all.iter().filter(|m| m.header().sender().is_none_or(|s| *s != *self.aside)).filter_map(told).collect() }

    /// Whatever everybody has heard until now
    fn heard(&mut self) -> Result<Vec<Vec<String>>> {
        let all = self.programs.iter_mut().map(|p| Ok(p.call([SERVICE, NOTICES, SERVICE], "GetServerInformation", &())?.0)).collect::<Result<Vec<_>>>()?;
        Ok(all.iter().map(|all| self.told(all)).collect())
    }

    /// Lets one program say something. The answer is the last one of what it hears.
    fn say(&mut self, who: usize, to: [&str; 3], method: &str, what: &(impl Serialize + DynamicType)) -> Result<Vec<Vec<String>>> {
        let (mut before, answer) = self.programs[who].call(to, method, what)?;
        before.push(answer);
        let mut all: Vec<_> = (0..self.programs.len()).map(|_| Vec::new()).collect();
        all[who] = self.told(&before);
        for (all, more) in all.iter_mut().zip(self.heard()?) {
            all.extend(more);
        }
        Ok(all)
    }

    /// What a person does
    fn act(&mut self, what: &str, id: u32, text: &str) -> Result<()> {
        if self.has_panel() {
            let to = ["test.Panel", "/Panel", ""];
            self.eye.call(to, "Do", &(what, id, text))?;
            return Ok(());
        }
        let to = [SERVICE, OWN[0], OWN[1]];
        // Jobs of ours begin later.
        let job = id + 1_000_000;
        let answer = match what {
            "expire" => self.eye.call(to, "Expire", &id)?,
            "close" => self.eye.call(to, "Dismiss", &id)?,
            "invoke" => self.eye.call(to, "Invoke", &(id, if text.is_empty() { "default" } else { text }, ""))?,
            "reply" => self.eye.call(to, "Reply", &(id, text))?,
            "suspend" => self.eye.call(to, "Suspend", &job)?,
            "resume" => self.eye.call(to, "Resume", &job)?,
            _ => self.eye.call(to, "Cancel", &job)?,
        };
        ensure!(answer.1.message_type() == Type::MethodReturn, "{what}: {:?}", told(&answer.1));
        Ok(())
    }

    /// What people see in the popups and in the history, by its number
    fn rows(&mut self) -> Result<Rows> {
        let mut out = Rows::new();
        if self.has_panel() {
            let (_, answer) = self.eye.call(["test.Panel", "/Panel", ""], "Rows", &())?;
            let [all, popups, history]: [Vec<String>; 3] = {
                let (a, b, c) = answer.body().deserialize::<(Vec<String>, Vec<String>, Vec<String>)>()?;
                [a, b, c]
            };
            let key = |row: &Json| format!("{} {}", if row["type"] == json!(2) { "job" } else { "notice" }, row["notificationId"]);
            let keys = |all: Vec<String>| all.iter().map(|r| Ok(key(&serde_json::from_str(r)?))).collect::<Result<Vec<_>>>();
            let (popups, history) = (keys(popups)?, keys(history)?);
            for row in all {
                let mut row: Json = serde_json::from_str(&row)?;
                let key = key(&row);
                let one = row.as_object_mut().context("no row")?;
                one.insert("popsUp".into(), popups.contains(&key).into());
                one.insert("isRemembered".into(), history.contains(&key).into());
                if let Some(Json::Object(details)) = one.remove("details") {
                    one.extend(details);
                }
                out.insert(key, row);
            }
            return Ok(out);
        }
        for (method, kind) in [("List", "notice"), ("Jobs", "job")] {
            let (_, answer) = self.eye.call([SERVICE, OWN[0], OWN[1]], method, &())?;
            for row in answer.body().deserialize::<Vec<BTreeMap<String, OwnedValue>>>()? {
                let mut row: Map<_, _> = row.iter().map(|(k, v)| (k.clone(), plain(v))).collect();
                let id = row["notificationId"].as_u64().unwrap_or_default() % 1_000_000;
                row.insert("notificationId".into(), id.into());
                out.insert(format!("{kind} {id}"), row.into());
            }
        }
        Ok(out)
    }

    /// Settings of KDE have changed, and somebody says so.
    fn change(&mut self, text: &str, groups: &[&str]) -> Result<()> {
        self.world.write("config/plasmanotifyrc", text)?;
        let what: BTreeMap<_, _> = groups.iter().map(|g| (g, vec![b"x".to_vec()])).collect();
        self.eye.bus.emit_signal(None::<&str>, "/plasmanotifyrc", "org.kde.kconfig.notify", "ConfigChanged", &(what,))?;
        Ok(())
    }
}

/// Waits for something, but not for good.
fn eventually<T>(what: &str, mut look: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(it) = look()? {
            return Ok(it);
        }
        ensure!(start.elapsed() < Duration::from_secs(8), "not in time: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// What one of them says and the other one doesn't
fn differences(kde: &Rows, ours: &Rows, without: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for key in kde.keys().chain(ours.keys().filter(|k| !kde.contains_key(*k))) {
        let (Some(Json::Object(a)), Some(Json::Object(b))) = (kde.get(key), ours.get(key)) else {
            out.push(format!("{key}: KDE's {}, ours {}", kde.contains_key(key), ours.contains_key(key)));
            continue;
        };
        for name in a.keys().chain(b.keys().filter(|n| !a.contains_key(*n))).filter(|n| !without.contains(&&***n)) {
            // The difference between nothing and an empty text is one between programming languages.
            let is_nothing = |v: Option<&Json>| v.is_none_or(|v| v.is_null() || v == "");
            // KDE's forgets the buttons, but not what was written on them.
            let is_gone = |flag: &str| a.get(flag) == Some(&json!(false));
            match &**name {
                "defaultActionLabel" if is_gone("hasDefaultAction") => continue,
                "replyActionLabel" if is_gone("hasReplyAction") => continue,
                "configureActionLabel" if is_nothing(b.get(name)) && is_gone("hasDefaultAction") && a.get("actionNames") == Some(&json!([])) => continue,
                _ => {}
            }
            // So is what KDE's puts around a text.
            let page = |v: Option<&Json>| v.and_then(Json::as_str).map(texts::page);
            if name == "body" && page(a.get(name)) == page(b.get(name)) {
                continue;
            }
            if a.get(name) != b.get(name) && !(is_nothing(a.get(name)) && is_nothing(b.get(name))) {
                out.push(format!("{key} {name}: KDE's {:?}, ours {:?}", a.get(name), b.get(name)));
            }
        }
    }
    out
}

/// All worlds, a few at the same time. One that differs doesn't hide what is wrong in the others.
fn all_worlds(worlds: u64, one: impl Fn(u64) -> Result<()> + Sync) -> Result<()> {
    let next = AtomicU64::new(0);
    let wrong = AtomicU64::new(0);
    thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                loop {
                    let world = next.fetch_add(1, Ordering::Relaxed);
                    if world >= worlds {
                        break;
                    }
                    if let Err(e) = one(world) {
                        wrong.fetch_add(1, Ordering::Relaxed);
                        eprintln!("DIFFERENT in world {world}: {e:?}\n");
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner();
    ensure!(wrong == 0, "{wrong} of {worlds} worlds differ");
    Ok(())
}

/// How often which kind of message came
#[derive(Default)]
struct Heard(Mutex<BTreeMap<String, usize>>);

impl Heard {
    fn add(&self, said: &[String]) {
        let mut all = self.0.lock().expect("heard");
        for line in said {
            *all.entry(line.split(" [").next().unwrap_or_default().split("JobView_").next().unwrap_or_default().to_owned()).or_default() += 1;
        }
    }
}

fn random(offset: u64) -> Random { Random((seed() + offset).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1) }
