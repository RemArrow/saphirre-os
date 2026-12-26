// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our kiod next to KDE's kiod6. The wallet and the user are made up. Only for tests/services/compare.sh, which sets
//! everything up.
use anyhow::{Context, Result, ensure};
use saphirre_kde::config::Config;
use saphirre_kde::testing::{Random, World};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard, Once};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator, connection, fdo::DBusProxy};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{MatchRule, interface};

const PROGRAMS: [&str; 2] = ["/usr/lib/kf6/kiod6", "/tmp/ours/kiod"];
const PASSWORDS: [&str; 3] = ["org.kde.kpasswdserver6", "/modules/kpasswdserver", "org.kde.KPasswdServer"];
const RULES: [&str; 3] = ["org.kde.kssld6", "/modules/kssld", "org.kde.KSSLD"];
const UPLOADS: [&str; 3] = ["org.kde.kioexecd6", "/modules/kioexecd", "org.kde.KIOExecd"];

fn prepare() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let flags = Command::new("pkg-config").args(["--cflags", "--libs", "Qt6Widgets"]).output().expect("pkg-config");
        let flags = String::from_utf8_lossy(&flags.stdout).into_owned();
        let kde = ["-I/usr/include/KF6/KWidgetsAddons", "-lKF6WidgetsAddons"];
        assert!(Command::new("g++").args(["-O1", "-shared", "-fPIC", "-o", "/tmp/ask.so", "/src/tests/services/ask.cpp"]).args(flags.split_whitespace()).args(kde).status().expect("g++").success());
        let _ = Command::new("localedef").args(["-i", "de_DE", "-f", "UTF-8", "de_DE.UTF-8"]).output();
        fs::create_dir_all("/tmp/ours").expect("folder");
        fs::copy("/work/target/release/saphirre-kiod", PROGRAMS[1]).expect("ours");
        // In place of our window. Answers are only for the fields that people can change, like those for KDE's.
        let script = r#"#!/usr/bin/python3 -I
import json, os, select, sys
home = os.environ["HOME"]
line = b""
while not line.endswith(b"\n"):
    line += os.read(0, 1) or sys.exit()
with open(home + "/asked", "ab") as f:
    f.write(line)
fields = json.loads(line)["fields"]
mine = f"{home}/say"
while True:
    # The service closes the window.
    if select.select([0], [], [], 0.01)[0] and not os.read(0, 100):
        open(home + "/closed", "a").write("x")
        sys.exit()
    try:
        os.rename(mine, f"{home}/said-{os.getpid()}")
        break
    except FileNotFoundError:
        pass
with open(f"{home}/said-{os.getpid()}") as f:
    says = json.load(f)
if says:
    texts = says.get("texts", [])
    says["texts"] = [f["text"] if f["fixed"] or not texts else texts.pop(0) for f in fields]
    os.write(0, json.dumps(says).encode() + b"\n")
"#;
        fs::write("/tmp/ours/ask-window", script).expect("script");
        fs::set_permissions("/tmp/ours/ask-window", fs::Permissions::from_mode(0o755)).expect("script");
    });
}

#[derive(Default)]
struct Safe {
    pairs: BTreeMap<String, Vec<u8>>,
    folders: BTreeSet<String>,
    handles: BTreeSet<i32>,
    opened: i32,
    refuses: bool,
    is_locked: bool,
    /// How long the user needs to unlock it
    pause: Duration,
}

#[derive(Clone, Default)]
struct Wallet(Arc<Mutex<Safe>>);

impl Wallet {
    fn safe(&self) -> MutexGuard<'_, Safe> { self.0.lock().expect("wallet") }

    fn begin(&self, name: &str, program: &str) -> i32 {
        let mut safe = self.safe();
        safe.opened += 1;
        if safe.refuses || (name, program) != ("network", "kiod6") {
            return -1;
        }
        let handle = safe.opened;
        safe.handles.insert(handle);
        safe.is_locked = false;
        handle
    }
}

#[interface(name = "org.kde.KWallet")]
impl Wallet {
    #[zbus(name = "networkWallet")]
    fn network_wallet(&self) -> &str { "network" }

    #[zbus(name = "keyDoesNotExist")]
    fn key_does_not_exist(&self, _wallet: &str, folder: &str, key: &str) -> bool { !self.safe().pairs.contains_key(&format!("{folder}/{key}")) }

    #[zbus(name = "open")]
    async fn open(&self, name: &str, _window: i64, program: &str) -> i32 {
        let pause = self.safe().pause;
        async_io::Timer::after(pause).await;
        self.begin(name, program)
    }

    #[zbus(name = "openAsync")]
    async fn open_async(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>, name: String, _window: i64, program: String, _session: bool) -> i32 {
        let (handle, emitter) = (self.begin(&name, &program), emitter.to_owned());
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            zbus::block_on(Self::wallet_async_opened(&emitter, 77, handle))
        });
        77
    }

    #[zbus(signal, name = "walletAsyncOpened")]
    async fn wallet_async_opened(emitter: &SignalEmitter<'_>, number: i32, handle: i32) -> zbus::Result<()>;

    #[zbus(name = "isOpen")]
    fn is_open(&self, handle: i32) -> bool { self.safe().handles.contains(&handle) }

    #[zbus(name = "close")]
    fn close(&self, _handle: i32, _force: bool, _program: &str) -> i32 { 1 }

    #[zbus(name = "hasFolder")]
    fn has_folder(&self, _handle: i32, folder: &str, _program: &str) -> bool { self.safe().folders.contains(folder) }

    #[zbus(name = "createFolder")]
    fn create_folder(&self, _handle: i32, folder: String, _program: &str) -> bool { self.safe().folders.insert(folder) }

    #[zbus(name = "entryType")]
    fn entry_type(&self, _handle: i32, folder: &str, key: &str, _program: &str) -> i32 { if self.safe().pairs.contains_key(&format!("{folder}/{key}")) { 3 } else { 0 } }

    #[zbus(name = "readMap")]
    fn read_map(&self, _handle: i32, folder: &str, key: &str, _program: &str) -> Vec<u8> { self.safe().pairs.get(&format!("{folder}/{key}")).cloned().unwrap_or_default() }

    #[zbus(name = "writeMap")]
    fn write_map(&self, _handle: i32, folder: &str, key: &str, value: Vec<u8>, _program: &str) -> i32 {
        self.safe().pairs.insert(format!("{folder}/{key}"), value);
        0
    }
}

struct Collection(Wallet);

#[interface(name = "org.freedesktop.Secret.Collection")]
impl Collection {
    #[zbus(property)]
    fn label(&self) -> &str { "network" }

    #[zbus(property)]
    fn locked(&self) -> bool { self.0.safe().is_locked }
}

struct Collections;

#[interface(name = "org.freedesktop.Secret.Service")]
impl Collections {
    #[zbus(property)]
    fn collections(&self) -> Vec<zbus::zvariant::ObjectPath<'_>> { vec![zbus::zvariant::ObjectPath::from_static_str("/collection/network").expect("path")] }
}

type Extra = BTreeMap<String, (String, i32, OwnedValue)>;
/// version, url, username, password, prompt, caption, comment, its label, realm, digest, verify path, read only, keep, modified, extra
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, zbus::zvariant::Type)]
struct Login(u8, String, String, String, String, String, String, String, String, String, bool, bool, bool, bool, Extra);

fn login(url: &str) -> Login { Login(1, url.into(), String::new(), String::new(), "Who?".into(), String::new(), String::new(), String::new(), String::new(), String::new(), false, false, false, false, Extra::new()) }

fn extra(name: &str, flags: i32, value: impl Into<Value<'static>>) -> (String, (String, i32, OwnedValue)) { (name.into(), (String::new(), flags, OwnedValue::try_from(value.into()).expect("value"))) }

/// One of the two answers: whether it was for `check`, the number of the request, that of the last question, and what came
type Answer = (bool, i64, i64, Login);

struct Client {
    bus: Connection,
    answers: Receiver<Answer>,
}

impl Client {
    fn new(world: &World) -> Result<Self> {
        let bus = world.session.connect()?;
        let (sender, answers) = channel();
        let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(PASSWORDS[2])?.build();
        let messages = MessageIterator::for_match_rule(rule, &bus, Some(1024))?;
        thread::spawn(move || {
            let mut seen = BTreeSet::new();
            for m in messages.flatten() {
                let is_check = m.header().member().is_some_and(|n| n.as_str().starts_with("check"));
                let Ok((id, turn, login)) = m.body().deserialize::<(i64, i64, Login)>() else { continue };
                // KDE's sends each of them twice.
                if seen.insert(id) && sender.send((is_check, id, turn, login)).is_err() {
                    break;
                }
            }
        });
        Ok(Self { bus, answers })
    }

    fn call<T: for<'a> serde::Deserialize<'a> + zbus::zvariant::Type>(&self, [service, path, interface]: [&str; 3], method: &str, what: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Result<T> {
        Ok(self.bus.call_method(Some(service), path, Some(interface), method, what)?.body().deserialize()?)
    }

    fn check(&self, login: &Login, window: i64) -> Result<i64> { self.call(PASSWORDS, "checkAuthInfoAsync", &(login, window, 0i64)) }

    fn query(&self, login: &Login, error: &str, window: i64, seen: i64) -> Result<i64> { self.call(PASSWORDS, "queryAuthInfoAsync", &(login, error, window, seen, 0i64)) }

    fn add(&self, login: &Login, window: i64) -> Result<()> { self.call(PASSWORDS, "addAuthInfo", &(login, window)) }

    fn answer(&self) -> Result<Answer> { self.answers.recv_timeout(Duration::from_secs(8)).context("no answer") }

    fn is_quiet(&self) -> bool { self.answers.recv_timeout(Duration::from_millis(300)).is_err() }
}

struct Side {
    world: World,
    wallet: Wallet,
    client: Client,
    seen: usize,
    _safe: Connection,
    _bus: Connection,
}

impl Side {
    fn new(program: &str) -> Result<Self> {
        prepare();
        let mut world = World::new("")?;
        world.variables = [("QT_QPA_PLATFORM", "offscreen"), ("XDG_DATA_DIRS", "/usr/share"), ("LANG", "de_DE.UTF-8"), ("TZ", "Europe/Berlin")].map(|(k, v)| (k.into(), v.into())).into();
        if program == PROGRAMS[0] {
            world.variables.push(("LD_PRELOAD".into(), "/tmp/ask.so".into()));
        }
        let wallet = Wallet::default();
        let safe = connection::Builder::address(&*world.session.address)?.name("org.kde.kwalletd6")?.name("org.freedesktop.secrets")?
            .serve_at("/modules/kwalletd6", wallet.clone())?.serve_at("/org/freedesktop/secrets", Collections)?.serve_at("/collection/network", Collection(wallet.clone()))?.build()?;
        let bus = world.start(program, UPLOADS[0])?;
        let start = Instant::now();
        let names = DBusProxy::new(&bus)?;
        while ![PASSWORDS[0], RULES[0]].iter().all(|n| (*n).try_into().is_ok_and(|n| names.name_has_owner(n).unwrap_or(false))) {
            ensure!(start.elapsed() < Duration::from_secs(5), "not all names");
            thread::sleep(Duration::from_millis(5));
        }
        Ok(Self { client: Client::new(&world)?, world, wallet, seen: 0, _safe: safe, _bus: bus })
    }

    /// What the program has asked since the last time, without what is only for ours
    fn asked(&mut self) -> Result<Vec<Json>> {
        let all = self.world.read("home/asked").unwrap_or_default();
        let new: Vec<_> = all.split_inclusive('\n').skip(self.seen).filter_map(|l| l.strip_suffix('\n')).collect();
        self.seen += new.len();
        new.into_iter().map(|l| Ok(serde_json::from_str(l)?)).collect()
    }

    fn next(&mut self) -> Result<Json> {
        let start = Instant::now();
        loop {
            // KDE's asks first whether it should ask.
            if let Some(ask) = self.asked()?.into_iter().find(|a| a["fields"].as_array().is_some_and(|f| !f.is_empty())) {
                return Ok(ask);
            }
            ensure!(start.elapsed() < Duration::from_secs(8), "it doesn't ask: {}", self.world.end());
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn say(&self, what: &Json) -> Result<()> {
        self.world.write("home/say-new", &what.to_string())?;
        fs::rename(self.world.folder.join("home/say-new"), self.world.folder.join("home/say"))?;
        Ok(())
    }

    /// The answer, and what the user was asked for it
    fn both(&mut self, says: &Json) -> Result<(Answer, Option<Json>)> {
        let start = Instant::now();
        loop {
            if let Ok(answer) = self.client.answers.recv_timeout(Duration::from_millis(5)) {
                return Ok((answer, None));
            }
            if let Some(ask) = self.asked()?.into_iter().find(|a| a["fields"].as_array().is_some_and(|f| !f.is_empty())) {
                self.say(says)?;
                return Ok((self.client.answer()?, Some(ask)));
            }
            ensure!(start.elapsed() < Duration::from_secs(8), "nothing happens: {}", self.world.end());
        }
    }
}

fn plain(ask: &Json) -> Json {
    let fields: Vec<_> = ask["fields"].as_array().into_iter().flatten().map(|f| json!([f["label"], f["text"], f["open"], f["fixed"]])).collect();
    // Nobody sees whether a box is ticked that isn't there.
    json!([ask["title"], fields, ask["keep"], ask["kept"] == true && ask["keep"] != "", ask["is_without"]])
}

/// If the wallet has one login for a server, KDE's shows that one, also if the program wants another user's.
fn excuse(one: &Login, asks: [&mut Option<Json>; 2]) {
    let [Some(theirs), Some(ours)] = asks else { return };
    if !one.2.is_empty() && theirs[1][0][1] != ours[1][0][1] && ours[1][0][1] == one.2.as_str() {
        theirs[1] = ours[1].clone();
    }
}

fn sides() -> Result<[Side; 2]> { Ok([Side::new(PROGRAMS[0])?, Side::new(PROGRAMS[1])?]) }

const URLS: [&str; 6] = ["smb://server/share/a", "smb://anna@server/share", "ftp://server", "ftp://server:2121/x/y", "nfs://[::1]:80/a", "sftp://ben@Other.example/b"];
const USERS: [&str; 5] = ["", "", "anna", "ben", "Carl Ü"];

fn random_login(r: &mut Random) -> Login {
    let mut one = login(&r.one(&URLS).replace("Other", "other"));
    (one.2, one.3) = (r.one(&USERS).into(), r.one(&["", "", "old"]).into());
    (one.5, one.6, one.7) = (r.one(&["", "Title"]).into(), r.one(&["", "at a server"]).into(), "Site:".into());
    one.8 = r.one(&["", "", "realm"]).into();
    (one.10, one.11, one.12) = (r.below(4) == 0, r.below(5) == 0 && !one.2.is_empty(), r.below(2) == 0);
    if r.below(4) == 0 {
        one.14.extend([extra("domain", r.one(&[0, 2]), r.one(&["", "WORK"]))]);
    }
    if r.below(5) == 0 {
        one.14.extend([extra("anonymous", 0, r.below(2) == 0)]);
    }
    for name in ["hide-username-line", "bypass-cache-and-kwallet", "skip-caching-on-query"] {
        if r.below(8) == 0 {
            one.14.extend([extra(name, 0, true)]);
        }
    }
    one
}

/// The same requests to both, and the same answers of the user
#[test]
#[ignore = "needs KDE's program"]
fn same_logins() -> Result<()> {
    let (mut steps, mut asked, mut wrong, mut known) = (0, 0, 0, 0);
    let stories: Vec<_> = (1..=16u64).map(|seed| thread::spawn(move || story(seed))).collect();
    for (seed, story) in stories.into_iter().enumerate() {
        let (s, a, k, w) = story.join().expect("thread").with_context(|| format!("story {}", seed + 1))?;
        (steps, asked, known, wrong) = (steps + s, asked + a, known + k, wrong + w);
    }
    println!("{steps} steps, {asked} questions, {known} logins known, {wrong} differ");
    ensure!(wrong == 0, "{wrong} differ");
    Ok(())
}

fn story(seed: u64) -> Result<(usize, usize, usize, usize)> {
    let mut r = Random(seed * 7919 + 3);
    let mut sides = sides()?;
    let (mut asked, mut wrong, mut known, mut turn) = (0, 0, 0, 0);
    // KDE's never answers any more if somebody has typed in another user than the one in the address.
    let mut stuck = BTreeSet::new();
    for step in 0..28 {
        let (one, window) = (random_login(&mut r), r.one(&[0, 1, 2]));
        match r.below(9) {
            0..=4 => {
                if stuck.contains(&one.1) {
                    continue;
                }
                let (error, seen) = (r.one(&["", "Wrong <password>", "<NoAuthPrompt>"]), r.one(&[0, turn, turn]));
                let says = if r.below(5) == 0 { json!({}) } else { json!({"texts": [r.one(&["anna", "ben", "dora"]), "new", "newer"], "kept": r.below(2) == 0, "without": r.below(2) == 0}) };
                let mut both = Vec::new();
                for side in &mut sides {
                    side.client.query(&one, error, window, seen)?;
                    let (answer, ask) = side.both(&says).with_context(|| format!("step {step}: {one:?}"))?;
                    both.push((format!("{answer:?}"), ask.as_ref().map(plain)));
                    turn = answer.2;
                }
                asked += usize::from(both[0].1.is_some());
                if one.1.contains('@') && both[0].1.is_some() && says != json!({}) {
                    stuck.insert(one.1.clone());
                }
                let [theirs, ours] = &mut both[..] else { unreachable!() };
                excuse(&one, [&mut theirs.1, &mut ours.1]);
                if both[0] != both[1] {
                    wrong += 1;
                    println!("story {seed}, step {step}: query {one:?} {error:?} window {window} seen {seen} says {says}\n  KDE: {:?}\n ours: {:?}", both[0], both[1]);
                }
            }
            5 | 6 => {
                let mut both = Vec::new();
                for side in &sides {
                    side.client.check(&one, window)?;
                    let mut answer = side.client.answer()?;
                    // KDE's says that it has found something if the wallet only knows other users.
                    if answer.3.3.is_empty() {
                        answer.3.13 = false;
                    }
                    known += usize::from(answer.3.13);
                    both.push(format!("{answer:?}"));
                }
                if both[0] != both[1] {
                    wrong += 1;
                    println!("story {seed}, step {step}: check {one:?} window {window}\n  KDE: {}\n ours: {}", both[0], both[1]);
                }
            }
            7 => {
                // KDE's puts it into the wallet also if the user doesn't want that.
                let one = Login(one.0, one.1, "anna".into(), "added".into(), one.4, one.5, one.6, one.7, one.8, one.9, one.10, one.11, true, one.13, one.14);
                for side in &sides {
                    side.client.add(&one, window)?;
                }
                thread::sleep(Duration::from_millis(80));
            }
            _ => {
                let what = (r.one(&["server", "::1", "other.example"]), r.one(&["smb", "ftp", "nfs"]), r.one(&["", "anna"]));
                for side in &sides {
                    side.client.call::<()>(PASSWORDS, "removeAuthInfo", &what)?;
                }
            }
        }
    }
    let safes = sides.each_ref().map(|s| s.wallet.safe().pairs.clone());
    if safes[0] != safes[1] {
        wrong += 1;
        println!("story {seed}: in the wallet\n  KDE: {:?}\n ours: {:?}", safes[0], safes[1]);
    }
    Ok((28, asked, known / 2, wrong))
}

type Rule = ((Vec<u8>,), String, bool, String, Vec<(i32,)>);

fn certificates() -> Result<Vec<Vec<u8>>> {
    (0..3).map(|i| {
        let file = format!("/tmp/certificate-{i}");
        let done = Command::new("openssl").args(["req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-keyout", "/dev/null", "-outform", "DER", "-subj", &format!("/CN=host{i}"), "-out", &file]).output()?;
        ensure!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        Ok(fs::read(file)?)
    }).collect()
}

/// What servers may do wrong
#[test]
#[ignore = "needs KDE's program"]
fn same_rules() -> Result<()> {
    const HOSTS: [&str; 9] = ["site.tld", "a.site.tld", "b.a.site.tld", "*.site.tld", "*.a.site.tld", "*.tld", "host", "", "a..tld"];
    const UNTIL: [&str; 6] = ["2099-01-01T12:30:00", "2099-01-01T12:30:00Z", "2099-01-01T12:30:00+05:30", "2020-01-01T00:00:00", "", "2099-01-01"];
    let (sides, all, mut r) = (sides()?, certificates()?, Random(99));
    let (mut wrong, mut found) = (0, 0);
    for step in 0..900 {
        let (certificate, host) = ((r.one(&all),), r.one(&HOSTS).to_owned());
        let errors: Vec<_> = (0..r.below(4)).map(|_| (r.one(&[0, 1, 6, 9, 10, 22, -1, 17]),)).collect();
        let rule: Rule = (certificate.clone(), host.clone(), r.below(4) == 0, r.one(&UNTIL).into(), errors);
        match r.below(10) {
            0..=2 => sides.iter().try_for_each(|s| s.client.call(RULES, "setRule", &(rule.clone(),)))?,
            3 => sides.iter().try_for_each(|s| s.client.call(RULES, "clearRule__rule", &(rule.clone(),)))?,
            4 => sides.iter().try_for_each(|s| s.client.call(RULES, "clearRule__certHost", &(&certificate, &host)))?,
            _ => {
                let answers = sides.iter().map(|s| s.client.call::<Rule>(RULES, "rule", &(&certificate, &host))).collect::<Result<Vec<_>>>()?;
                found += usize::from(!answers[0].3.is_empty());
                if answers[0] != answers[1] {
                    wrong += 1;
                    println!("step {step}: rule for {host}\n  KDE: {:?}\n ours: {:?}", &answers[0].1..=&answers[0].1, (&answers[1].2, &answers[1].3, &answers[1].4));
                    println!("  KDE: {:?}", (&answers[0].2, &answers[0].3, &answers[0].4));
                }
            }
        }
    }
    let files = sides.each_ref().map(|s| {
        let config = Config::at("ksslcertificatemanager", s.world.folder.join("config"), Vec::new(), false);
        let groups = config.groups().into_iter().map(|g| (g.clone(), config.keys(&g).into_iter().map(|k| (k.clone(), config.text(&g, &k))).collect::<Vec<_>>()));
        groups.collect::<BTreeMap<_, _>>()
    });
    println!("900 steps, {found} rules found, {wrong} differ; {} certificates in the file", files[1].len());
    ensure!(files[0] == files[1], "the files differ:\n{:#?}\n{:#?}", files[0], files[1]);
    ensure!(wrong == 0 && found > 50, "{wrong} differ");
    Ok(())
}

/// Where a copy of a file from the network is
fn copy(side: &Side, name: &str) -> Result<(PathBuf, String, PathBuf)> {
    let (folder, to) = (side.world.folder.join("home/.cache/kioexec/krun/1_0"), side.world.folder.join(format!("home/{name}")));
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(name), "old")?;
    side.client.call::<()>(UPLOADS, "watch", &(folder.join(name).to_str().context("path")?, format!("file://{}", to.display())))?;
    thread::sleep(Duration::from_millis(300));
    Ok((folder.join(name), format!("file://{}", to.display()), to))
}

fn until(what: &str, seconds: u64, mut is_so: impl FnMut() -> bool) -> Result<()> {
    let start = Instant::now();
    while !is_so() {
        ensure!(start.elapsed() < Duration::from_secs(seconds), "no {what}");
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

fn question(side: &mut Side) -> Result<Json> {
    let mut all = Vec::new();
    until("question", 8, || {
        all.extend(side.asked().unwrap_or_default());
        !all.is_empty()
    }).with_context(|| side.world.end())?;
    ensure!(all.len() == 1, "{all:?}");
    Ok(all.swap_remove(0))
}

#[test]
#[ignore = "needs KDE's program"]
fn same_uploads() -> Result<()> {
    let mut asks = Vec::new();
    for program in PROGRAMS {
        let mut side = Side::new(program)?;
        let (file, _, to) = copy(&side, "a.txt")?;
        fs::write(&file, "new")?;
        asks.push(question(&mut side)?["title"].clone());
        side.say(&json!({}))?;
        thread::sleep(Duration::from_millis(700));
        ensure!(!to.exists(), "{program} has sent it without a yes");
        fs::write(&file, "newer")?;
        question(&mut side)?;
        side.say(&json!({"texts": [], "kept": false}))?;
        until("upload", 10, || fs::read(&to).is_ok_and(|t| t == b"newer")).with_context(|| format!("{program}: {}", side.world.end()))?;
    }
    ensure!(asks[0] == asks[1], "{asks:?}");
    Ok(())
}

/// What only ours does
#[test]
#[ignore = "needs KDE's program"]
fn own_uploads() -> Result<()> {
    let mut side = Side::new(PROGRAMS[1])?;
    let (file, _, to) = copy(&side, "b.txt")?;
    // There is an older one already, and the program puts a new file in the place of the copy.
    fs::write(&to, "old")?;
    fs::write(file.with_extension("new"), "newest")?;
    fs::rename(file.with_extension("new"), &file)?;
    let ask = question(&mut side)?;
    ensure!(ask["text"].as_str().is_some_and(|t| t.contains("b.txt") && !t.contains('<') && !t.contains("%1")) && ask["yes"] != "" && ask["no"] != "", "{ask}");
    side.say(&json!({"texts": [], "kept": false}))?;
    until("upload", 10, || fs::read(&to).is_ok_and(|t| t == b"newest"))?;
    thread::sleep(Duration::from_millis(800));
    // At the end, only what isn't anywhere else stays.
    let other = file.with_file_name("c.txt");
    fs::write(&other, "old")?;
    let mine = side.world.folder.join("home/mine.txt");
    fs::write(&mine, "mine")?;
    for one in [&other, &mine] {
        side.client.call::<()>(UPLOADS, "watch", &(one.to_str().context("path")?, "ftp://host/x"))?;
    }
    fs::write(&other, "changed")?;
    question(&mut side)?;
    ensure!(side.world.quit()?, "it doesn't end");
    ensure!(!file.exists() && other.exists() && mine.exists(), "{} {} {}", file.exists(), other.exists(), mine.exists());
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn own_logins() -> Result<()> {
    let mut side = Side::new(PROGRAMS[1])?;
    let other = Client::new(&side.world)?;
    let (one, two) = (login("smb://server/a"), login("ftp://elsewhere/b"));
    let yes = json!({"texts": ["anna", "secret"], "kept": false});

    // Two programs need the same: the user is asked once, and each only gets its own answer.
    let first = side.client.query(&one, "", 1, 0)?;
    let ask = side.next()?;
    ensure!(ask["text"] == "Who?", "{ask}");
    let second = other.query(&one, "", 2, 0)?;
    let third = other.check(&one, 2)?;
    // Something else doesn't have to wait for it.
    let fourth = other.query(&two, "", 3, 0)?;
    side.next()?;
    // Both windows are open, and nobody knows which one takes the answer.
    side.say(&yes)?;
    until("first answer", 5, || !side.world.folder.join("home/say").exists())?;
    side.say(&yes)?;
    let mine = side.client.answer()?;
    ensure!((mine.0, mine.1, &*mine.3.2, &*mine.3.3, mine.3.13) == (false, first, "anna", "secret", true), "{mine:?}");
    let mut others = (0..3).map(|_| other.answer()).collect::<Result<Vec<_>>>()?;
    others.sort_by_key(|a| a.1);
    ensure!(others.iter().map(|a| (a.0, a.1)).collect::<Vec<_>>() == [(false, second), (true, third), (false, fourth)], "{others:?}");
    ensure!(others.iter().all(|a| a.3.3 == "secret" && a.3.13), "{others:?}");
    ensure!(side.client.is_quiet() && other.is_quiet() && side.asked()?.is_empty(), "too much");

    // It was wrong: the reason is in the window, and nobody asks whether to ask.
    let turn = mine.2 + 5;
    side.client.query(&one, "Wrong <b>password</b>", 1, turn)?;
    let ask = side.next()?;
    ensure!(ask["text"] == "Wrong password\n\nWho?", "{ask}");
    side.say(&json!({}))?;
    ensure!(!side.client.answer()?.3.13, "not canceled");
    // Another user than the one in the address, and then the same address again
    let named = login("sftp://ben@named/x");
    for _ in 0..2 {
        side.client.query(&named, "", 4, 99)?;
        side.next()?;
        side.say(&yes)?;
        let answer = side.client.answer()?.3;
        ensure!(answer.1 == "sftp://anna@named/x" && answer.2 == "anna", "{answer:?}");
    }
    side.client.check(&login("sftp://anna@named/y"), 4)?;
    ensure!(side.client.answer()?.3.3 == "secret", "not found under the new name");
    // KDE's module for web pages always looks first whether we know it, also right after it was wrong.
    let page = login("http://web/a");
    side.client.query(&page, "", 5, 99)?;
    side.next()?;
    side.say(&yes)?;
    side.client.answer()?;
    ensure!(!{ side.client.check(&page, 5)?; side.client.answer()? }.3.13, "the wrong one again");
    side.client.query(&page, "", 5, 99)?;
    let ask = side.next()?;
    ensure!(ask["text"] == "Benutzername oder Passwort ungültig\n\nWho?" && ask["fields"][0]["text"] == "anna" && ask["fields"][1]["text"] == "", "{ask}");
    side.say(&json!({"texts": ["anna", "right"], "kept": false}))?;
    side.client.answer()?;
    for (from, url) in [(&side.client, "http://web/b"), (&other, "http://web/a")] {
        from.check(&login(url), 5)?;
        ensure!(from.answer()?.3.3 == "right", "{url} doesn't get it");
    }
    // The program ends, so nobody needs the answer.
    let gone = Client::new(&side.world)?;
    let three = login("sftp://third");
    gone.query(&three, "", 9, 0)?;
    side.next()?;
    other.query(&three, "", 9, 0)?;
    gone.bus.close()?;
    until("closed window", 5, || side.world.read("home/closed").is_some())?;
    side.next()?;
    side.say(&json!({}))?;
    ensure!(!other.answer()?.3.13, "not canceled");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn own_wallet() -> Result<()> {
    let mut side = Side::new(PROGRAMS[1])?;
    let one = login("smb://server/a");
    let full = |keep| Login(1, one.1.clone(), "anna".into(), "secret".into(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), false, false, keep, false, Extra::new());
    // Nobody wanted to have this one saved.
    side.client.add(&full(false), 0)?;
    thread::sleep(Duration::from_millis(200));
    ensure!(side.wallet.safe().pairs.is_empty() && side.wallet.safe().opened == 0, "it saves everything");
    side.client.add(&full(true), 0)?;
    until("password in the wallet", 3, || side.wallet.safe().pairs.len() == 1)?;
    side.client.call::<()>(PASSWORDS, "removeAuthInfo", &("server", "smb", ""))?;
    side.client.check(&one, 0)?;
    ensure!(side.client.answer()?.3.3 == "secret", "not from the wallet");

    // Somebody has locked it, and nobody wants to unlock it. That is asked once.
    let lock = |on| {
        let mut safe = side.wallet.safe();
        (safe.refuses, safe.is_locked, safe.opened) = (on, on, 0);
        safe.handles.clear();
    };
    lock(true);
    for _ in 0..3 {
        side.client.check(&one, 0)?;
        ensure!(!side.client.answer()?.3.13, "where is that from?");
    }
    ensure!(side.wallet.safe().opened == 1, "{} questions", side.wallet.safe().opened);
    // KDE's would leave it alone until the end of the session.
    lock(false);
    side.client.check(&one, 0)?;
    ensure!(side.client.answer()?.3.3 == "secret", "the wallet is open again");

    // While the user thinks about it, others go on.
    lock(false);
    side.wallet.safe().pause = Duration::from_millis(1500);
    side.client.check(&one, 0)?;
    let start = Instant::now();
    let rule: Rule = side.client.call(RULES, "rule", &(&(vec![1u8],), "host"))?;
    ensure!(rule.3.is_empty() && start.elapsed() < Duration::from_millis(500), "it stands still");
    ensure!(side.client.answer()?.3.13, "nothing in the end");
    ensure!(side.asked()?.is_empty(), "a window");
    Ok(())
}

/// Other names on the bus, also for the module that KDE's program still runs
#[test]
#[ignore = "needs KDE's program"]
fn phones() -> Result<()> {
    let mut world = World::new("")?;
    world.variables = vec![("QT_QPA_PLATFORM".into(), "offscreen".into())];
    let bus = world.start("/work/target/release/saphirre-guests --only kf6/kiod/kmtpd", "org.kde.kmtpd5")?;
    let reply = bus.call_method(Some("org.kde.kmtpd5"), "/modules/kmtpd", Some("org.freedesktop.DBus.Introspectable"), "Introspect", &())?;
    ensure!(reply.body().deserialize::<String>()?.contains("listDevices"), "no phones");
    ensure!(world.quit()?, "it doesn't end");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    for program in PROGRAMS {
        let side = Side::new(program)?;
        for _ in 0..200 {
            side.client.check(&login("ftp://host"), 0)?;
            side.client.answer()?;
        }
        let (memory, own, time) = side.world.cost()?;
        println!("{program}: {memory} kB, {own} kB of its own, {time} ms");
    }
    Ok(())
}
