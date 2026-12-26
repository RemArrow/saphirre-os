// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our session server next to KDE's. Only for tests/services/compare.sh, which sets everything up. Pretend programs do the
//! same with both, in both byte orders, and also things that no program should do. KWin and systemd are pretended, too.
//! Different on purpose: names that aren't Latin-1 stay right. A logout that comes while programs save waits for them.
//! Programs that somebody else ran don't come back. Bringing programs back doesn't end a logout. A program only gets the
//! menu entry of another one if both have the same name, not if one ends like the other.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World, interface as interfaces};
use saphirre_ksmserver::wire::{HEADER, ICE, Message, Property, Reader, Writer, XSMP, body_length, ice, xsmp};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, DirBuilder};
use std::io::{Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, connection};
use zbus::interface;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const PROGRAMS: [&str; 2] = ["/usr/bin/ksmserver", "/work/target/release/saphirre-ksmserver"];
const WHO: [&str; 2] = ["KDE's", "ours"];
const NAME: &str = "org.kde.ksmserver";
const FACE: &str = "org.kde.KSMServerInterface";

/// What each of them heard, in order.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<BTreeMap<String, Vec<String>>>>);

impl Log {
    fn add(&self, who: &str, what: String) { self.0.lock().unwrap().entry(who.into()).or_default().push(what); }
}

struct KWin(Log);

#[interface(name = "org.kde.KWin.Session")]
impl KWin {
    #[zbus(name = "setState")]
    fn set_state(&self, state: u32) { self.0.add("kwin", format!("state {state}")); }

    #[zbus(name = "loadSession")]
    fn load_session(&self, name: String) { self.0.add("kwin", format!("load {name}")); }

    /// Nobody may hear anything before we have answered.
    #[zbus(name = "aboutToSaveSession")]
    fn about_to_save_session(&self, name: String) {
        let count = || self.0.0.lock().unwrap().iter().filter(|(who, _)| who.starts_with("program")).map(|(_, all)| all.len()).sum::<usize>();
        let before = count();
        let is_slow = self.0.0.lock().unwrap().contains_key("slow");
        thread::sleep(Duration::from_millis(if is_slow { 1300 } else { 40 }));
        self.0.add("kwin", format!("about to save {name}, {} messages too early", count() - before));
    }

    #[zbus(name = "finishSaveSession")]
    fn finish_save_session(&self, name: String) { self.0.add("kwin", format!("finish saving {name}")); }
}

struct Systemd(Log);

#[interface(name = "org.freedesktop.systemd1.Manager")]
impl Systemd {
    fn subscribe(&self) {}

    fn set_environment(&self, all: Vec<String>) { self.0.add("systemd", format!("environment {all:?}")); }

    fn start_transient_unit(&self, name: String, mode: String, properties: Vec<(String, OwnedValue)>, _more: Vec<(String, Vec<(String, OwnedValue)>)>) -> OwnedObjectPath {
        let mut all: Vec<_> = properties.iter().filter(|(k, _)| k != "AddRef" && k != "WorkingDirectory").map(|(k, v)| {
            let mut words = Vec::<String>::try_from(v.clone()).unwrap_or_default();
            words.sort();
            if k == "Environment" { format!("{k} {words:?}") } else { format!("{k} {v:?}") }
        }).collect();
        all.sort();
        // The number is different every time.
        let name = name.split_once('@').map_or(name.clone(), |(n, rest)| format!("{n}@{}", rest.trim_start_matches(|c: char| c.is_ascii_hexdigit())));
        self.0.add("systemd", format!("start {name} {mode} {all:#?}"));
        OwnedObjectPath::try_from("/job/1").unwrap()
    }

    #[zbus(property)]
    fn version(&self) -> &str { "258.1" }
}

struct Startup(Log);

#[interface(name = "org.kde.Startup")]
impl Startup {
    #[zbus(name = "updateLaunchEnv")]
    fn update_launch_env(&self, name: String, value: String) { self.0.add("startup", format!("{name}={value}")); }
}

struct Splash(Log);

#[interface(name = "org.kde.KSplash")]
impl Splash {
    #[zbus(name = "setStage")]
    fn set_stage(&self, stage: String) { self.0.add("splash", stage); }
}

struct Notifications(Log);

#[interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    fn get_capabilities(&self) -> Vec<String> { vec!["body".into(), "actions".into()] }

    #[expect(clippy::too_many_arguments, reason = "that is how it is")]
    fn notify(&self, name: String, id: u32, icon: String, title: String, text: String, actions: Vec<String>, hints: HashMap<String, OwnedValue>, time: i32) -> u32 {
        let hints: BTreeMap<_, _> = hints.into_iter().filter(|(k, _)| k != "desktop-entry").collect();
        self.0.add("notifications", format!("{name:?} {id} {icon:?} {title:?} {text:?} {actions:?} {hints:?} {time}"));
        1
    }
}

struct Side {
    world: World,
    bus: Connection,
    log: Log,
    _pretend: Connection,
    programs: Vec<Pretend>,
    secrets: Vec<(String, Vec<u8>)>,
    doors: Vec<String>,
}

/// A program of the session.
struct Pretend {
    stream: UnixStream,
    swap: bool,
    /// The number of its XSMP.
    major: u8,
}

/// A message as far as it means something. libICE leaves old bytes in the rest.
fn show(m: &Message) -> String {
    let mut r = Reader::new(&m.body, false);
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let mut words = || Some(format!("{} {}", text(r.string()?), text(r.string()?)));
    let what = match (m.major, m.minor) {
        (ICE, ice::BYTE_ORDER | ice::AUTH_REQUIRED) => format!("{}", m.small[0]),
        (ICE, ice::CONNECTION_REPLY) => format!("{} {:?}", m.small[0], words()),
        (ICE, ice::PROTOCOL_REPLY) => format!("{:?} {:?}", m.small, words()),
        // Which message, how bad, which one it was, and more.
        (_, ice::ERROR) => {
            let more = match u16::from_ne_bytes(m.small) {
                0x8003 => format!("{:?}", &m.body[8..17]),
                0 | 7 => format!("{}", m.body[8]),
                3..=6 | 8 => text(Reader::new(&m.body[8..], false).string().unwrap_or_default()),
                _ => String::new(),
            };
            format!("{:x} {:?} {:?} {more}", u16::from_ne_bytes(m.small), &m.body[..2], &m.body[4..8])
        }
        (XSMP, xsmp::REGISTER_CLIENT_REPLY) => {
            let name = text(&r.array().unwrap_or_default());
            format!("{} of {}", known(&name), name.len())
        }
        (XSMP, xsmp::SAVE_YOURSELF) => format!("{:?}", &m.body[..4]),
        (XSMP, xsmp::PROPERTIES_REPLY) => format!("{:?}", r.properties()),
        _ => String::new(),
    };
    format!("{} {} {what} ({} bytes)", m.major, m.minor, m.body.len())
}

/// Names that the server makes have the time and its number inside.
fn known(name: &str) -> String {
    let made = name.starts_with("10") && name.len() > 30;
    if made { format!("{}...{}", &name[..name.len() - 27], &name[name.len() - 4..]) } else { name.into() }
}

fn wait<T>(what: &str, mut ready: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(out) = ready()? {
            return Ok(out);
        }
        ensure!(start.elapsed() < Duration::from_secs(20), "waited for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

impl Side {
    fn start(program: &str, settings: &str) -> Result<Self> {
        let mut world = World::new("UTC")?;
        let run = world.folder.join("run");
        // Qt doesn't use it if others can look inside.
        DirBuilder::new().mode(0o700).create(&run)?;
        world.write("config/ksmserverrc", settings)?;
        world.variables = [("XDG_RUNTIME_DIR", &*run.to_string_lossy()), ("DISPLAY", ":7.1"), ("LANG", "C.UTF-8"), ("PATH", "/usr/bin")].map(|(k, v)| (k.into(), v.into())).into();
        let log = Log::default();
        let pretend = connection::Builder::address(&*world.session.address)?
            .serve_at("/Session", KWin(log.clone()))?
            .serve_at("/org/freedesktop/systemd1", Systemd(log.clone()))?
            .serve_at("/Startup", Startup(log.clone()))?
            .serve_at("/KSplash", Splash(log.clone()))?
            .serve_at("/org/freedesktop/Notifications", Notifications(log.clone()))?
            .name("org.kde.KWin")?.name("org.freedesktop.systemd1")?.name("org.kde.Startup")?.name("org.kde.KSplash")?.name("org.freedesktop.Notifications")?
            .build()?;
        let bus = world.start(program, NAME)?;
        let mut side = Self { world, bus, log, _pretend: pretend, programs: Vec::new(), secrets: Vec::new(), doors: Vec::new() };
        let address = side.world.read("run/KSMserver__7").with_context(|| format!("no address: {}", side.world.read("log").unwrap_or_default()))?;
        side.doors = address.lines().next().context("empty")?.split(',').map(Into::into).collect();
        let secrets = fs::read_dir(&run)?.flatten().find(|e| e.file_name().to_string_lossy().starts_with("iceauth_")).context("no secrets")?;
        side.secrets = secrets_in(&fs::read(secrets.path())?).context("wrong secrets")?;
        Ok(side)
    }

    /// Without what has to be different.
    fn plain(&self, text: &str) -> String {
        let hex = |c: char| c.is_ascii_hexdigit();
        let text = text.split(",guid=").map(|t| t.trim_start_matches(hex)).collect::<String>();
        let number = self.doors[0].rsplit('/').next().unwrap_or_default();
        let mut out = text.replace(&*self.world.folder.to_string_lossy(), "WORLD").replace(&format!("/{number}"), "/NUMBER");
        while let Some(at) = out.find("iceauth_") {
            let end = out[at + 8..].find(|c: char| !c.is_ascii_alphanumeric()).map_or(out.len(), |e| at + 8 + e);
            out.replace_range(at..end, "SECRETS");
        }
        out
    }

    fn look(&self) -> Result<Vec<String>> {
        let mut out: Vec<String> = self.log.0.lock().unwrap().iter().map(|(who, what)| self.plain(&format!("{who}: {what:#?}"))).collect();
        let settings = self.world.read("config/ksmserverrc").unwrap_or_default();
        out.extend(settings.lines().map(|l| match l.split_once('=') {
            Some((k, v)) if k.starts_with("clientId") => format!("{k}={}", known(v)),
            _ => l.to_owned(),
        }));
        out.push(format!("discarded {:?}", self.world.read("home/discarded")));
        Ok(out)
    }

    fn call<T: serde::de::DeserializeOwned + zbus::zvariant::Type>(&self, method: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Result<T> {
        Ok(self.bus.call_method(Some(NAME), "/KSMServer", Some(FACE), method, body)?.body().deserialize()?)
    }

    /// Whether a logout is on its way, and whether programs save without one.
    fn busy(&self) -> (bool, bool) {
        let log = self.log.0.lock().unwrap();
        let (mut log_out, mut saving) = (false, false);
        for line in log.get("kwin").into_iter().flatten() {
            match &**line {
                "state 1" => log_out = true,
                "state 2" => saving = false,
                "state 0" | "reset" => (log_out, saving) = (false, false),
                l if l.starts_with("about") => saving = !log_out,
                l if l.starts_with("finish") => saving = false,
                _ => {}
            }
        }
        (log_out, saving)
    }

    /// Whether everything is ready for the end. Whoever asks KDE's again gets no answer.
    fn has_ended(&self) -> bool { self.log.0.lock().unwrap().get("logout").is_some_and(|l| l.iter().any(|l| l == "Ok(true)")) }

    /// The answer can take long.
    fn ask_to_end(&self) {
        let (bus, log) = (self.bus.clone(), self.log.clone());
        thread::spawn(move || {
            let answer = bus.call_method(Some(NAME), "/KSMServer", Some(FACE), "closeSession", &()).and_then(|m| m.body().deserialize::<bool>());
            log.add("logout", format!("{answer:?}"));
        });
    }

    fn connect(&mut self, door: usize, swap: bool) -> Result<()> {
        let name = &self.doors[door % self.doors.len()];
        let path = name.split_once(':').context("strange address")?.1;
        let stream = match path.strip_prefix('@') {
            Some(p) => UnixStream::connect_addr(&SocketAddr::from_abstract_name(p)?)?,
            None => UnixStream::connect(path)?,
        };
        let (mut from, log, who) = (stream.try_clone()?, self.log.clone(), format!("program {}", self.programs.len()));
        thread::spawn(move || {
            loop {
                let mut header = [0; HEADER];
                let mut body = Vec::new();
                if from.read_exact(&mut header).is_err() {
                    break;
                }
                body.resize(body_length(header, false), 0);
                if from.read_exact(&mut body).is_err() {
                    break;
                }
                let [major, minor, a, b, ..] = header;
                log.add(&who, show(&Message { major, minor, small: [a, b], body }));
            }
            log.add(&who, "the end".into());
        });
        self.programs.push(Pretend { stream, swap, major: 0 });
        Ok(())
    }

    /// KDE's crashes if a program uses XSMP and was not let in.
    fn is_in(&self, n: usize) -> bool { self.log.0.lock().unwrap().get(&format!("program {n}")).is_some_and(|l| l.iter().any(|l| l.starts_with("0 8 "))) }

    fn send(&mut self, n: usize, message: impl FnOnce(Writer) -> Writer, (major, minor, small): (u8, u8, [u8; 2])) {
        if major == XSMP && !self.is_in(n) {
            return;
        }
        let p = &mut self.programs[n];
        let major = if major == XSMP { p.major } else { major };
        let out = message(Writer::new(major, minor, small).other_order(p.swap)).end();
        // It may have closed the connection.
        let _ = p.stream.write_all(&out);
    }
}

fn secrets_in(mut file: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let mut all = Vec::new();
    while !file.is_empty() {
        let mut part = || {
            let (length, rest) = file.split_at_checked(2)?;
            let (part, rest) = rest.split_at_checked(u16::from_be_bytes(length.try_into().ok()?).into())?;
            file = rest;
            Some(part.to_vec())
        };
        let parts = [part()?, part()?, part()?, part()?, part()?].map(|p| p);
        (parts[1].is_empty() && parts[3] == b"MIT-MAGIC-COOKIE-1" && parts[4].len() == 16).then_some(())?;
        all.push((format!("{} {}", String::from_utf8_lossy(&parts[0]), String::from_utf8_lossy(&parts[2])), parts[4].clone()));
    }
    Some(all)
}

/// What happens to both.
#[derive(Clone, Debug)]
enum Act {
    Connect { door: usize, swap: bool },
    /// How it introduces itself: the ways to authenticate, versions, and whether it insists.
    Setup { n: usize, ways: Vec<&'static str>, versions: Vec<(u16, u16)>, must: u8 },
    Secret { n: usize, right: bool },
    Protocol { n: usize, major: u8, name: &'static str, ways: Vec<&'static str>, versions: Vec<(u16, u16)>, must: u8 },
    Register(usize, &'static str),
    Set(usize, Vec<Property>),
    Delete(usize, Vec<&'static str>),
    /// A message that is only a header. The number of XSMP is the right one.
    Simple { n: usize, major: u8, minor: u8, small: u8 },
    Request(usize, [u8; 8]),
    Close(usize),
    /// Without a word.
    Vanish(usize),
    LogOut,
    Save,
    SaveAs(&'static str),
    Restore,
    Reset,
    Ask,
}

const COOKIE: &str = "MIT-MAGIC-COOKIE-1";

fn property(r: &mut Random) -> Property {
    let commands: [&[&str]; 8] = [
        &["/usr/bin/kwrite", "-session", "a,b\\c"], &["konsole"], &["/usr/bin/nothing-like-this"], &[], &["dolphin", "", "$HOME/x y"], &["kate", "-n"], &["/usr/bin/kcalc", "#1 [x]", " a "], &["spectacle"],
    ];
    let array = |v: &[&str]| v.iter().map(|t| t.as_bytes().to_vec()).collect::<Vec<_>>();
    let (name, kind, values) = match r.below(9) {
        0 | 1 => ("Program", "ARRAY8", array(&[r.one(&["/usr/bin/kwrite", "kate", "", "/opt/Other/Thing", "xterm"])])),
        2 | 3 => ("RestartCommand", "LISTofARRAY8", array(r.one(&commands))),
        4 | 5 => {
            let word = r.one(&["one", "two", "a, b", "$x"]);
            ("DiscardCommand", "LISTofARRAY8", array(&["sh", "-c", &format!("echo '{word}' >> \"$HOME/discarded\"")]))
        }
        6 => ("RestartStyleHint", "CARD8", vec![vec![r.below(4) as u8]]),
        7 => ("UserID", "ARRAY8", array(&[r.one(&["root", "", "somebody"])])),
        _ => (r.one(&["Program", "RestartCommand", "Other", "RestartStyleHint"]), r.one(&["ARRAY8", "LISTofARRAY8", "CARD8", "?"]), array(r.one(&[&[], &["x"], &["x", "y"]]))),
    };
    Property { name: name.into(), kind: kind.into(), values }
}

impl Act {
    /// Everything that a good program does at the beginning.
    fn join(n: usize, r: &mut Random) -> Vec<Self> {
        let right = vec![(1, 0)];
        let mut all = vec![
            Self::Connect { door: r.below(2) as usize, swap: r.below(3) == 0 },
            Self::Simple { n, major: ICE, minor: ice::BYTE_ORDER, small: 2 },
            Self::Setup { n, ways: vec![COOKIE], versions: right.clone(), must: 0 },
            Self::Secret { n, right: true },
            Self::Protocol { n, major: r.one(&[1, 1, 1, 9]), name: "XSMP", ways: vec![COOKIE], versions: right, must: 0 },
            Self::Secret { n, right: true },
            Self::Register(n, r.one(&["", "", "", "10abc", "earlier"])),
            Self::Set(n, (0..r.below(6)).map(|_| property(r)).collect()),
        ];
        if r.below(4) > 0 {
            all.push(saved(n));
        }
        // Now and then something is wrong.
        if r.below(3) == 0 {
            let at = r.one(&[2, 2, 3, 4, 4, 4, 5, 6, 7]);
            let ways = r.one(&[vec![], vec!["other"], vec!["other", COOKIE], vec![COOKIE, COOKIE]]);
            let versions = r.one(&[vec![], vec![(2, 0)], vec![(2, 0), (1, 0)], vec![(1, 1)]]);
            all[at] = match (at, r.below(3)) {
                (2, 0) => Self::Setup { n, ways: vec![COOKIE], versions, must: 0 },
                (2, _) => Self::Setup { n, ways, versions: vec![(1, 0)], must: r.one(&[0, 1, 2]) },
                (3 | 5, _) => Self::Secret { n, right: false },
                (4, 0) => Self::Protocol { n, major: 1, name: "XSMP", ways: vec![COOKIE], versions, must: 0 },
                (4, _) => Self::Protocol { n, major: r.one(&[1, 2]), name: r.one(&["XSMP", "OTHER", "XSMP"]), ways, versions: vec![(1, 0)], must: r.one(&[0, 1, 7]) },
                _ => Self::Simple { n, major: XSMP, minor: r.below(20) as u8, small: r.below(3) as u8 },
            };
        }
        all
    }

    fn some(count: usize, r: &mut Random) -> Vec<Self> {
        if count == 0 || (r.below(5) == 0 && count < 7) {
            return Self::join(count, r);
        }
        let n = r.below(count as u64) as usize;
        let simple = |minor, small| Self::Simple { n, major: XSMP, minor, small };
        vec![match r.below(34) {
            0..=8 => simple(xsmp::SAVE_YOURSELF_DONE, r.one(&[0, 1, 1, 1, 1, 1, 3])),
            9 | 10 => simple(xsmp::SAVE_YOURSELF_PHASE_2_REQUEST, 0),
            11 | 12 => simple(xsmp::INTERACT_REQUEST, r.one(&[0, 1, 1, 2])),
            13..=15 => simple(xsmp::INTERACT_DONE, r.one(&[0, 0, 0, 1, 2])),
            16 => simple(xsmp::GET_PROPERTIES, 0),
            17 => Self::Set(n, (0..r.below(4)).map(|_| property(r)).collect()),
            18 => Self::Delete(n, r.one(&[vec![], vec!["Program"], vec!["DiscardCommand", "Other"]])),
            19 => Self::Close(n),
            20 => Self::Vanish(n),
            21 => {
                let mut what = [0; 8];
                what.iter_mut().take(5).for_each(|b| *b = r.one(&[0, 1, 1, 0, 2, 3]));
                // This one is known to be wrong in libSM.
                what[4] = r.one(&[0, 1]);
                Self::Request(n, what)
            }
            22 => Self::Simple { n, major: ICE, minor: r.one(&[ice::PING, ice::WANT_TO_CLOSE, ice::PING_REPLY, ice::NO_CLOSE, 13, 200]), small: 0 },
            23 => simple(r.one(&[2, 3, 6, 9, 10, 15, 17, 18, 19, 77]), 0),
            24..=26 => Self::LogOut,
            27 => Self::Save,
            28 => Self::SaveAs(r.one(&["mine", "with [brackets]", "ä"])),
            29 => Self::Restore,
            30 => Self::Reset,
            _ => Self::Ask,
        }]
    }

    fn act(self, side: &mut Side) -> Result<()> {
        let ways = |w: Writer, all: &[&str]| all.iter().fold(w, |w, way| w.string(way.as_bytes()));
        let versions = |w: Writer, all: &[(u16, u16)]| all.iter().fold(w, |w, (a, b)| w.u16(*a).u16(*b));
        match self {
            Self::Connect { door, swap } => side.connect(door, swap)?,
            Self::Setup { n, ways: w, versions: v, must } => {
                let start = (ICE, ice::CONNECTION_SETUP, [v.len() as u8, w.len() as u8]);
                side.send(n, |m| versions(ways(m.bytes(&[must, 0, 0, 0, 0, 0, 0, 0]).string(b"MIT").string(b"1.0"), &w), &v), start);
            }
            Self::Protocol { n, major, name, ways: w, versions: v, must } => {
                side.programs[n].major = major;
                let start = (ICE, ice::PROTOCOL_SETUP, [major, must]);
                side.send(n, |m| versions(ways(m.bytes(&[v.len() as u8, w.len() as u8, 0, 0, 0, 0, 0, 0]).string(name.as_bytes()).string(b"MIT").string(b"1.0"), &w), &v), start);
            }
            Self::Secret { n, right } => {
                let peer = side.programs[n].stream.peer_addr()?;
                let door = side.doors.iter().position(|d| d.contains('@') == peer.as_abstract_name().is_some()).context("no door")?;
                let mut secret = side.secrets.iter().find(|(name, _)| *name == format!("ICE {}", side.doors[door])).context("no secret")?.1.clone();
                secret[7] ^= u8::from(!right);
                side.send(n, |m| m.u16(16).bytes(&[0; 6]).bytes(&secret), (ICE, ice::AUTH_REPLY, [0; 2]));
            }
            Self::Register(n, name) => side.send(n, |m| m.array(name.as_bytes()), (1, xsmp::REGISTER_CLIENT, [0; 2])),
            Self::Set(n, all) => side.send(n, |m| m.properties(&all), (1, xsmp::SET_PROPERTIES, [0; 2])),
            Self::Delete(n, all) => side.send(n, |m| m.arrays(&all.iter().map(|t| t.as_bytes().to_vec()).collect::<Vec<_>>()), (1, xsmp::DELETE_PROPERTIES, [0; 2])),
            Self::Simple { n, major: ICE, minor: ice::BYTE_ORDER, small: 2 } => {
                let order = u8::from(side.programs[n].swap != cfg!(target_endian = "big"));
                side.send(n, |m| m, (ICE, ice::BYTE_ORDER, [order, 0]));
            }
            Self::Simple { n, major, minor, small } => side.send(n, |m| m, (major, minor, [small, 0])),
            Self::Request(n, what) => side.send(n, |m| m.bytes(&what), (1, xsmp::SAVE_YOURSELF_REQUEST, [0; 2])),
            Self::Close(n) => side.send(n, |m| m.arrays(&[b"I have to go".to_vec()]), (1, xsmp::CLOSE_CONNECTION, [0; 2])),
            Self::Vanish(n) => _ = side.programs[n].stream.shutdown(std::net::Shutdown::Both),
            // These are different on purpose.
            Self::LogOut if side.busy().1 || side.has_ended() => {}
            Self::Restore | Self::Reset if side.busy() != (false, false) => {}
            Self::LogOut => side.ask_to_end(),
            Self::Save => side.call::<()>("saveCurrentSession", &())?,
            Self::SaveAs(name) => side.call::<()>("saveCurrentSessionAs", &name)?,
            Self::Restore => side.call::<()>("restoreSession", &())?,
            Self::Reset => {
                side.call::<()>("resetLogout", &())?;
                side.log.add("kwin", "reset".into());
            }
            Self::Ask => {
                let mut sessions: Vec<String> = side.call("sessionList", &())?;
                sessions[1..].sort();
                let (current, down): (String, bool) = (side.call("currentSession", &())?, side.call("isShuttingDown", &())?);
                side.log.add("answers", format!("{sessions:?} {current:?} {down}"));
            }
        }
        Ok(())
    }
}

/// Wait until nothing moves any more.
fn quiet(sides: &[Side; 2]) -> Result<[Vec<String>; 2]> {
    let look = || -> Result<[Vec<String>; 2]> { Ok([sides[0].look()?, sides[1].look()?]) };
    let start = Instant::now();
    let (mut last, mut since) = (look()?, Instant::now());
    loop {
        thread::sleep(Duration::from_millis(5));
        let now = look()?;
        if now != last {
            (last, since) = (now, Instant::now());
        }
        // If they aren't the same yet, one may only be slower.
        let enough = if last[0] == last[1] { 60 } else { 2000 };
        if since.elapsed() > Duration::from_millis(enough) || start.elapsed() > Duration::from_secs(15) {
            return Ok(last);
        }
    }
}

fn both<T: Send>(sides: &mut [Side; 2], work: impl Fn(&mut Side) -> Result<T> + Sync) -> Result<[T; 2]> {
    let [a, b] = sides;
    let (a, b) = thread::scope(|s| {
        let a = s.spawn(|| work(a));
        (work(b), a.join())
    });
    Ok([b.map_err(|_| anyhow::anyhow!("KDE's side ended"))?.context(WHO[0])?, a.context(WHO[1])?])
}

fn start(settings: &str) -> Result<[Side; 2]> {
    let (a, b) = thread::scope(|s| {
        let a = s.spawn(|| Side::start(PROGRAMS[0], settings));
        (Side::start(PROGRAMS[1], settings), a.join())
    });
    Ok([b.map_err(|_| anyhow::anyhow!("KDE's side ended"))?.context(WHO[0])?, a.context(WHO[1])?])
}

fn differences(looks: &[Vec<String>; 2]) -> String {
    let missing = |a: &[String], b: &[String]| a.iter().filter(|l| !b.contains(l)).cloned().collect::<Vec<_>>().join("\n");
    format!("KDE's:\n{}\nours:\n{}", missing(&looks[0], &looks[1]), missing(&looks[1], &looks[0]))
}

/// The settings of somebody who has logged in before.
fn settings(r: &mut Random) -> String {
    // Time plays no part here.
    let mut out = String::from("[General]\nclientShutdownTimeoutSecs=1000\n");
    if r.below(2) == 0 {
        out += &format!("loginMode={}\n", r.one(&["restorePreviousLogout", "restoreSavedSession", "emptySession"]));
    }
    if r.below(3) == 0 {
        out += &format!("excludeApps={}\n", r.one(&["kate,xterm", "KWrite:thing", "/opt/other/thing"]));
    }
    for name in ["saved at previous logout", "saved by user", "other"] {
        if r.below(3) == 0 {
            continue;
        }
        let count = r.below(5);
        out += &format!("\n[Session: {name}]\ncount={count}\n");
        for n in 1..=count {
            let command = r.one(&["/usr/bin/kwrite,-session,1", "kate", "/usr/bin/nothing-like-this", "", "konsole,a b,$x", "/usr/bin/env,A=b"]);
            out += &format!("clientId{n}={}\nrestartCommand{n}={command}\nrestartStyleHint{n}={}\nprogram{n}=x\nuserId{n}={}\n", r.one(&["earlier", "10abc", "x"]), r.one(&[0, 0, 0, 1, 2, 3]), r.one(&["root", ""]));
            out += &format!("discardCommand{n}[$e]=sh,-c,echo '{}' >> \"$HOME/discarded\"\n", r.one(&["one", "two", "old"]));
        }
    }
    out
}

fn one_session(seed: u64) -> Result<usize> {
    let mut r = Random(seed * 7919 + 5);
    (0..5).for_each(|_| _ = r.below(2));
    let settings = settings(&mut r);
    let mut sides = start(&settings)?;
    let (mut story, mut programs, mut plan, mut done) = (vec![settings], 0, Vec::new(), 0);
    loop {
        let looks = quiet(&sides)?;
        ensure!(looks[0] == looks[1], "{}\nafter {story:#?}\nours said {}", differences(&looks), sides[1].world.end());
        if done == 70 {
            break;
        }
        if plan.is_empty() {
            plan = Act::some(programs, &mut r);
        }
        let act = plan.remove(0);
        story.push(format!("{act:?}"));
        programs += usize::from(matches!(act, Act::Connect { .. }));
        both(&mut sides, |side| act.clone().act(side)).with_context(|| format!("after {story:#?}"))?;
        done += 1;
    }
    Ok(done)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_sessions() -> Result<()> {
    let (next, done, bad) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let count = 60;
    thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= count {
                        break;
                    }
                    match one_session(n as u64) {
                        Ok(d) => _ = done.fetch_add(d, Ordering::Relaxed),
                        Err(e) => {
                            bad.fetch_add(1, Ordering::Relaxed);
                            println!("session {n}: {e:#}");
                        }
                    }
                }
            });
        }
    });
    println!("{} things done in {count} sessions: {} differ", done.into_inner(), bad.load(Ordering::Relaxed));
    ensure!(bad.into_inner() == 0, "not the same");
    Ok(())
}

fn saved(n: usize) -> Act { Act::Simple { n, major: 1, minor: xsmp::SAVE_YOURSELF_DONE, small: 1 } }

/// A program that does everything right until now.
fn good(n: usize) -> Vec<Act> {
    let right = vec![(1, 0)];
    vec![
        Act::Connect { door: n, swap: false }, Act::Simple { n, major: ICE, minor: ice::BYTE_ORDER, small: 2 }, Act::Setup { n, ways: vec![COOKIE], versions: right.clone(), must: 0 }, Act::Secret { n, right: true },
        Act::Protocol { n, major: 1, name: "XSMP", ways: vec![COOKIE], versions: right, must: 0 }, Act::Secret { n, right: true }, Act::Register(n, ""),
        Act::Set(n, vec![Property { name: b"Program".to_vec(), kind: b"ARRAY8".to_vec(), values: vec![b"kate".to_vec()] }]), saved(n),
    ]
}

fn join(side: &mut Side, n: usize) -> Result<()> {
    good(n).into_iter().try_for_each(|act| {
        if matches!(act, Act::Register(..)) {
            wait("the protocol", || Ok(side.is_in(n).then_some(())))?;
        }
        act.act(side)
    })
}

/// Logging out while programs save something else, and one of them doesn't answer. Only ours.
#[test]
#[ignore = "needs the finished system"]
fn log_out_while_saving() -> Result<()> {
    let mut side = Side::start(PROGRAMS[1], "[General]\nclientShutdownTimeoutSecs=1\n")?;
    let has = |side: &Side, who: &str, what: &str, times: usize| side.log.0.lock().unwrap().get(who).is_some_and(|l| l.iter().filter(|l| l.starts_with(what)).count() >= times);
    let wait_for = |side: &Side, who: &str, what: &str, times: usize| wait(what, || Ok(has(side, who, what, times).then_some(())));
    (0..2).try_for_each(|n| join(&mut side, n))?;
    // Once it answers a question, it knows everything from before.
    for (n, who) in ["program 0", "program 1"].into_iter().enumerate() {
        Act::Simple { n, major: 1, minor: xsmp::GET_PROPERTIES, small: 0 }.act(&mut side)?;
        wait_for(&side, who, "1 15 ", 1)?;
    }
    Act::Save.act(&mut side)?;
    side.ask_to_end();
    saved(0).act(&mut side)?;
    wait_for(&side, "program 0", "1 3 [1, 0", 2)?;
    ensure!(!has(&side, "program 0", "1 3 [2, 1", 1), "asked to log out before the other one had its time");
    wait_for(&side, "program 0", "1 3 [2, 1", 1)?;
    ensure!(!has(&side, "program 0", "1 9 ", 1), "had to end without an answer");
    (0..2).try_for_each(|n| saved(n).act(&mut side))?;
    wait_for(&side, "program 1", "1 9 ", 1)?;
    (0..2).try_for_each(|n| Act::Vanish(n).act(&mut side))?;
    wait_for(&side, "logout", "Ok(true)", 1)
}

/// A window that stays open ends the logout, and everything can begin again. Only ours.
#[test]
#[ignore = "needs the finished system"]
fn reset_in_the_middle() -> Result<()> {
    let mut side = Side::start(PROGRAMS[1], "[General]\nclientShutdownTimeoutSecs=1000\n")?;
    let count = |side: &Side, who: &str, what: &str| side.log.0.lock().unwrap().get(who).map_or(0, |l| l.iter().filter(|l| *l == what).count());
    let wait_for = |side: &Side, who: &str, what: &str, times: usize| wait(what, || Ok((count(side, who, what) == times).then_some(())));
    join(&mut side, 0)?;
    side.ask_to_end();
    wait_for(&side, "kwin", "state 1", 1)?;
    side.call::<()>("resetLogout", &())?;
    wait_for(&side, "logout", "Ok(false)", 1)?;
    wait_for(&side, "kwin", "state 0", 1)?;
    ensure!(!side.call::<bool>("isShuttingDown", &())?, "it still wants to end");
    side.ask_to_end();
    wait_for(&side, "kwin", "state 1", 2)?;
    saved(0).act(&mut side)?;
    wait_for(&side, "kwin", "state 2", 1)?;
    Act::Vanish(0).act(&mut side)?;
    wait_for(&side, "logout", "Ok(true)", 1)?;
    // Somebody asks again, because the first one has crashed.
    side.ask_to_end();
    wait_for(&side, "logout", "Ok(true)", 2)?;
    // Another one leaves everything alone.
    let files = |side: &Side| -> Result<Vec<_>> {
        let mut all: Vec<_> = fs::read_dir(side.world.folder.join("run"))?.flatten().map(|f| (f.file_name(), fs::read(f.path()).ok())).collect();
        all.sort();
        Ok(all)
    };
    let before = files(&side)?;
    ensure!(!side.world.command(PROGRAMS[1]).status()?.success() && files(&side)? == before, "a second one changed something");
    Ok(())
}

/// The old state is safe until the new one is, and the time for saving begins once everybody knows that they have to.
#[test]
#[ignore = "needs the finished system"]
fn careful_saving() -> Result<()> {
    let old = "[General]\nclientShutdownTimeoutSecs=1\n\n[Session: saved at previous logout]\ncount=1\nclientId1=x\nrestartCommand1=kate\ndiscardCommand1[$e]=sh,-c,echo gone >> \"$HOME/discarded\"\n";
    let mut side = Side::start(PROGRAMS[1], old)?;
    join(&mut side, 0)?;
    // The file that would take the place of the settings can't be written.
    fs::create_dir(side.world.folder.join(format!("config/ksmserverrc.{}", side.doors[0].rsplit('/').next().unwrap_or_default())))?;
    side.log.add("slow", "the compositor".into());
    side.ask_to_end();
    let has = |side: &Side, who: &str, what: &str| side.log.0.lock().unwrap().get(who).is_some_and(|l| l.iter().any(|l| l.starts_with(what)));
    wait("a question", || Ok(has(&side, "program 0", "1 3 [2, 1").then_some(())))?;
    thread::sleep(Duration::from_millis(500));
    ensure!(!has(&side, "kwin", "state 2"), "the compositor took all of the time");
    saved(0).act(&mut side)?;
    wait("the end", || Ok(has(&side, "kwin", "state 2").then_some(())))?;
    Act::Vanish(0).act(&mut side)?;
    wait("the answer", || Ok(has(&side, "logout", "Ok(true)").then_some(())))?;
    ensure!(side.world.read("home/discarded").is_none() && side.world.read("config/ksmserverrc").as_deref() == Some(old), "the old session is broken");
    Ok(())
}

/// Whatever comes from a program, the server goes on. Only ours.
#[test]
#[ignore = "needs the finished system"]
fn nonsense() -> Result<()> {
    let mut side = Side::start(PROGRAMS[1], "")?;
    let mut r = Random(4711);
    join(&mut side, 0)?;
    for n in 1..400 {
        side.connect(n, r.below(2) == 0)?;
        // How far it behaves.
        for act in good(n).into_iter().skip(1).take(r.below(9) as usize) {
            if let Act::Set(..) | Act::Register(..) | Act::Secret { .. } = act {
                thread::sleep(Duration::from_millis(1));
            }
            act.act(&mut side)?;
        }
        for _ in 0..r.below(5) {
            let mut bytes: Vec<u8> = (0..r.one(&[1, 8, 8, 8, 16, 24, 80])).map(|_| r.one(&[0, 0, 1, 2, 7, 255, r.0 as u8])).collect();
            if let (Some(length), 1..) = (bytes.get(4..8).map(|_| (r.below(4)) as u8), r.below(5)) {
                bytes[..8].copy_from_slice(&[r.below(3) as u8, r.below(20) as u8, r.below(4) as u8, r.below(4) as u8, length, 0, 0, 0]);
            }
            let _ = side.programs[n].stream.write_all(&bytes);
        }
        if r.below(2) == 0 {
            Act::Vanish(n).act(&mut side)?;
        }
    }
    ensure!(!side.call::<bool>("isShuttingDown", &())?, "somebody made it log out");
    Act::Simple { n: 0, major: 1, minor: xsmp::GET_PROPERTIES, small: 0 }.act(&mut side)?;
    wait("an answer", || Ok(side.log.0.lock().unwrap()["program 0"].iter().any(|l| l.starts_with("1 15 ")).then_some(())))?;
    println!("400 programs, most of them mad: {} kB of its own", side.world.cost()?.0);
    // This one says that it has 32 MB to tell.
    let n = side.programs.len();
    side.connect(n, false)?;
    side.programs[n].stream.write_all(&[0, 1, 0, 0, 0, 0, 0x40, 0])?;
    wait("the end of a long story", || Ok(side.log.0.lock().unwrap().get(&format!("program {n}")).is_some_and(|l| l.iter().any(|l| l == "the end")).then_some(())))?;
    Ok(())
}

/// Several want to ask people something, and the one that may is suddenly gone.
#[test]
#[ignore = "needs KDE's program"]
fn turns() -> Result<()> {
    let mut sides = start("[General]\nclientShutdownTimeoutSecs=1000\n")?;
    let simple = |n, minor, small| Act::Simple { n, major: 1, minor, small };
    let asks = |n| simple(n, xsmp::INTERACT_REQUEST, 1);
    let end = vec![Act::LogOut, asks(0), asks(1), asks(2), Act::Vanish(0), simple(1, xsmp::INTERACT_DONE, 0), saved(1), Act::Vanish(2), Act::Vanish(1)];
    for act in [good(0), good(1), good(2), end].concat() {
        both(&mut sides, |side| act.clone().act(side))?;
        let looks = quiet(&sides)?;
        ensure!(looks[0] == looks[1], "{}\nafter {act:?}", differences(&looks));
    }
    ensure!(sides[1].log.0.lock().unwrap()["logout"] == ["Ok(true)"], "nobody is left, but it isn't over");
    Ok(())
}

/// Programs that don't answer, and don't end.
#[test]
#[ignore = "needs KDE's program"]
fn patience() -> Result<()> {
    let mut sides = start("[General]\nclientShutdownTimeoutSecs=2\n")?;
    // One saves, one says nothing, and one wants to be the last and then says nothing.
    let last = Act::Simple { n: 2, major: 1, minor: xsmp::SAVE_YOURSELF_PHASE_2_REQUEST, small: 0 };
    let steps: Vec<Act> = [good(0), good(1), good(2), vec![Act::LogOut, saved(0), last]].concat();
    for act in steps {
        both(&mut sides, |side| act.clone().act(side))?;
        let looks = quiet(&sides)?;
        ensure!(looks[0] == looks[1], "{}\nafter {act:?}", differences(&looks));
    }
    // Nobody says more. How long each step takes is part of the comparison.
    let times = both(&mut sides, |side| {
        let start = Instant::now();
        let mut times = Vec::new();
        for (who, what) in [("program 2", "1 17 "), ("program 1", "1 9 "), ("logout", "Ok(true)")] {
            wait(what, || Ok(side.log.0.lock().unwrap().get(who).is_some_and(|l| l.iter().any(|l| l.starts_with(what))).then_some(())))?;
            times.push((start.elapsed().as_millis() + 500) / 1000);
        }
        Ok(times)
    })?;
    println!("programs have to end after {:?} seconds", times);
    ensure!(times[0] == times[1], "other times");
    let looks = quiet(&sides)?;
    ensure!(looks[0] == looks[1], "{}", differences(&looks));
    // Both clean up.
    let left = both(&mut sides, |side| {
        let number = side.doors[0].rsplit('/').next().unwrap_or_default().to_owned();
        std::process::Command::new("kill").arg(&number).status()?;
        wait("the end", || Ok((!side.world.running()).then_some(())))?;
        Ok((fs::exists(format!("/tmp/.ICE-unix/{number}"))?, side.world.read("run/KSMserver__7").is_some(), side.world.end().split(' ').next().map(str::to_owned)))
    })?;
    ensure!(left[0] == left[1], "left behind: {left:?}");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    let sides = start("")?;
    let faces: Vec<_> = sides.iter().map(|s| interfaces(&s.bus, NAME, "/KSMServer")).collect::<Result<_>>()?;
    ensure!(faces[0] == faces[1], "interfaces {faces:#?}");
    thread::sleep(Duration::from_secs(1));
    let mut all = Vec::new();
    for (side, who) in sides.iter().zip(WHO) {
        let (own, with_libraries, time) = side.world.cost()?;
        println!("{who}: {own} kB of its own, {with_libraries} kB with libraries, {time} ms on the processor");
        all.push(own);
    }
    ensure!(all[1] < all[0], "ours needs more");
    Ok(())
}
