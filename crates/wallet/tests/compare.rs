// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our wallet next to KDE's ksecretd and kwalletd6. The passwords are made up. Only for tests/services/compare.sh, which
//! sets everything up.
use anyhow::{Context, Result, bail, ensure};
use saphirre_kde::plain::plain;
use saphirre_kde::testing::{OURS, Random, WINDOWS, World, interface, windows};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};
use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator, fdo::DBusProxy};
use zbus::message::Type;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, StructureBuilder, Value};

#[path = "compare/own.rs"]
mod own;

const PROGRAMS: [&str; 2] = ["KDE's", "ours"];
const KDE: usize = 0;
const NAMES: [&str; 5] = ["org.kde.ksecretd", "org.kde.secretservicecompat", "org.freedesktop.secrets", "org.kde.kwalletd6", "org.freedesktop.impl.portal.desktop.kwallet"];
const KWALLET: [&str; 3] = ["org.kde.kwalletd6", "/modules/kwalletd6", "org.kde.KWallet"];
const SERVICE: [&str; 3] = ["org.freedesktop.secrets", "/org/freedesktop/secrets", "org.freedesktop.Secret.Service"];
const COLLECTION: &str = "org.freedesktop.Secret.Collection";
const ITEM: &str = "org.freedesktop.Secret.Item";
const APP: &str = "test";
const PASSWORD: &str = "päss_word";
const PATIENCE: Duration = Duration::from_secs(8);

/// The same as the PAM module: a key from the password, and the environment a bit later
const LOGIN: &str = r#"#!/usr/bin/python3 -I
import hashlib, os, socket, sys
password, program = sys.argv[1:3]
place = os.environ["HOME"] + "/.local/share/kwalletd"
os.makedirs(place, 0o700, exist_ok=True)
file = place + "/kdewallet.salt"
if not os.path.exists(file):
    with open(file, "wb") as f:
        f.write(bytes(range(56)))
with open(file, "rb") as f:
    key = hashlib.pbkdf2_hmac("sha512", password.encode(), f.read(), 50000, 56)
name = os.environ["HOME"] + "/login"
if os.path.exists(name):
    os.unlink(name)
s = socket.socket(socket.AF_UNIX)
s.bind(name)
s.listen(5)
r, w = os.pipe()
os.write(w, key)
os.close(w)
if os.fork() == 0:
    c = socket.socket(socket.AF_UNIX)
    c.connect(name)
    c.sendall(b"FROM_LOGIN=1\nHOME=" + os.environ["HOME"].encode() + b"\n")
    os._exit(0)
os.set_inheritable(r, True)
os.set_inheritable(s.fileno(), True)
os.environ["PAM_KWALLET5_LOGIN"] = name
os.execv(program, [program, "--pam-login", str(r), str(s.fileno())])
"#;

/// A program that starts this way knows the password.
fn login() -> String { format!("/tmp/login.py {PASSWORD}") }

struct Side {
    world: World,
    bus: Connection,
    /// KDE's needs two programs.
    second: Option<Child>,
    is_kde: bool,
    /// Questions that we have seen already
    asked: usize,
    handle: i32,
    session: OwnedObjectPath,
}

impl Drop for Side {
    fn drop(&mut self) { self.end(); }
}

/// For comparing: without the order of things that have none, and bytes as letters
fn show(value: &Value<'_>) -> Json {
    match value {
        Value::Array(all) if all.element_signature() == "y" => json!(all.iter().filter_map(|b| b.downcast_ref::<u8>().ok()).map(|b| format!("{b:02x}")).collect::<String>()),
        Value::Array(all) => {
            let mut all: Vec<_> = all.iter().map(show).collect();
            all.sort_by_key(Json::to_string);
            json!(all)
        }
        Value::Dict(all) => json!(all.iter().map(|(k, v)| (show(k).to_string(), show(v))).collect::<BTreeMap<_, _>>()),
        Value::Structure(all) => json!(all.fields().iter().map(show).collect::<Vec<_>>()),
        Value::Value(inner) => json!({ inner.value_signature().to_string(): show(inner) }),
        Value::Str(text) => json!(text.as_str()),
        Value::ObjectPath(path) => json!(path.as_str()),
        other => json!(other.to_string()),
    }
}

impl Side {
    fn new(which: usize) -> Result<Self> { Self::with(which, &login()) }

    fn with(which: usize, before: &str) -> Result<Self> {
        windows("wallet")?;
        fs::write("/tmp/login.py", LOGIN)?;
        Command::new("chmod").args(["+x", "/tmp/login.py"]).status()?;
        let mut world = World::new("")?;
        world.variables = [("QT_QPA_PLATFORM", "offscreen"), ("XDG_DATA_DIRS", "/usr/share"), ("LANG", "de_DE.UTF-8"), ("LD_PRELOAD", if which == KDE { WINDOWS } else { "" })].map(|(k, v)| (k.into(), v.into())).into();
        world.write("config/kwalletrc", "[Wallet]\nFirst Use=false\n")?;
        let bus = world.session.connect()?;
        let mut side = Self { world, bus, second: None, is_kde: which == KDE, asked: 0, handle: -1, session: OwnedObjectPath::default() };
        side.start(before)?;
        Ok(side)
    }

    fn start(&mut self, before: &str) -> Result<()> {
        let program = if self.is_kde { "/usr/bin/ksecretd".into() } else { format!("{OURS}/wallet") };
        self.bus = self.world.start(format!("{before} {program}").trim(), NAMES[0])?;
        if self.is_kde {
            self.wait_for(NAMES[2])?;
            self.second = Some(self.world.command("/usr/bin/kwalletd6").spawn()?);
        }
        NAMES.iter().try_for_each(|n| self.wait_for(n))?;
        self.session = self.call(SERVICE, "OpenSession", &("plain", Value::from("")))?.body().deserialize::<(OwnedValue, OwnedObjectPath)>()?.1;
        Ok(())
    }

    fn wait_for(&mut self, name: &str) -> Result<()> {
        let (start, names) = (Instant::now(), DBusProxy::new(&self.bus)?);
        while !names.name_has_owner(name.try_into()?)? {
            ensure!(start.elapsed() < PATIENCE, "nobody is {name}: {}", self.world.end());
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    /// The way that the end of a session ends it
    fn end(&mut self) {
        // KDE's writes five seconds after a change, and loses what is new when it's ended before that.
        if self.is_kde {
            self.ask(SERVICE, "Lock", vec![vec![ObjectPath::from_static_str(WALLET).expect("path")].into()]);
        }
        if let Some(mut second) = self.second.take() {
            let _ = second.kill();
            let _ = second.wait();
        }
        let _ = self.world.quit();
        self.handle = -1;
    }

    fn restart(&mut self, before: &str) -> Result<()> {
        self.end();
        self.start(before)
    }

    /// The same files, but the other program
    fn swap(&mut self, before: &str) -> Result<()> {
        self.end();
        self.is_kde = !self.is_kde;
        for (name, value) in &mut self.world.variables {
            if name == "LD_PRELOAD" {
                *value = if self.is_kde { WINDOWS } else { "" }.into();
            }
        }
        self.start(before)
    }

    fn call(&self, [service, path, interface]: [&str; 3], method: &str, what: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> zbus::Result<zbus::Message> { self.bus.call_method(Some(service), path, Some(interface), method, what) }

    /// Whatever comes back, or the name of the error
    fn ask(&self, place: [&str; 3], method: &str, what: Vec<Value<'static>>) -> Json {
        let reply = if what.is_empty() { self.call(place, method, &()) } else {
            let mut body = StructureBuilder::new();
            for value in what {
                body = body.append_field(value);
            }
            self.call(place, method, &body.build().expect("body"))
        };
        match reply {
            Ok(reply) if reply.body().signature().to_string().is_empty() => json!(null),
            Ok(reply) => {
                let body = reply.body();
                match body.deserialize::<zbus::zvariant::Structure<'_>>() {
                    Ok(all) if all.fields().len() == 1 => show(&all.fields()[0]),
                    Ok(all) => show(&Value::Structure(all)),
                    Err(e) => json!(format!("? {e}")),
                }
            }
            Err(zbus::Error::MethodError(name, ..)) => json!({ "error": name.as_str() }),
            Err(e) => json!(format!("? {e}")),
        }
    }

    fn kwallet(&self, method: &str, what: Vec<Value<'static>>) -> Json { self.ask(KWALLET, method, what) }

    /// One of those with a handle in front, and the name of the program at the end
    fn wallet(&self, method: &str, what: &[Value<'static>]) -> Json {
        let mut all = vec![Value::from(self.handle)];
        all.extend(what.iter().map(|v| v.try_clone().expect("value")));
        all.push(APP.into());
        self.kwallet(method, all)
    }

    fn open(&mut self) -> Result<()> {
        self.handle = self.call(KWALLET, "open", &("kdewallet", 0i64, APP))?.body().deserialize()?;
        ensure!(self.handle > 0, "it doesn't open: {}", self.world.end());
        Ok(())
    }

    fn property(&self, path: &str, interface: &'static str, name: &'static str) -> Json { self.ask([SERVICE[0], path, "org.freedesktop.DBus.Properties"], "Get", vec![interface.into(), name.into()]) }

    fn find(&self, about: &[(&str, &str)]) -> Result<Vec<String>> {
        let about: HashMap<&str, &str> = about.iter().copied().collect();
        let (mut open, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = self.call(SERVICE, "SearchItems", &about)?.body().deserialize()?;
        open.extend(locked);
        Ok(open.into_iter().map(|p| p.to_string()).collect())
    }

    /// Everything that programs can see of all entries, without their paths
    fn everything(&self) -> Result<BTreeSet<String>> {
        self.find(&[])?.iter().map(|path| Ok(self.one(path))).collect()
    }

    fn one(&self, path: &str) -> String {
        let secret = self.ask([SERVICE[0], path, ITEM], "GetSecret", vec![ObjectPath::from(self.session.clone()).into()]);
        let about = self.property(path, ITEM, "Attributes");
        json!([self.property(path, ITEM, "Label"), about, self.property(path, ITEM, "Type"), secret[2], secret[3]]).to_string()
    }

    fn log(&mut self) -> String { self.world.end() }

    /// The next question. KDE's texts have formatting.
    fn question(&mut self) -> Result<Json> {
        let start = Instant::now();
        loop {
            let all = self.world.read("home/asked").unwrap_or_default();
            if let Some(line) = all.split_inclusive('\n').nth(self.asked).and_then(|l| l.strip_suffix('\n')) {
                self.asked += 1;
                let ask: Json = serde_json::from_str(line)?;
                let fields: Vec<_> = ask["fields"].as_array().into_iter().flatten().map(|f| json!([f["label"], f["text"], f["open"]])).collect();
                return Ok(json!([ask["title"], plain(ask["text"].as_str().unwrap_or_default()), fields, ask["keep"]]));
            }
            ensure!(start.elapsed() < PATIENCE, "it doesn't ask: {}", self.log());
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn is_quiet(&self) -> bool {
        thread::sleep(Duration::from_millis(300));
        self.world.read("home/asked").unwrap_or_default().lines().count() == self.asked
    }

    /// Nothing closes the window.
    fn say(&self, password: Option<&str>) -> Result<()> { self.say_all(&password.into_iter().collect::<Vec<_>>()) }

    fn say_all(&self, texts: &[&str]) -> Result<()> {
        let what = if texts.is_empty() { json!({}) } else { json!({ "texts": texts, "kept": false, "without": false }) };
        self.world.write("home/say-new", &what.to_string())?;
        Ok(fs::rename(self.world.folder.join("home/say-new"), self.world.folder.join("home/say"))?)
    }

    fn secret(&self, value: &[u8], kind: &str) -> Value<'static> { Value::from((self.session.clone(), Vec::<u8>::new(), value.to_vec(), kind.to_owned())) }

    /// How the question on this path ends
    fn prompt(&self, path: &str) -> Result<Prompt> {
        let rule = MatchRule::builder().msg_type(Type::Signal).interface("org.freedesktop.Secret.Prompt")?.path(path.to_owned())?.build();
        let mut messages = MessageIterator::for_match_rule(rule, &self.bus, Some(16))?;
        self.call([SERVICE[0], path, "org.freedesktop.Secret.Prompt"], "Prompt", &"")?;
        let (sender, answer) = channel();
        thread::spawn(move || sender.send(messages.next().and_then(|m| Some(show(&Value::Structure(m.ok()?.body().deserialize().ok()?))))));
        Ok(Prompt(answer))
    }

    /// `open` waits for the user, so this does it next to everything else.
    fn open_later(&self, wallet: &'static str) -> Receiver<i32> {
        let (sender, answer) = channel();
        let bus = self.world.session.connect();
        thread::spawn(move || {
            let reply = bus.ok()?.call_method(Some(KWALLET[0]), KWALLET[1], Some(KWALLET[2]), "open", &(wallet, 0i64, APP)).ok()?;
            sender.send(reply.body().deserialize().ok()?).ok()
        });
        answer
    }
}

/// Only what isn't the same, and not all of it
fn differ(first: &BTreeSet<String>, second: &BTreeSet<String>) -> String {
    let some = |a: &BTreeSet<String>, b| a.difference(b).take(6).cloned().collect::<Vec<_>>();
    format!("{} and {} entries\nonly the first: {:#?}\nonly the second: {:#?}", first.len(), second.len(), some(first, second), some(second, first))
}

struct Prompt(Receiver<Option<Json>>);

impl Prompt {
    fn end(self) -> Result<Json> { self.0.recv_timeout(PATIENCE)?.context("no answer") }
}

/// Both agree on this in the end. KDE's second program hears a bit later about what the first one has done.
fn same(sides: &[Side; 2], what: &str, ask: impl Fn(&Side) -> Json) -> Result<Json> {
    let start = Instant::now();
    loop {
        let [kde, ours] = [ask(&sides[0]), ask(&sides[1])];
        if kde == ours {
            return Ok(ours);
        }
        if start.elapsed() > Duration::from_millis(1500) {
            bail!("{what}\nKDE's: {kde}\n ours: {ours}");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// None of them is a part of another one, because KDE's `hasFolder` mixes those up.
const FOLDERS: [&str; 5] = ["Passwords", "Form Data", "ä ö", "100%", "x;y"];
/// Names with their type. KDE's leaves out what looks like a number at the end of a label, such as `x__3_`, and keeps one entry for each type of the same name.
const KEYS: [(&str, i32); 9] = [("mail", 1), ("a/b", 1), ("Schlüssel 🦀", 1), ("x__3", 1), ("%20", 1), ("bytes", 2), ("raw/", 2), ("pairs", 3), ("more \"pairs\"", 3)];
const TEXTS: [&str; 5] = ["secret", "", "pä🦀ss", "a\nb\tc", "{\"a\":1}"];

/// Qt's map of texts in bytes
fn pairs(all: &[(&str, &str)]) -> Vec<u8> {
    let mut out = (all.len() as u32).to_be_bytes().to_vec();
    for text in all.iter().flat_map(|(k, v)| [k, v]) {
        let letters: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        out.extend((letters.len() as u32).to_be_bytes());
        out.extend(letters);
    }
    out
}

fn bytes(r: &mut Random) -> Vec<u8> {
    let size = r.one(&[0, 1, 2, 3, 30]);
    (0..size).map(|_| r.below(256) as u8).collect()
}

/// Something that changes a wallet, in the way of KDE's programs
fn change(r: &mut Random) -> (&'static str, Vec<Value<'static>>) {
    let folder = r.one(&FOLDERS);
    let (key, kind) = r.one(&KEYS);
    match r.below(10) {
        0 => ("createFolder", vec![folder.into()]),
        1 if r.below(3) == 0 => ("removeFolder", vec![folder.into()]),
        2 => ("removeEntry", vec![folder.into(), key.into()]),
        // KDE's encodes bytes twice when it renames them.
        3 => {
            let old = r.one(&KEYS[..5]).0;
            ("renameEntry", vec![folder.into(), old.into(), r.one(&KEYS[..5]).0.into()])
        }
        _ => {
            let value = match kind {
                1 if r.below(2) == 0 => return ("writePassword", vec![folder.into(), key.into(), r.one(&TEXTS).into()]),
                1 => r.one(&TEXTS).as_bytes().to_vec(),
                2 => bytes(r),
                _ => pairs(r.one(&[&[][..], &[("a", "1")], &[("ä", ""), ("ö ", "🦀")]])),
            };
            match kind {
                2 if r.below(2) == 0 => ("writeEntry", vec![folder.into(), key.into(), value.into()]),
                3 if r.below(2) == 0 => ("writeMap", vec![folder.into(), key.into(), value.into()]),
                _ => ("writeEntry", vec![folder.into(), key.into(), value.into(), kind.into()]),
            }
        }
    }
}

/// Everything that KDE's programs can ask
fn look(sides: &[Side; 2], done: &str) -> Result<usize> {
    let mut count = 0;
    let mut ask = |method: &str, what: &[Value<'static>]| {
        count += 1;
        same(sides, &format!("{method} {what:?} after {done}"), |s| s.wallet(method, what))
    };
    // KDE's names all of them twice if the wallet was opened after its start, and forgets the empty ones now and then.
    let is_full = |s: &Side, folder: &str| s.wallet("entryList", &[folder.to_owned().into()]) != json!([]);
    same(sides, &format!("folderList after {done}"), |s| {
        let mut all = s.wallet("folderList", &[]);
        if let Some(all) = all.as_array_mut() {
            all.dedup_by(|a, b| s.is_kde && a == b);
            all.retain(|f| f.as_str().is_some_and(|f| is_full(s, f)));
        }
        all
    })?;
    for folder in FOLDERS {
        for method in ["entryList", "mapList", "passwordList"] {
            ask(method, &[folder.into()])?;
        }
        if is_full(&sides[1], folder) {
            ask("hasFolder", &[folder.into()])?;
        }
        // With empty bytes anywhere in the folder, KDE's finds nothing at all.
        let [kde, ours] = [&sides[0], &sides[1]].map(|s| s.wallet("entriesList", &[folder.into()]));
        let is_empty = kde == json!({}) && ours.as_object().is_some_and(|all| all.values().any(|v| v["ay"] == ""));
        ensure!(is_empty || kde == ours, "entriesList {folder} after {done}\n{kde}\n{ours}");
        for (key, kind) in KEYS {
            // Something of the wrong type isn't the same, and KDE's says nothing for maps that aren't there.
            let methods: &[&str] = match kind { 1 => &["readPassword", "readPasswordList"], 2 => &[], _ => &["readMap", "readMapList"] };
            for method in ["hasEntry", "entryType", "readEntry", "readEntryList"].iter().chain(methods) {
                ask(method, &[folder.into(), key.into()])?;
            }
        }
    }
    Ok(count)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_kwallet() -> Result<()> {
    let mut r = Random(1);
    let mut sides = [Side::new(0)?, Side::new(1)?];
    let mut count = 0;
    for round in 0..4 {
        for side in &mut sides {
            side.open()?;
        }
        let mut done = Vec::new();
        count += look(&sides, &format!("round {round}"))?;
        for step in 0..60 {
            let (method, what) = change(&mut r);
            done.push(format!("{method} {what:?}"));
            let [kde, ours] = [&sides[0], &sides[1]].map(|s| s.wallet(method, &what));
            ensure!(kde == ours, "round {round}, {:#?}\n{kde} {ours}", &done[done.len().saturating_sub(12)..]);
            if method == "createFolder" {
                let ours = sides.iter().find(|s| !s.is_kde).context("ours")?;
                ensure!(ours.wallet("hasFolder", &what) == json!("true"), "ours forgets {what:?}");
            }
            if step % 12 == 11 {
                count += look(&sides, &format!("round {round}, {:#?}", &done[done.len().saturating_sub(12)..]))?;
            }
        }
        let [kde, ours] = [sides[0].everything()?, sides[1].everything()?];
        ensure!(kde == ours, "round {round}, {}", differ(&kde, &ours));
        ensure!(!ours.is_empty(), "nothing to compare");
        // Everybody goes on with the files of the other one.
        let login = login();
        for side in &mut sides {
            side.swap(&login)?;
        }
        sides.swap(0, 1);
        let again = [sides[0].everything()?, sides[1].everything()?];
        ensure!(again[0] == ours, "round {round}, KDE's with our files: {}\n{}", differ(&ours, &again[0]), sides[0].log());
        ensure!(again[1] == kde, "round {round}, ours with KDE's files: {}\n{}", differ(&kde, &again[1]), sides[1].log());
        println!("round {round}: {} entries", ours.len());
    }
    println!("{count} answers of KWallet, 0 differ");
    Ok(())
}

const LABELS: [&str; 8] = ["mail", "Passwords/mail", "a/b/c", "x/", "/y", "ä 🦀/%", "x__3", "same"];
const KINDS: [&str; 4] = ["text/plain", "text/plain; charset=utf8", "application/octet-stream", ""];
const DEFAULT: &str = "/org/freedesktop/secrets/aliases/default";
const WALLET: &str = "/org/freedesktop/secrets/collection/kdewallet";

/// The first entry with this number, on both sides
fn numbered(sides: &[Side; 2], number: u64) -> Result<Option<[String; 2]>> {
    let number = number.to_string();
    let mut all = [sides[0].find(&[("n", &number)])?, sides[1].find(&[("n", &number)])?];
    ensure!(all[0].len() == all[1].len(), "{number}: {all:?}");
    // There can be several, and each side has them in an order of its own.
    for (side, all) in sides.iter().zip(&mut all).filter(|(_, all)| all.len() > 1) {
        all.sort_by_cached_key(|path| side.one(path));
    }
    Ok(all[0].pop().zip(all[1].pop()).map(|(a, b)| [a, b]))
}

/// The paths can have other numbers.
fn tidy(answer: Json) -> Json { if answer[0].as_str().is_some_and(|p| p.starts_with(WALLET)) { json!("made") } else { answer } }

#[test]
#[ignore = "needs KDE's program"]
fn same_secrets() -> Result<()> {
    let mut r = Random(2);
    let mut sides = [Side::new(0)?, Side::new(1)?];
    let (mut done, mut count, mut worked) = (Vec::new(), 0, 0);
    for step in 0..400u64 {
        let number = r.below(40);
        let about = |n: u64, more: bool| {
            let mut all = HashMap::from([("n".to_owned(), n.to_string())]);
            if more {
                all.extend([("xdg:schema".to_owned(), "org.example.Mail".to_owned()), ("ä".to_owned(), String::new())]);
            }
            all
        };
        let kind = r.one(&KINDS);
        let value = if kind.starts_with("text") { r.one(&TEXTS).as_bytes().to_vec() } else { bytes(&mut r) };
        let (what, label, more) = (r.below(12), r.one(&LABELS), r.below(2) == 0);
        let place = r.one(&[DEFAULT, WALLET]);
        let paths = numbered(&sides, number)?;
        let replace = r.below(3) > 0;
        // KDE's also replaces one that has more words about it than these ones, and `own_rules` shows that ours doesn't.
        let has_more = what > 5 && replace && paths.is_some() && !sides[1].find(&[("n", &number.to_string()), ("ä", "")])?.is_empty();
        let more = more || has_more;
        done.push(format!("{step}: {what} {number} {label:?} {kind:?} {value:?} {more} {replace} at {paths:?}"));
        let recent = &done[done.len().saturating_sub(10)..];
        let mut answers = Vec::new();
        for (n, side) in sides.iter().enumerate() {
            let path = paths.as_ref().map(|p| p[n].clone());
            let set = |name: &'static str, value: Value<'static>| {
                let Some(path) = &path else { return json!("nothing") };
                side.ask([SERVICE[0], path, "org.freedesktop.DBus.Properties"], "Set", vec![ITEM.into(), name.into(), Value::Value(Box::new(value))])
            };
            answers.push(match (what, &path) {
                (0, Some(path)) => side.ask([SERVICE[0], path, ITEM], "Delete", vec![]),
                // KDE's gives it a new name in the file even if it's the same label.
                (1, Some(path)) if side.property(path, ITEM, "Label")["s"] == label => json!("the same"),
                (1, _) => set("Label", label.into()),
                (2, _) => set("Attributes", about(number, more).into()),
                (3, _) => set("Type", "org.example.Other".into()),
                (4 | 5, Some(path)) => side.ask([SERVICE[0], path, ITEM], "SetSecret", vec![side.secret(&value, kind)]),
                _ => {
                    let properties = HashMap::from([("org.freedesktop.Secret.Item.Label".to_owned(), Value::from(label)), ("org.freedesktop.Secret.Item.Attributes".to_owned(), about(number, more).into())]);
                    tidy(side.ask([SERVICE[0], place, COLLECTION], "CreateItem", vec![properties.into(), side.secret(&value, kind), replace.into()]))
                }
            });
        }
        ensure!(answers[0] == answers[1], "{recent:#?}\n{answers:?}");
        worked += usize::from(answers[0].get("error").is_none());
        if step % 10 == 9 {
            let [kde, ours] = [sides[0].everything()?, sides[1].everything()?];
            ensure!(kde == ours, "{recent:#?}\n{}", differ(&kde, &ours));
            count += ours.len();
        }
        if step % 100 == 99 {
            let before = sides[0].everything()?;
            for side in &mut sides {
                side.swap(&login())?;
            }
            sides.swap(0, 1);
            let again = [sides[0].everything()?, sides[1].everything()?];
            ensure!(again[0] == before, "KDE's with our files: {}\n{}", differ(&before, &again[0]), sides[0].log());
            ensure!(again[1] == before, "ours with KDE's files: {}\n{}", differ(&before, &again[1]), sides[1].log());
        }
    }
    ensure!(count > 200 && worked > 200, "only {count} compared, {worked} worked");
    println!("400 steps, {worked} worked, {count} entries, 0 differ");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_windows() -> Result<()> {
    let mut sides = [Side::new(0)?, Side::new(1)?];
    for side in &mut sides {
        side.open()?;
        ensure!(side.wallet("writePassword", &["f".into(), "k".into(), "x".into()]) == json!("0"), "not written");
        side.restart("")?;
    }
    let mut count = 0;
    let mut same = |sides: &mut [Side; 2], what: &str| -> Result<Json> {
        let (kde, ours) = (sides[0].question()?, sides[1].question()?);
        count += 1;
        ensure!(kde == ours, "{what}\nKDE's: {kde}\n ours: {ours}");
        Ok(ours)
    };
    // The first one is wrong.
    let opened = [&sides[0], &sides[1]].map(|s| s.open_later("kdewallet"));
    let first = same(&mut sides, "first")?;
    ensure!(first[1].as_str().is_some_and(|t| t.contains("„kdewallet“") || t.contains("kdewallet")), "{first}");
    sides.iter().try_for_each(|s| s.say(Some("wrong")))?;
    let second = same(&mut sides, "wrong password")?;
    ensure!(second != first, "{second}");
    sides.iter().try_for_each(|s| s.say(Some(PASSWORD)))?;
    for (side, opened) in sides.iter_mut().zip(opened) {
        side.handle = opened.recv_timeout(PATIENCE)?;
        ensure!(side.wallet("readPassword", &["f".into(), "k".into()]) == json!("x"), "it has something else in it");
    }
    // Nobody asks a second time.
    ensure!(sides.iter().all(|s| s.open_later("kdewallet").recv_timeout(PATIENCE).is_ok_and(|h| h > 0) && s.is_quiet()), "asked again");
    // The way of other programs, with a user who doesn't want to at first
    let mut ends = Vec::new();
    for says in [None, Some(PASSWORD)] {
        let mut prompts = Vec::new();
        for side in &sides {
            let path = ObjectPath::try_from(WALLET)?;
            if says.is_none() {
                ensure!(side.ask(SERVICE, "Lock", vec![vec![path.clone()].into()]) == json!([[WALLET], "/"]), "not locked");
            }
            ensure!(side.property(WALLET, COLLECTION, "Locked") == json!({ "b": "true" }), "not locked");
            let answer = side.ask(SERVICE, "Unlock", vec![vec![path].into()]);
            prompts.push(side.prompt(answer[1].as_str().context("no question")?)?);
        }
        same(&mut sides, "to unlock")?;
        sides.iter().try_for_each(|s| s.say(says))?;
        let ended: Vec<Json> = prompts.into_iter().map(Prompt::end).collect::<Result<_>>()?;
        ensure!(ended[0] == ended[1], "{ended:?}");
        ends.push(ended[1].clone());
    }
    ensure!(ends[0][0] == json!("true") && ends[1] == json!(["false", { "ao": [WALLET] }]), "{ends:?}");
    println!("{count} questions, 0 differ");
    Ok(())
}

/// Two programs that others have written for it
#[test]
#[ignore = "needs KDE's program"]
fn same_tools() -> Result<()> {
    let sides = [Side::new(0)?, Side::new(1)?];
    let run = |side: &Side, command: &str, input: &str| -> Result<String> {
        let mut child = side.world.command(command).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        child.stdin.take().context("no input")?.write_all(input.as_bytes())?;
        let out = child.wait_with_output()?;
        let mut lines: Vec<_> = String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.starts_with("created") && !l.starts_with("modified") && !l.starts_with("[/")).map(str::to_owned).collect();
        // Attributes come in any order.
        lines.sort();
        Ok(format!("{:?} {lines:?} {}", out.status.code(), !out.stderr.is_empty()))
    };
    let mut good = 0;
    for (command, input) in [
        ("secret-tool lookup mail me", ""),
        ("secret-tool store --label=Mail mail me", "geheim ö"),
        ("secret-tool store --label=a/b mail you server x", "two\nlines"),
        ("secret-tool lookup mail me", ""),
        ("secret-tool lookup mail you", ""),
        ("secret-tool store --label=Mail mail me", "new"),
        ("secret-tool search --all --unlock mail me", ""),
        ("secret-tool search --all --unlock server x", ""),
        ("secret-tool clear mail you", ""),
        ("secret-tool search --all --unlock server x", ""),
        ("secret-tool lookup mail me", ""),
        ("kwallet-query -l kdewallet", ""),
        ("kwallet-query -l -f test kdewallet", ""),
        ("kwallet-query -w one -f test kdewallet", "from outside"),
        ("kwallet-query -r one -f test kdewallet", ""),
        ("kwallet-query -r two -f test kdewallet", ""),
        ("kwallet-query -l -f test kdewallet", ""),
        ("kwallet-query -l nowhere", ""),
    ] {
        if command.contains("kwallet-query -w") {
            for side in &sides {
                let handle: i32 = side.call(KWALLET, "open", &("kdewallet", 0i64, APP))?.body().deserialize()?;
                side.call(KWALLET, "createFolder", &(handle, "test", APP))?;
                side.call(KWALLET, "writePassword", &(handle, "test", "zero", "0", APP))?;
            }
            thread::sleep(Duration::from_millis(300));
        }
        if command.ends_with("nowhere") {
            // Both would ask for the password of a new one.
            continue;
        }
        let answers = [run(&sides[0], command, input)?, run(&sides[1], command, input)?];
        ensure!(answers[0] == answers[1], "{command}: {answers:#?}");
        good += usize::from(answers[1].starts_with("Some(0)"));
        println!("{command}: {}", answers[1]);
    }
    ensure!(good >= 12, "only {good} worked");
    Ok(())
}

/// What there is on the bus
#[test]
#[ignore = "needs KDE's program"]
fn same_interfaces() -> Result<()> {
    let sides = [Side::new(0)?, Side::new(1)?];
    for side in &sides {
        let properties = HashMap::from([("org.freedesktop.Secret.Item.Label", Value::from("x"))]);
        side.ask([SERVICE[0], WALLET, COLLECTION], "CreateItem", vec![properties.into(), side.secret(b"x", "text/plain"), false.into()]);
    }
    let mut count = 0;
    for (name, path) in [(NAMES[0], "/ksecretd"), (NAMES[3], KWALLET[1]), (NAMES[2], SERVICE[1]), (NAMES[2], WALLET), (NAMES[2], "/org/freedesktop/secrets/collection/kdewallet/0"), (NAMES[2], &*sides[1].session), (NAMES[4], "/org/freedesktop/portal/desktop")] {
        let all: Vec<BTreeSet<String>> = sides.iter().map(|s| {
            let path = if path.contains("/session/") { &*s.session } else { path };
            Ok(interface(&s.bus, name, path)?.into_iter().filter(|l| !l.starts_with("node ")).collect())
        }).collect::<Result<_>>()?;
        let missing: Vec<_> = all[0].difference(&all[1]).collect();
        ensure!(missing.is_empty() && !all[1].is_empty(), "{path}: {missing:#?}\nof {:#?}", all[1]);
        count += all[0].len();
    }
    println!("{count} methods, signals and properties, none is missing");
    Ok(())
}

/// Each program opens what each of them has written.
#[test]
#[ignore = "needs KDE's program"]
fn same_files() -> Result<()> {
    let mut results = Vec::new();
    for writer in [0, 1] {
        for reader in [0, 1] {
            for how in ["login", "password"] {
                let mut side = Side::new(writer)?;
                side.open()?;
                ensure!(side.wallet("writePassword", &["f".into(), "k".into(), "x".into()]) == json!("0"), "not written");
                let before = if how == "login" { login() } else { String::new() };
                if reader == writer { side.restart(&before)? } else { side.swap(&before)? };
                let opened = side.open_later("kdewallet");
                if how == "password" {
                    side.question()?;
                    side.say(Some(PASSWORD))?;
                }
                side.handle = opened.recv_timeout(PATIENCE).unwrap_or(-1);
                let value = side.wallet("readPassword", &["f".into(), "k".into()]);
                results.push(format!("{} reads {} with the {how}: {value}", PROGRAMS[reader], PROGRAMS[writer]));
            }
        }
    }
    ensure!(results.iter().all(|r| r.ends_with("\"x\"")), "{results:#?}");
    Ok(())
}
