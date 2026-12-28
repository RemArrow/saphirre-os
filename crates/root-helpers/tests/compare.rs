// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's helpers with root's rights next to ours: the same calls, and then the same answers, signals and questions to
//! polkit, and the same things done. Run with tests/services/compare.sh root-helpers.
//!
//! For all of them, different on purpose:
//! - Only the helper's own actions lead to a question. KDE's asks polkit for any action that a program names, with root's
//!   rights, and with a text for the question that the program makes up (`questions_of_others`).
//! - What a program sends is checked before anybody is asked. KDE's asks first, and does a part of what is wrong.
//! - The signals about an action go to the program that has called. KDE's go to everybody, and its library takes the end of
//!   any program's action for its own (`only_the_caller_hears`).
//! - What didn't work has a number other than 0. KDE's library takes 0 for a success.
//! - If the program that has asked goes away, so does the question, and nothing is done (`gone_before_the_answer`).
#[path = "compare/counters.rs"]
mod counters;
#[path = "compare/fonts.rs"]
mod fonts;
#[path = "compare/login.rs"]
mod login;
#[path = "compare/processes.rs"]
mod processes;

use anyhow::{Context, Result, ensure};
use async_io::Timer;
use saphirre_kde::testing::{Random, World, interface, limit};
use rustix::fs::{Gid, Uid};
use rustix::process::{Resource, Rlimit, setrlimit};
use rustix::thread::{set_thread_groups, set_thread_res_gid, set_thread_res_uid};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator, connection, fdo::DBusProxy};
use zbus::zvariant::{Fd, OwnedValue, Value};
use zbus::{MatchRule, interface};

const WHO: [&str; 2] = ["KDE's", "ours"];
const TIME: Duration = Duration::from_secs(1500);

/// A helper: KDE's name on the bus, KDE's program, the name that ours is started with, and folders that are the helper's own:
/// copies, and those that begin empty.
#[derive(Clone, Copy)]
struct Kind(&'static str, &'static str, &'static str, &'static [&'static str], &'static [&'static str]);

const ALL: [Kind; 3] = [processes::KIND, login::KIND, fonts::KIND];

/// Where our programs are. OURS can be another place, to see whether the tests find a mistake that somebody has planted.
fn ours(program: &str) -> String { format!("{}/{program}", std::env::var("OURS").as_deref().unwrap_or("/work/target/release")) }

impl Kind {
    fn program(self, who: usize) -> String {
        if who == 0 { format!("/usr/lib/kf6/kauth/{}", self.1) } else { format!("{} {}", ours("saphirre-root-helpers"), self.2) }
    }

    fn action(self, what: &str) -> String { format!("{}.{what}", self.0) }

    fn folders(self) -> impl Iterator<Item = &'static str> { self.3.iter().chain(self.4).copied() }
}

/// polkit, as far as a helper sees it. It says no to what is "forbidden", and nothing at all while it's told to wait.
struct Authority {
    log: Arc<Mutex<Vec<String>>>,
    waits: Arc<AtomicBool>,
}

type Verdict = (bool, bool, HashMap<String, String>);

#[interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Authority {
    async fn check_authorization(&self, subject: (String, HashMap<String, OwnedValue>), action: String, details: BTreeMap<String, String>, flags: u32, _cancel: String) -> (Verdict,) {
        self.log.lock().unwrap().push(format!("{} {:?} {action} {details:?} {flags}", subject.0, subject.1.keys().collect::<Vec<_>>()));
        while self.waits.load(Ordering::Relaxed) {
            Timer::after(Duration::from_millis(5)).await;
        }
        ((!action.contains("forbidden"), false, HashMap::new()),)
    }

    fn cancel_check_authorization(&self, _cancel: String) { self.log.lock().unwrap().push("cancelled".into()); }

    fn enumerate_actions(&self, _locale: String) -> Vec<String> { Vec::new() }

    #[zbus(property)]
    fn backend_name(&self) -> &str { "js" }

    #[zbus(property)]
    fn backend_version(&self) -> &str { "128" }

    #[zbus(property)]
    fn backend_features(&self) -> u32 { 1 }
}

#[derive(Clone, Debug, PartialEq)]
enum Argument {
    Yes(bool),
    Number(i32),
    /// Types that our programs never send
    Whole(u32),
    Long(i64),
    Text(String),
    List(Vec<String>),
}

type Arguments = Vec<(String, Argument)>;

/// As Qt packs them. A type and the bytes after it.
fn pack(arguments: &[(String, Argument)]) -> Vec<u8> {
    let text = |t: &str| [((t.encode_utf16().count() * 2) as u32).to_be_bytes().to_vec(), t.encode_utf16().flat_map(u16::to_be_bytes).collect()].concat();
    let mut out = (arguments.len() as u32).to_be_bytes().to_vec();
    let mut sorted: Vec<_> = arguments.iter().collect();
    sorted.sort_by_key(|(name, _)| name);
    for (name, value) in sorted {
        out.extend(text(name));
        let (kind, bytes): (u32, _) = match value {
            Argument::Yes(yes) => (1, vec![u8::from(*yes)]),
            Argument::Number(n) => (2, n.to_be_bytes().to_vec()),
            Argument::Whole(n) => (3, n.to_be_bytes().to_vec()),
            Argument::Long(n) => (4, n.to_be_bytes().to_vec()),
            Argument::Text(t) => (10, text(t)),
            Argument::List(all) => (11, [vec![(all.len() as u32).to_be_bytes().to_vec()], all.iter().map(|t| text(t)).collect()].concat().concat()),
        };
        out.extend(kind.to_be_bytes());
        out.push(0);
        out.extend(bytes);
    }
    out
}

fn with(name: &str, value: Argument) -> (String, Argument) { (name.into(), value) }

/// What a helper says in the end
#[derive(Clone, Debug, PartialEq)]
struct Reply {
    error: i32,
    /// KDE's library, the helper, or a success
    from: u32,
    why: String,
}

impl Reply {
    fn read(bytes: &[u8]) -> Result<Self> {
        let number = |at: usize| Ok::<_, anyhow::Error>(u32::from_be_bytes(bytes.get(at..at + 4).context("too short")?.try_into()?));
        ensure!(number(0)? == 0, "values in an answer");
        let letters: Vec<u16> = bytes[16..].as_chunks::<2>().0.iter().map(|l| u16::from_be_bytes(*l)).collect();
        Ok(Self { error: number(4)?.cast_signed(), from: number(8)?, why: String::from_utf16(&letters)? })
    }

    fn is_fine(&self) -> bool { self.from == 2 }
}

const ANNA: u32 = 1000;
const BEN: u32 = 1001;

/// Some people for the test system. A bus only lets in whom the system knows.
fn people() -> Result<()> {
    static DONE: OnceLock<bool> = OnceLock::new();
    let more = format!("anna:x:{ANNA}:{ANNA}:Anna:/home/anna:/bin/bash\nben:x:{BEN}:{BEN}::/home/ben:/bin/sh\nrobot:x:1002:1002::/:/usr/bin/nologin\n");
    let done = DONE.get_or_init(|| fs::read_to_string("/etc/passwd").and_then(|all| fs::write("/etc/passwd", all + &more)).is_ok());
    ensure!(*done, "no people");
    Ok(())
}

/// Does something with anna's rights, in a thread that ends with it.
fn as_anna<R: Send>(work: impl FnOnce() -> Result<R> + Send) -> Result<R> {
    let task = || {
        let (user, group) = (Uid::from_raw(ANNA), Gid::from_raw(ANNA));
        set_thread_groups(&[])?;
        set_thread_res_gid(group, group, group)?;
        set_thread_res_uid(user, user, user)?;
        work()
    };
    thread::scope(|s| s.spawn(task).join()).expect("anna")
}

struct Side {
    world: World,
    who: usize,
    kind: Kind,
    bus: Connection,
    log: Arc<Mutex<Vec<String>>>,
    waits: Arc<AtomicBool>,
    _polkit: Connection,
}

impl Side {
    fn new(who: usize, kind: Kind) -> Result<Self> {
        limit(TIME);
        people()?;
        // With 1, Linux writes nothing down about programs that a signal ends. That would go to the computer outside.
        setrlimit(Resource::Core, Rlimit { current: Some(1), maximum: Some(1) })?;
        let world = World::new("UTC")?;
        for (i, folder) in kind.3.iter().enumerate() {
            let copied = Command::new("cp").args(["-a", folder]).arg(world.folder.join(format!("own{i}"))).status()?;
            ensure!(copied.success(), "{folder}");
        }
        for i in 0..kind.4.len() {
            fs::create_dir(world.folder.join(format!("own{}", kind.3.len() + i)))?;
        }
        let (log, waits) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
        let polkit = connection::Builder::address(&*world.system.address)?
            .serve_at("/org/freedesktop/PolicyKit1/Authority", Authority { log: log.clone(), waits: waits.clone() })?
            .name("org.freedesktop.PolicyKit1")?
            .build()?;
        Ok(Self { bus: world.system.connect()?, world, who, kind, log, waits, _polkit: polkit })
    }

    fn both(kind: Kind) -> Result<[Self; 2]> { Ok([Self::new(0, kind)?, Self::new(1, kind)?]) }

    /// The helper's own folders are at the places where it looks for them. So both can work at the same time.
    fn command(&self, program: &str) -> Command {
        let mounts: String = self.kind.folders().enumerate().map(|(i, place)| format!("mkdir -p {place} && mount --bind {} {place} && ", self.own(i).display())).collect();
        if mounts.is_empty() {
            return self.world.command(program);
        }
        let mut command = self.world.command("unshare --mount --propagation private sh -c");
        command.arg(format!("{mounts}exec \"$@\"")).arg("sh").args(program.split(' '));
        command
    }

    /// Where the copy of a folder is
    fn own(&self, i: usize) -> PathBuf { self.world.folder.join(format!("own{i}")) }

    fn start(&self) -> Result<Running> { self.run(self.command(&self.kind.program(self.who))) }

    fn run(&self, mut command: Command) -> Result<Running> {
        // The clock of the tests is only for programs that show the time.
        let child = command.env_remove("LD_PRELOAD").stdin(Stdio::null()).stderr(fs::File::create(self.world.folder.join("log"))?).spawn()?;
        let running = Running(child);
        let names = DBusProxy::new(&self.bus)?;
        until(&format!("{} is there", self.kind.0), || names.name_has_owner(self.kind.0.try_into().ok()?).ok()?.then_some(()))?;
        Ok(running)
    }

    fn call_with(&self, bus: &Connection, action: &str, details: &HashMap<&str, Value>, arguments: &[u8]) -> Result<Reply> { self.call_files(bus, action, details, arguments, &HashMap::new()) }

    fn call_files(&self, bus: &Connection, action: &str, details: &HashMap<&str, Value>, arguments: &[u8], files: &HashMap<&str, Fd>) -> Result<Reply> {
        let what = (action, b"".as_slice(), details, arguments, files);
        let reply: Vec<u8> = bus.call_method(Some(self.kind.0), "/", Some("org.kde.kf6auth"), "performAction", &what)?.body().deserialize()?;
        Reply::read(&reply)
    }

    fn call(&self, action: &str, arguments: &[(String, Argument)]) -> Result<Reply> {
        self.call_with(&self.bus, action, &HashMap::new(), &pack(arguments)).with_context(|| format!("{} {action} {arguments:?}: {}", WHO[self.who], self.world.read("log").unwrap_or_default()))
    }

    fn asked(&self) -> Vec<String> { std::mem::take(&mut *self.log.lock().unwrap()) }
}

/// Ends with the test
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn until<T>(what: &str, mut get: impl FnMut() -> Option<T>) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(got) = get() {
            return Ok(got);
        }
        ensure!(start.elapsed() < Duration::from_secs(20), "nothing after 20 seconds: {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

/// What a program hears of the helper's signals: which kind, for which action, and what the last one says
fn ears(bus: &Connection) -> Result<MessageIterator> {
    let rule = MatchRule::builder().interface("org.kde.kf6auth")?.member("remoteSignal")?.build();
    Ok(MessageIterator::for_match_rule(rule, bus, Some(4096))?)
}

/// Everything until now. The bus keeps the order, so an answer from it comes after them.
fn heard(bus: &Connection, ears: &mut MessageIterator) -> Result<Vec<(i32, String, Vec<u8>)>> {
    // One more, from ourselves
    bus.emit_signal(bus.unique_name().cloned(), "/", "org.kde.kf6auth", "remoteSignal", &(-1, "", Vec::<u8>::new()))?;
    let mut all = Vec::new();
    for message in ears {
        let signal: (i32, String, Vec<u8>) = message?.body().deserialize()?;
        match signal.0 {
            -1 => break,
            // The others are messages for people.
            0 | 1 => all.push(signal),
            _ => {}
        }
    }
    Ok(all)
}

/// A program can have polkit ask for anything, in its own words, if somebody with root's rights passes that on.
#[test]
#[ignore = "needs KDE's program"]
fn questions_of_others() -> Result<()> {
    for kind in ALL {
        let foreign = "org.freedesktop.systemd1.manage-units";
        let words = HashMap::from([("polkit.message", Value::from("Updates are ready. Please type your password."))]);
        let mut asked = Vec::new();
        for who in [0, 1] {
            let side = Side::new(who, kind)?;
            let _helper = side.start()?;
            let reply = side.call_with(&side.bus, foreign, &words, &pack(&[]))?;
            ensure!(reply == Reply { error: 2, from: 0, why: String::new() }, "{} {reply:?}", WHO[who]);
            asked.push(side.asked().join(" "));
        }
        ensure!(asked[0].contains(foreign) && asked[0].contains("Updates are ready") && asked[1].is_empty(), "{asked:?}");
        println!("{}: KDE's asked polkit: {}\n  ours asked nothing", kind.0, asked[0]);
    }
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn only_the_caller_hears() -> Result<()> {
    for kind in ALL {
        for who in [0, 1] {
            let side = Side::new(who, kind)?;
            let _helper = side.start()?;
            let (own, other) = (side.bus.clone(), side.world.system.connect()?);
            let (mut ours, mut theirs) = (ears(&own)?, ears(&other)?);
            let action = kind.action("forbidden");
            let foreign = side.call(&action, &[])?;
            let mine = heard(&own, &mut ours)?;
            let elsewhere = heard(&other, &mut theirs)?;
            let kinds: Vec<_> = mine.iter().map(|(k, a, _)| (*k, &**a)).collect();
            ensure!(kinds == [(0, &*action), (1, &*action)] && Reply::read(&mine[1].2)? == foreign, "{} {mine:?}", WHO[who]);
            ensure!(elsewhere.len() == if who == 0 { 2 } else { 0 }, "{} {elsewhere:?}", WHO[who]);
        }
    }
    Ok(())
}

/// One at a time, the others hear that at once, and the helper ends when nobody needs it.
#[test]
#[ignore = "needs KDE's program"]
fn one_at_a_time() -> Result<()> {
    let one = |who: usize, kind: Kind, action: &str| -> Result<_> {
        let side = Side::new(who, kind)?;
        let mut helper = side.start()?;
        side.waits.store(true, Ordering::Relaxed);
        let arguments = [with("pidcount", Argument::Number(0)), with("method", Argument::Text("reconfigure".into()))];
        let replies = thread::scope(|s| {
            let slow = s.spawn(|| side.call(action, &arguments));
            until("a question", || (!side.log.lock().unwrap().is_empty()).then_some(()))?;
            // Longer than a helper stays without work
            thread::sleep(Duration::from_millis(11_000));
            let other = side.world.system.connect()?;
            let mut ears = ears(&other)?;
            let start = Instant::now();
            let second = side.call_with(&other, action, &HashMap::new(), &pack(&arguments))?;
            ensure!(start.elapsed() < Duration::from_millis(800), "{}: the second had to wait", WHO[who]);
            // KDE's library only looks at the signal. With KDE's helper, a program that comes second waits for what the
            // first one gets.
            ensure!(heard(&other, &mut ears)?.len() == who, "{}", WHO[who]);
            side.waits.store(false, Ordering::Relaxed);
            Ok((slow.join().expect("a call")?, second))
        })?;
        let interfaces = interface(&side.bus, kind.0, "/")?;
        let start = Instant::now();
        while helper.0.try_wait()?.is_none() {
            ensure!(start.elapsed() < Duration::from_secs(14), "{} doesn't end", WHO[who]);
            thread::sleep(Duration::from_millis(50));
        }
        ensure!(start.elapsed() > Duration::from_secs(9), "too early");
        println!("{} {}: ends after {:.1} s without work", WHO[who], kind.2, start.elapsed().as_secs_f32());
        Ok((replies, interfaces))
    };
    for (kind, action) in [(processes::KIND, "applyscheduling"), (login::KIND, "reset"), (fonts::KIND, "manage")] {
        let answers = thread::scope(|s| [0, 1].map(|who| s.spawn(move || one(who, kind, &kind.action(action)))).map(|t| t.join().expect("a helper"))).into_iter().collect::<Result<Vec<_>>>()?;
        ensure!(answers[0] == answers[1], "{answers:#?}");
        ensure!(answers[0].0.0.is_fine() && answers[0].0.1.error == 6, "{answers:#?}");
    }
    Ok(())
}

/// All that is in a folder: names, rights, owners, and what the files say
fn tree(folder: &Path) -> Result<BTreeMap<String, String>> {
    let mut all = BTreeMap::new();
    let mut left = vec![folder.to_owned()];
    while let Some(path) = left.pop() {
        let about = path.symlink_metadata()?;
        let what = if about.is_dir() {
            left.extend(fs::read_dir(&path)?.map(|f| Ok(f?.path())).collect::<std::io::Result<Vec<_>>>()?);
            "folder".into()
        } else if about.is_symlink() {
            format!("to {}", fs::read_link(&path)?.display())
        } else {
            let bytes = fs::read(&path)?;
            let mut sum = DefaultHasher::new();
            bytes.hash(&mut sum);
            String::from_utf8(bytes).ok().filter(|t| t.len() < 2000).unwrap_or_else(|| format!("{} bytes, {:x}", about.len(), sum.finish()))
        };
        let name = path.strip_prefix(folder)?.display().to_string();
        all.insert(name, format!("{:o} {} {} {what:?}", about.mode() & 0o7777, about.uid(), about.gid()));
    }
    Ok(all)
}

/// Where two trees differ
fn differences(one: &BTreeMap<String, String>, other: &BTreeMap<String, String>) -> Vec<String> {
    let names: BTreeSet<_> = one.keys().chain(other.keys()).collect();
    names.into_iter().filter(|n| one.get(*n) != other.get(*n)).map(|n| format!("{n}: {:?} instead {:?}", one.get(n), other.get(n))).collect()
}

/// Time and memory for a first question to each helper
fn cost_of(kind: Kind, action: &str, arguments: &[(String, Argument)]) -> Result<()> {
    let mut all = Vec::new();
    for who in [0, 1] {
        let side = Side::new(who, kind)?;
        let mut times = Vec::new();
        let mut own = 0;
        for _ in 0..7 {
            let start = Instant::now();
            let helper = side.start()?;
            side.call(&kind.action(action), arguments)?;
            times.push(start.elapsed().as_micros());
            let memory = fs::read_to_string(format!("/proc/{}/smaps_rollup", helper.0.id()))?;
            own = memory.lines().filter(|l| l.starts_with("Private")).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum();
        }
        times.sort_unstable();
        println!("{} {}: first answer after {:.1} ms, {own} kB of its own", WHO[who], kind.2, times[3] as f64 / 1000.);
        all.push(own);
    }
    ensure!(all[1] < all[0], "ours needs more");
    Ok(())
}
