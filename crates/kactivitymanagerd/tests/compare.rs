// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our service next to KDE's. Only for tests/services/compare.sh, which sets everything up.
//! Different on purpose: if the last activity is gone or was never saved, the first one is current. KDE's has none then, or
//! any of them.
use anyhow::{Result, ensure};
use rusqlite::types::ValueRef;
use saphirre_kde::testing::{Random, World, interface};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator, connection};
use zbus::zvariant::{DynamicType, Structure, Value};
use zbus::{MatchRule, interface, message};

const NAME: &str = "org.kde.ActivityManager";
const PROGRAMS: [&str; 2] = ["/usr/lib/kactivitymanagerd", "/work/target/release/saphirre-kactivitymanagerd"];
const BASE: &str = "/ActivityManager";

type Calls = Arc<Mutex<Vec<String>>>;

/// Where shortcuts are kept.
struct Keys(Calls);

#[interface(name = "org.kde.KGlobalAccel")]
impl Keys {
    #[zbus(name = "doRegister")]
    fn register(&self, action: Vec<String>) { self.0.lock().unwrap().push(format!("register {action:?}")); }

    #[zbus(name = "setShortcutKeys")]
    fn set(&self, action: Vec<String>, keys: Vec<(Vec<i32>,)>, flags: u32) -> Vec<(Vec<i32>,)> {
        self.0.lock().unwrap().push(format!("set {action:?} {keys:?} {flags}"));
        keys
    }

    #[zbus(name = "unregister")]
    fn remove(&self, component: &str, action: &str) -> bool {
        self.0.lock().unwrap().push(format!("remove {component} {action}"));
        true
    }

    #[zbus(name = "getComponent")]
    fn component(&self, name: &str) -> zbus::zvariant::OwnedObjectPath { format!("/component/{name}").try_into().unwrap() }

    #[zbus(name = "setInactive")]
    fn inactive(&self, _action: Vec<String>) {}
}

struct Side {
    world: World,
    bus: Connection,
    signals: mpsc::Receiver<String>,
    keys: Calls,
    keyboard: Connection,
    /// Every activity there ever was, in the order they came.
    ids: Vec<String>,
}

fn decode(text: &str) -> Option<String> {
    const SIGNS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let (mut bits, mut count, mut out) = (0u32, 0, Vec::new());
    for c in text.chars() {
        bits = bits << 6 | SIGNS.find(c)? as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    String::from_utf8(out).ok()
}

impl Side {
    fn start(mut world: World, program: &str) -> Result<Self> {
        world.variables = vec![("QT_QPA_PLATFORM".into(), "offscreen".into())];
        let keys = Calls::default();
        let keyboard = connection::Builder::address(&*world.session.address)?.serve_at("/kglobalaccel", Keys(keys.clone()))?.name("org.kde.kglobalaccel")?.build()?;
        let listener = world.session.connect()?;
        let rule = MatchRule::builder().msg_type(message::Type::Signal).build();
        let messages = MessageIterator::for_match_rule(rule, &listener, Some(10_000))?;
        let (send, signals) = mpsc::channel();
        thread::spawn(move || {
            for m in messages.flatten() {
                let h = m.header();
                let place = h.interface().map(|i| i.to_string()).unwrap_or_default();
                if !place.starts_with(NAME) && place != "org.kde.KDirNotify" {
                    continue;
                }
                let body = m.body();
                let mut text = format!("{} {place} {} {}", h.path().map(|p| p.to_string()).unwrap_or_default(), h.member().map(|p| p.to_string()).unwrap_or_default(), body.signature());
                if let Ok((a, b, c, score, last, first)) = body.deserialize::<(String, String, String, f64, u32, u32)>() {
                    text += &format!(" {a} {b} {c} {score:.6e} {last} {first}");
                } else if let Ok(s) = body.deserialize::<Structure>() {
                    text += &format!(" {s:?}");
                }
                // The name of a file inside an activity.
                if let Some((before, after)) = text.clone().split_once("activities:/") && let Some((id, rest)) = after.split_once('/') && let Some((name, end)) = rest.split_once('"') {
                    text = format!("{before}activities:/{id}/{}{end}", decode(name).unwrap_or_default());
                }
                if send.send(text).is_err() {
                    break;
                }
            }
        });
        let bus = world.start(program, NAME)?;
        let mut me = Self { world, bus, signals, keys, keyboard, ids: Vec::new() };
        let all: Vec<String> = me.ask("/Activities", "Activities", "ListActivities", &())?.body().deserialize()?;
        me.ids = all;
        Ok(me)
    }

    fn ask(&self, path: &str, interface: &str, method: &str, body: &(impl serde::Serialize + DynamicType)) -> zbus::Result<zbus::Message> {
        self.bus.call_method(Some(NAME), format!("{BASE}{path}"), Some(format!("{NAME}.{interface}")), method, body)
    }

    /// The same for both, although activities and folders have other names.
    fn plain(&self, text: &str) -> String {
        let mut text = text.replace(&*self.world.folder.to_string_lossy(), "/W");
        for (i, id) in self.ids.iter().enumerate() {
            text = text.replace(id, &format!("#{i}"));
        }
        text
    }

    fn reply(&self, reply: zbus::Result<zbus::Message>) -> String {
        self.plain(&match reply {
            Ok(m) => format!("{} {:?}", m.body().signature(), m.body().deserialize::<Structure>().map(|s| format!("{s:?}")).unwrap_or_default()),
            Err(zbus::Error::MethodError(name, ..)) => format!("error {name}"),
            Err(e) => format!("error {e}"),
        })
    }

    fn heard(&self) -> Vec<String> {
        let mut all: Vec<String> = self.signals.try_iter().map(|s| self.plain(&s)).collect();
        // KDE's has a thread for each part, so only the order within one matters. Scores come in any order.
        all.sort_by_key(|s| s.split(' ').take(if s.contains(" ResourceScoreUpdated ") { 9 } else { 2 }).map(String::from).collect::<Vec<_>>());
        all
    }

    fn database(&self) -> Result<Vec<String>> {
        let file = self.world.folder.join("home/.local/share/kactivitymanagerd/resources/database");
        let sql = rusqlite::Connection::open(file)?;
        let mut all = Vec::new();
        for table in ["SchemaInfo", "ResourceEvent", "ResourceScoreCache", "ResourceLink", "ResourceInfo"] {
            let mut rows = sql.prepare(&format!("SELECT * FROM {table}"))?;
            let count = rows.column_count();
            let mut rows = rows.query([])?;
            while let Some(row) = rows.next()? {
                let mut line = table.to_owned();
                for i in 0..count {
                    line += &match row.get_ref(i)? {
                        ValueRef::Null => " NULL".into(),
                        ValueRef::Integer(n) => format!(" {n}"),
                        ValueRef::Real(n) => format!(" {n:.6e}"),
                        ValueRef::Text(t) => format!(" {:?}", String::from_utf8_lossy(t)),
                        ValueRef::Blob(_) => " blob".into(),
                    };
                }
                all.push(self.plain(&line));
            }
        }
        all.sort();
        Ok(all)
    }

    /// Settings, sorted. The order of keys follows the identifiers, which are different.
    fn files(&self) -> BTreeMap<String, Vec<String>> {
        ["config/kactivitymanagerdrc", "state/kactivitymanagerdstaterc", "config/kactivitymanagerd-pluginsrc"].iter().map(|file| {
            let (mut group, mut lines) = (String::new(), Vec::new());
            for line in self.world.read(file).unwrap_or_default().lines().filter(|l| !l.is_empty()) {
                if line.starts_with('[') { group = line.to_owned() } else { lines.push(self.plain(&format!("{group} {line}"))) }
            }
            lines.sort();
            ((*file).to_owned(), lines)
        }).collect()
    }
}

const FILES: [&str; 14] = ["a.txt", "b c.odt", "ä.tar.gz", "Makefile", "x.C", "x.c", "noend", "empty", "picture.png", "script", "bad.pdf", ".hidden", "folder", "link.txt"];

fn fill(world: &World) -> Result<()> {
    let home = world.folder.join("home");
    fs::create_dir_all(home.join("folder/.secret"))?;
    for name in FILES.iter().filter(|n| !matches!(**n, "folder" | "empty" | "link.txt")) {
        let text: &[u8] = match *name {
            "picture.png" | "noend" => b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01",
            "script" => b"#!/bin/sh\necho hello\n",
            "ä.tar.gz" => b"\x1f\x8b\x08\0\0\0\0\0",
            "b c.odt" => b"PK\x03\x04",
            _ => b"some words\n",
        };
        fs::write(home.join(name), text)?;
    }
    fs::write(home.join("empty"), "")?;
    fs::write(home.join("folder/.secret/key"), "x")?;
    std::os::unix::fs::symlink(home.join("a.txt"), home.join("link.txt"))?;
    Ok(())
}

fn first_settings(r: &mut Random) -> [(String, String); 4] {
    let ids: Vec<String> = (0..r.below(4)).map(|i| format!("0000000{i}-aaaa-4bbb-8ccc-dddddddddddd")).collect();
    let mut main = String::new();
    let last = if ids.is_empty() { r.one(&["gone", ""]).to_owned() } else { r.one(&ids) };
    // It used to be with the settings.
    let old = r.below(3) == 0;
    if old {
        main += &format!("[main]\ncurrentActivity={last}\nrunningActivities=a,b\nstoppedActivities=\n\n");
    }
    main += "[activities]\n";
    for id in &ids {
        main += &format!("{id}={}\n", r.one(&["Work", "play", "Äpfel", "work", "Zoo", "", "a\\sb"]));
    }
    main += "\n[activities-icons]\n";
    for id in ids.iter().filter(|_| r.below(2) == 0) {
        main += &format!("{id}=icon\n");
    }
    let state = if old && r.below(2) == 0 { String::new() } else { format!("[main]\ncurrentActivity={last}\n") };
    let globals = match r.below(4) {
        0 => "[Activities]\ndefaultActivityName=Mine\n",
        1 => "[Activities]\ndefaultActivityName=One,Two\n",
        2 => "[KDE Action Restrictions][$i]\nplasma-desktop/add_activities=false\n",
        _ => "",
    };
    [("config/kactivitymanagerdrc".into(), main), ("state/kactivitymanagerdstaterc".into(), state), ("config/kdeglobals".into(), globals.into()), ("config/kactivitymanagerd-pluginsrc".into(), rules(r))]
}

fn rules(r: &mut Random) -> String {
    let mut s = String::from("[Plugin-org.kde.ActivityManager.Resources.Scoring]\n");
    let values: [(&str, &[&str]); 7] = [
        ("what-to-remember", &["0", "1", "1", "2", "x"]),
        ("blocked-by-default", &["true", "false"]),
        ("allowed-applications", &["org.a", "org.a,org.b", ""]),
        ("blocked-applications", &["org.a", "org.c,org.b", ""]),
        ("url-filters", &["*/folder/*", "*.txt,*png", "", "http*", "\\\\0"]),
        ("keep-history-for", &["0", "1", "6", "-1"]),
        ("off-the-record-activities", &["00000000-aaaa-4bbb-8ccc-dddddddddddd", "", "x"]),
    ];
    for (key, all) in values {
        if r.below(5) == 0 {
            s += &format!("{key}={}\n", r.one(all));
        }
    }
    s
}

/// Something that any program can ask, and `{i}` in it is an activity.
enum Step {
    Call(&'static str, &'static str, &'static str, Vec<Arg>),
    Runner(&'static str, Vec<Arg>),
    Feature(String, Arg),
}

#[derive(Clone, Debug)]
enum Arg {
    /// `~` is the home folder, `{0}` is the first activity.
    Text(String),
    Signed(i32),
    Unsigned(u32),
    Bool(bool),
}

impl Arg {
    fn value(&self, side: &Side) -> Value<'static> {
        match self {
            Self::Text(t) => {
                let mut t = t.replace('~', &side.world.folder.join("home").to_string_lossy());
                for (i, id) in side.ids.iter().enumerate() {
                    t = t.replace(&format!("{{{i}}}"), id);
                }
                Value::from(t)
            }
            Self::Signed(n) => (*n).into(),
            Self::Unsigned(n) => (*n).into(),
            Self::Bool(b) => (*b).into(),
        }
    }
}

fn text(t: &str) -> Arg { Arg::Text(t.into()) }

fn step(r: &mut Random, count: usize) -> Step {
    let id = |r: &mut Random| text(&if r.below(12) == 0 { r.one(&["", "wrong"]).to_owned() } else { format!("{{{}}}", r.below(count as u64)) });
    let any = |r: &mut Random| if r.below(2) == 0 { id(r) } else { text(r.one(&["", ":any", ":global", ":current", "wrong"])) };
    let agent = |r: &mut Random| text(r.one(&["org.a", "org.a", "org.b", "org.c", ":any", ":global", ""]));
    let file = |r: &mut Random| {
        let name = r.one(&FILES);
        text(&match r.below(12) {
            0 => format!("file://~/{name}"),
            1 => "https://saphirre.example/a%20b?c=1".into(),
            2 => r.one(&["about:blank", "", "/", "/tmp/x", "/etc/passwd", "~/gone.txt", "~/folder/.secret/key", "mailto:a", "//etc/fstab", "~/folder/../a.txt"]).into(),
            _ => format!("~/{name}"),
        })
    };
    let words = |r: &mut Random| text(r.one(&["Work", "play", "Größe", "a,b", "", " x ", "Zoo", "ab", "über uns"]));
    match r.below(40) {
        0 | 1 => Step::Call("/Activities", "Activities", "AddActivity", vec![words(r)]),
        2 => Step::Call("/Activities", "Activities", "RemoveActivity", vec![id(r)]),
        3 | 4 => Step::Call("/Activities", "Activities", "SetCurrentActivity", vec![id(r)]),
        5 => Step::Call("/Activities", "Activities", r.one(&["NextActivity", "PreviousActivity"]), vec![]),
        6 | 7 => Step::Call("/Activities", "Activities", r.one(&["SetActivityName", "SetActivityDescription", "SetActivityIcon"]), vec![id(r), words(r)]),
        8 => Step::Call("/Activities", "Activities", r.one(&["ListActivities", "ListActivitiesWithInformation", "CurrentActivity"]), vec![]),
        9 => Step::Call("/Activities", "Activities", r.one(&["ActivityInformation", "ActivityName", "ActivityDescription", "ActivityIcon"]), vec![id(r)]),
        10..22 => Step::Call("/Resources", "Resources", "RegisterResourceEvent", vec![agent(r), Arg::Unsigned(r.below(3) as u32), file(r), Arg::Unsigned(r.one(&[0, 0, 0, 1, 1, 2, 3, 3, 4]))]),
        22 => Step::Call("/Resources", "Resources", "RegisterResourceMimetype", vec![file(r), text(r.one(&["text/x-new", "", "image/png"]))]),
        23 => Step::Call("/Resources", "Resources", "RegisterResourceTitle", vec![file(r), words(r)]),
        24..27 => Step::Call("/Resources/Linking", "ResourcesLinking", "LinkResourceToActivity", vec![agent(r), file(r), any(r)]),
        27 => Step::Call("/Resources/Linking", "ResourcesLinking", "UnlinkResourceFromActivity", vec![agent(r), file(r), any(r)]),
        28 => Step::Call("/Resources/Linking", "ResourcesLinking", "IsResourceLinkedToActivity", vec![agent(r), file(r), any(r)]),
        29 => Step::Call("/Resources/Scoring", "ResourcesScoring", "DeleteStatsForResource", vec![any(r), agent(r), if r.below(2) == 0 { file(r) } else { text(r.one(&["*", "~/*.txt", "*a_t*", "~/x.?", "%", "~/\\*"])) }]),
        30 => Step::Call("/Resources/Scoring", "ResourcesScoring", "DeleteRecentStats", vec![if r.below(2) == 0 { id(r) } else { text("") }, Arg::Signed(r.one(&[0, 1, 5, 30, -2])), text(r.one(&["h", "d", "m", "hours", "everything", "", "x"]))]),
        31 => Step::Call("/Resources/Scoring", "ResourcesScoring", "DeleteEarlierStats", vec![if r.below(2) == 0 { id(r) } else { text("") }, Arg::Signed(r.one(&[0, 1, 1, 5, -2]))]),
        32 => Step::Call("/Features", "Features", r.one(&["ListFeatures", "IsFeatureOperational", "GetValue"]), vec![text(&feature(r, count))]),
        33 => Step::Feature(feature(r, count), r.one(&[Arg::Bool(true), Arg::Bool(true), Arg::Bool(false), Arg::Signed(1), text("true"), text("no"), text("")])),
        34..37 => Step::Runner("Match", vec![text(r.one(&["work", "Activity wo", "activity", "ö", "z", " pla ", "o", "", "activityzoo"]))]),
        37 => Step::Runner("Run", vec![id(r), text("")]),
        _ => Step::Runner(r.one(&["Actions", "Config", "Teardown"]), vec![]),
    }
}

/// What KDE's notes down after a second belongs to the activity of that moment, and comes back if it was forgotten meanwhile.
/// So whatever makes a difference there comes before all events.
fn in_order(mut steps: Vec<Step>) -> Vec<Step> {
    steps.sort_by_key(|step| !match step {
        Step::Call(_, _, what, _) => ["AddActivity", "RemoveActivity", "SetCurrentActivity", "NextActivity", "PreviousActivity", "DeleteStatsForResource", "DeleteRecentStats"].contains(what),
        Step::Runner(what, _) => *what == "Run",
        Step::Feature(..) => true,
    });
    steps
}

fn feature(r: &mut Random, count: usize) -> String {
    let module = r.one(&["org.kde.ActivityManager.Resources.Scoring", "org.kde.ActivityManager.Resources.Scoring", "org.kde.ActivityManager.Resources.Scoring", "", "activities", "org.kde.ActivityManager.ActivityTemplates", "none"]);
    let id = r.below(count as u64);
    let rest = r.one(&["", "/", "/isOTR", "/isOTR/", "/isOTR/{id}", "/isOTR/{id}", "/isOTR/activity", "/isOTR/current", "/isOTR/wrong", "/{id}", "/{id}/more", "/other"]);
    format!("{module}{}", rest.replace("{id}", &format!("{{{id}}}")))
}

impl Step {
    fn run(&self, side: &mut Side) -> String {
        let body = |side: &Side, args: &[Arg]| args.iter().fold(zbus::zvariant::StructureBuilder::new(), |b, a| b.append_field(a.value(side))).build();
        let reply = match self {
            Self::Call(path, interface, method, args) if args.is_empty() => side.ask(path, interface, method, &()),
            Self::Call(path, interface, method, args) => side.ask(path, interface, method, &body(side, args).unwrap()),
            Self::Runner(method, args) if args.is_empty() => side.bus.call_method(Some(NAME), "/runner", Some("org.kde.krunner1"), *method, &()),
            Self::Runner(method, args) => side.bus.call_method(Some(NAME), "/runner", Some("org.kde.krunner1"), *method, &body(side, args).unwrap()),
            Self::Feature(name, value) => {
                let Value::Str(name) = text(name).value(side) else { unreachable!() };
                side.ask("/Features", "Features", "SetValue", &(name.as_str(), value.value(side)))
            }
        };
        // New ones are at the end, whatever they are called.
        if let Ok(all) = side.ask("/Activities", "Activities", "ListActivities", &()).and_then(|m| m.body().deserialize::<Vec<String>>()) {
            side.ids.extend(all.into_iter().filter(|id| !side.ids.contains(id)).collect::<Vec<_>>());
        }
        side.reply(reply)
    }

    fn describe(&self) -> String {
        match self {
            Self::Call(_, _, method, args) | Self::Runner(method, args) => format!("{method} {args:?}"),
            Self::Feature(name, value) => format!("SetValue {name} {value:?}"),
        }
    }
}

/// KDE's never answers when it is asked for a value that doesn't exist. Ours says so.
fn no_answer(kde: &str, ours: &str) -> bool { kde.ends_with("timed out") && ours == "error org.freedesktop.DBus.Error.Failed" }

fn compare<T: std::fmt::Debug + PartialEq>(what: &str, a: &[T], b: &[T]) -> Vec<String> {
    if a == b {
        return Vec::new();
    }
    let only = |x: &[T], y: &[T], who: &str| x.iter().filter(|l| !y.contains(l)).take(6).map(|l| format!("    {who} {l:?}")).collect::<Vec<_>>();
    let mut out = vec![format!("  {what}: {} and {}", a.len(), b.len())];
    out.extend(only(a, b, "KDE "));
    out.extend(only(b, a, "ours"));
    if out.len() == 1 {
        out.push(format!("    another order: {a:?}\n    {b:?}"));
    }
    out
}

fn all_quiet(sides: &[Side; 2], log: &[String], what: &str) -> Vec<String> {
    let [a, b] = sides;
    let mut wrong = compare("signals", &a.heard(), &b.heard());
    let keys = |s: &Side| {
        let mut all: Vec<String> = std::mem::take(&mut *s.keys.lock().unwrap()).iter().map(|l| s.plain(l)).collect();
        // Only the order for each activity matters.
        all.sort_by_key(|l| l.split('"').nth(3).map(String::from));
        all
    };
    wrong.extend(compare("shortcuts", &keys(a), &keys(b)));
    match (a.database(), b.database()) {
        (Ok(a), Ok(b)) => wrong.extend(compare("database", &a, &b)),
        (a, b) => wrong.push(format!("  database: {:?} {:?}", a.err(), b.err())),
    }
    let (fa, fb) = (a.files(), b.files());
    for (file, lines) in &fa {
        wrong.extend(compare(file, lines, &fb[file]));
    }
    if !wrong.is_empty() {
        wrong.insert(0, format!("{what}, after:\n    {}", log.join("\n    ")));
    }
    wrong
}

/// Many computers at once, because most of the time is waiting.
fn many(count: u32, at_once: u32, work: impl Fn(u32) -> Result<Vec<String>> + Sync) -> Result<()> {
    let (next, wrong) = (AtomicU32::new(0), Mutex::new(Vec::new()));
    thread::scope(|s| {
        for _ in 0..at_once {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= count {
                    break;
                }
                let new = work(i).unwrap_or_else(|e| vec![format!("computer {i}: {e:#}")]);
                if !new.is_empty() {
                    wrong.lock().unwrap().push(new.join("\n"));
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    for text in wrong.iter().take(6) {
        println!("{text}\n");
    }
    ensure!(wrong.is_empty(), "{} of {count} are different", wrong.len());
    println!("{count} computers, all the same");
    Ok(())
}

fn start(seed: u64, prepare: impl Fn(&World) -> Result<()>) -> Result<([Side; 2], Random)> {
    let mut r = Random(seed);
    let settings = first_settings(&mut r);
    let worlds = PROGRAMS.map(|program| {
        let world = World::new("Europe/Berlin")?;
        for (file, text) in &settings {
            world.write(file, text)?;
        }
        fill(&world)?;
        prepare(&world)?;
        Side::start(world, program)
    });
    let [a, b] = worlds;
    Ok(([a?, b?], r))
}

#[test]
#[ignore = "needs KDE's service"]
fn interfaces() -> Result<()> {
    let (sides, _) = start(7, |_| Ok(()))?;
    for path in ["/ActivityManager", "/ActivityManager/Activities", "/ActivityManager/Resources", "/ActivityManager/Resources/Linking", "/ActivityManager/Resources/Scoring", "/ActivityManager/Features", "/runner"] {
        let [mut a, b] = [interface(&sides[0].bus, NAME, path)?, interface(&sides[1].bus, NAME, path)?];
        // That it is a Qt program is nobody's business.
        a.retain(|l| !l.starts_with("org.qtproject."));
        // KDE's says that there is another number, but never sends it.
        a.iter_mut().for_each(|l| *l = l.replace("(ssssii)", "(ssssi)"));
        // Nobody leaves the activity out.
        a.retain(|l| !l.contains("ActivityManager.ResourcesLinking method") || l.matches("in:s").count() == 3);
        let wrong = compare(path, &a, &b);
        ensure!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
    Ok(())
}

#[test]
#[ignore = "needs KDE's service"]
fn same_answers() -> Result<()> {
    many(120, 40, |i| {
        let (mut sides, mut r) = start(0x5af1_7700 + u64::from(i) * 7919, |_| Ok(()))?;
        let mut time = 1_800_000_000;
        let mut log = Vec::new();
        for round in 0..3 {
            let mut steps: Vec<_> = (0..=r.below(12)).map(|_| step(&mut r, sides[0].ids.len().max(1))).collect();
            // Some files are open for days, and some are used again after months.
            let used = |kind| Step::Call("/Resources", "Resources", "RegisterResourceEvent", vec![text("org.b"), Arg::Unsigned(0), text("~/noend"), Arg::Unsigned(kind)]);
            match (i % 3, round) {
                (0, 1) => steps.push(used(1)),
                (0, _) => steps.push(used(3)),
                (1 | 2, 0 | 1) => steps.push(used(0)),
                (1, _) => steps.push(Step::Call("/Resources/Scoring", "ResourcesScoring", "DeleteEarlierStats", vec![text(""), Arg::Signed(1)])),
                _ => steps.push(Step::Call("/Resources/Scoring", "ResourcesScoring", "DeleteRecentStats", vec![text(""), Arg::Signed(r.one(&[1, 5, 30])), text(r.one(&["h", "d", "m"]))])),
            }
            for step in in_order(steps) {
                let [a, b] = sides.each_mut().map(|s| step.run(s));
                log.push(step.describe());
                if matches!(step, Step::Feature(..)) && a.ends_with("NoReply") {
                    // KDE's crashes when there is nothing behind the name of a part.
                    return Ok(Vec::new());
                }
                if a != b && !no_answer(&a, &b) {
                    return Ok(vec![format!("computer {i}, after:\n    {}\n  KDE  {a}\n  ours {b}", log.join("\n    "))]);
                }
            }
            if r.below(4) == 0 {
                // Everything from before has to be noted down, or it's a matter of milliseconds which rules count for it.
                thread::sleep(Duration::from_millis(1500));
                let rules = rules(&mut r);
                for side in &sides {
                    side.world.write("config/kactivitymanagerd-pluginsrc", &rules)?;
                    let changes = HashMap::from([("Plugin-org.kde.ActivityManager.Resources.Scoring", vec![b"url-filters".to_vec()])]);
                    side.keyboard.emit_signal(None::<&str>, "/kactivitymanagerd_pluginsrc", "org.kde.kconfig.notify", "ConfigChanged", &(changes,))?;
                }
                log.push(format!("new settings {rules:?}"));
            }
            thread::sleep(Duration::from_millis(3600));
            let wrong = all_quiet(&sides, &log, &format!("computer {i}, round {round}"));
            if !wrong.is_empty() {
                return Ok(wrong);
            }
            time += r.one(&[1, 60, 3600, 86_400, 86_400 * 9, 86_400 * 40, 86_400 * 200, -500]);
            sides.iter().try_for_each(|s| s.world.set_clock(time))?;
            log.push(format!("time {time}"));
        }
        Ok(Vec::new())
    })
}

#[test]
#[ignore = "needs KDE's service"]
fn other_programs() -> Result<()> {
    many(16, 16, |i| {
        let office = |file: &str| format!(r#"<?xml version="1.0"?><oor:items xmlns:oor="http://openoffice.org/2001/registry"><item oor:path="/org.openoffice.Office.Histories/Histories/org.openoffice.Office.Histories:HistoryInfo['PickList']/OrderList"><node oor:name="0" oor:op="replace"><prop oor:name="HistoryItemRef" oor:op="fuse"><value>{file}</value></prop></node></item></oor:items>"#);
        let xcu = "config/libreoffice/4/user/registrymodifications.xcu";
        let (sides, mut r) = start(0xb00c + u64::from(i) * 104_729, |world| {
            fs::create_dir_all(world.folder.join("home/.local/share/applications"))?;
            fs::create_dir_all(world.folder.join("config/libreoffice/4/user"))?;
            world.write(xcu, &office("file:///etc/passwd"))?;
            world.write("home/.local/share/applications/org.see.desktop", "[Desktop Entry]\nType=Application\nName=See\nExec=see --all %U\nMimeType=text/plain;image/png;\n")?;
            // KDE's makes a list of programs when it needs it, and that takes longer than we want to wait.
            world.command("kbuildsycoca6").env("QT_QPA_PLATFORM", "offscreen").stderr(std::process::Stdio::null()).status()?;
            Ok(())
        })?;
        // They have the name before they look at other programs' files.
        thread::sleep(Duration::from_millis(500));
        let mut log = Vec::new();
        for round in 0..3u32 {
            let name = r.one(&["a.txt", "b%20c.odt", "%C3%A4.tar.gz", "picture.png", "gone.txt"]);
            let exec = r.one(&["'see --all %U'", "'SEE --all %u'", "'other %u'", "none"]);
            let kind = r.one(&["text/plain", "image/png", "x/y"]);
            let year = r.one(&[2020, 2030, 2030]);
            for side in &sides {
                let file = format!("file://{}/home/{name}", side.world.folder.display());
                if round % 2 == 0 {
                    // As GTK writes it: a new file that takes the place of the old one.
                    let stamp = format!("{year}-01-0{}T10:00:00.123456Z", round + 1);
                    side.world.write("home/.local/share/new", &format!(r#"<?xml version="1.0"?><xbel version="1.0" xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks" xmlns:mime="http://www.freedesktop.org/standards/shared-mime-info"><bookmark href="{file}" added="{stamp}" modified="{stamp}" visited="{stamp}"><info><metadata owner="http://freedesktop.org"><mime:mime-type type="{kind}"/><bookmark:applications><bookmark:application name="See" exec="{}" modified="{stamp}" count="1"/></bookmark:applications></metadata></info></bookmark></xbel>"#, exec.replace('\'', "&apos;")))?;
                    fs::rename(side.world.folder.join("home/.local/share/new"), side.world.folder.join("home/.local/share/recently-used.xbel"))?;
                } else {
                    side.world.write("new", &office(&file))?;
                    fs::rename(side.world.folder.join("new"), side.world.folder.join(xcu))?;
                }
            }
            log.push(format!("{name} {exec} {kind} {year}"));
            thread::sleep(Duration::from_millis(4500));
            let wrong = all_quiet(&sides, &log, &format!("computer {i}, round {round}"));
            if !wrong.is_empty() {
                return Ok(wrong);
            }
        }
        Ok(Vec::new())
    })
}

/// What a person put into the folders of an activity, and keys for switching.
#[test]
#[ignore = "needs KDE's service"]
fn programs_and_keys() -> Result<()> {
    let (mut sides, _) = start(3, |world| {
        world.write("config/kactivitymanagerdrc", "[activities]\none=One\ntwo=Two\n")?;
        world.write("state/kactivitymanagerdstaterc", "[main]\ncurrentActivity=one\n")?;
        world.write("config/kdeglobals", "")?;
        for (id, when) in [("one", "activated"), ("one", "deactivated"), ("two", "activated")] {
            let folder = world.folder.join("home/.local/share/kactivitymanagerd/activities").join(id).join(when);
            fs::create_dir_all(&folder)?;
            for (name, mode) in [("run.sh", 0o755), (".not.sh", 0o755)] {
                let file = folder.join(name);
                fs::write(&file, format!("#!/bin/sh\necho {id} {when} {name} >> {}/ran\n", world.folder.display()))?;
                fs::set_permissions(file, fs::Permissions::from_mode(mode))?;
            }
        }
        Ok(())
    })?;
    thread::sleep(Duration::from_secs(1));
    for side in &sides {
        side.keyboard.emit_signal(None::<&str>, "/component/ActivityManager", "org.kde.kglobalaccel.Component", "globalShortcutPressed", &("ActivityManager", "switch-to-activity-two", 0i64))?;
    }
    thread::sleep(Duration::from_secs(1));
    let ran = |s: &Side| {
        let mut lines: Vec<String> = s.world.read("ran").unwrap_or_default().lines().map(Into::into).collect();
        // Nobody waits for the other programs.
        lines.sort();
        lines
    };
    let [a, b] = sides.each_mut().map(|s| (ran(s), Step::Call("/Activities", "Activities", "CurrentActivity", vec![]).run(s)));
    ensure!(a == b, "KDE  {a:?}\nours {b:?}");
    ensure!(a.0 == ["one activated run.sh", "one deactivated run.sh", "two activated run.sh"], "{a:?}");
    Ok(())
}

#[test]
#[ignore = "needs the finished system"]
fn always_one_current() -> Result<()> {
    for state in ["", "[main]\ncurrentActivity=gone\n"] {
        let world = World::new("UTC")?;
        world.write("config/kactivitymanagerdrc", "[activities]\na=Work\nb=play\n")?;
        world.write("state/kactivitymanagerdstaterc", state)?;
        let side = Side::start(world, PROGRAMS[1])?;
        let current: String = side.ask("/Activities", "Activities", "CurrentActivity", &())?.body().deserialize()?;
        ensure!(current == "b", "{state:?}: {current}");
    }
    Ok(())
}

/// A damaged list, and starting again with the files of the other one.
#[test]
#[ignore = "needs KDE's service"]
fn takes_over() -> Result<()> {
    many(6, 6, |i| {
        let (mut sides, mut r) = start(99 + u64::from(i), |_| Ok(()))?;
        for step in in_order((0..12).map(|_| step(&mut r, sides[0].ids.len().max(1))).collect()) {
            sides.iter_mut().for_each(|s| _ = step.run(s));
        }
        thread::sleep(Duration::from_millis(3600));
        // Each goes on with what the other one wrote.
        for (side, program) in sides.iter_mut().zip([PROGRAMS[1], PROGRAMS[0]]) {
            side.world.stop();
            side.heard();
            side.bus = side.world.start(program, NAME)?;
        }
        let mut log = Vec::new();
        for step in in_order((0..12).map(|_| step(&mut r, sides[0].ids.len().max(1))).collect()) {
            let [a, b] = sides.each_mut().map(|s| step.run(s));
            log.push(step.describe());
            if matches!(step, Step::Feature(..)) && b.ends_with("NoReply") {
                // KDE's crashes when there is nothing behind the name of a part.
                return Ok(Vec::new());
            }
            if a != b && !no_answer(&b, &a) {
                return Ok(vec![format!("computer {i} after taking over:\n    {}\n  ours {a}\n  KDE  {b}", log.join("\n    "))]);
            }
        }
        thread::sleep(Duration::from_millis(3600));
        sides.iter().for_each(|s| s.keys.lock().unwrap().clear());
        let mut wrong = all_quiet(&sides, &log, &format!("computer {i} after taking over (KDE and ours are the other way round)"));
        // A broken file must not stop it, and what was saved last comes back.
        let folder = sides[0].world.folder.join("home/.local/share/kactivitymanagerd/resources");
        sides[0].world.stop();
        fs::write(folder.join("database"), "this is not a database")?;
        sides[0].bus = sides[0].world.start(PROGRAMS[1], NAME)?;
        if !sides[0].world.running() {
            wrong.push("a damaged database stops it".into());
        }
        Ok(wrong)
    })
}

#[test]
#[ignore = "needs KDE's service"]
fn cost() -> Result<()> {
    let (mut sides, mut r) = start(5, |_| Ok(()))?;
    for _ in 0..200 {
        let step = step(&mut r, sides[0].ids.len().max(1));
        sides.iter_mut().for_each(|s| _ = step.run(s));
    }
    let end = Instant::now() + Duration::from_secs(4);
    thread::sleep(end - Instant::now());
    for (side, who) in sides.iter().zip(["KDE's", "ours"]) {
        let (own, all, time) = side.world.cost()?;
        println!("{who}: {own} kB of its own, {all} kB in all, {time} ms");
    }
    Ok(())
}
