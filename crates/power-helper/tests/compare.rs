// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's four helpers next to ours, on pretend computers: the same answers and signals, the same questions to polkit, and
//! the same files afterwards. Run with tests/services/compare.sh power-helper.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World, interface};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use zbus::blocking::{Connection, MessageIterator, connection, fdo::DBusProxy};
use zbus::zvariant::{Fd, OwnedValue, Value};
use zbus::{MatchRule, interface};

const WHO: [&str; 2] = ["KDE's", "ours"];
/// What root can do in the folders of Linux is not what it can do elsewhere: nobody makes a new file there.
const LIMITED: &str = "/usr/bin/setpriv --bounding-set -dac_override,-dac_read_search";
const PRETEND: &str = "/run/pretend-sys";
const FAMILY: &str = "org.kde.powerdevil.";
const HELPERS: [&str; 4] = ["backlighthelper", "chargethresholdhelper", "discretegpuhelper", "wakeupsourcehelper"];

fn program(who: usize, helper: &str) -> String {
    if who == 0 { format!("{LIMITED} /usr/lib/kf6/kauth/{helper}") } else { format!("{LIMITED} /work/target/release/saphirre-power-helper {helper}") }
}

/// polkit, as far as a helper sees it. For "slow", somebody looks for their password longer than a helper stays without work.
struct Authority {
    log: Arc<Mutex<Vec<String>>>,
}

type Verdict = (bool, bool, HashMap<String, String>);

#[interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Authority {
    fn check_authorization(&self, subject: (String, HashMap<String, OwnedValue>), action: String, _details: HashMap<String, String>, flags: u32, _cancel: String) -> (Verdict,) {
        self.log.lock().unwrap().push(format!("{} {:?} {action} {flags}", subject.0, subject.1.keys().collect::<Vec<_>>()));
        if action.ends_with(".slow") {
            thread::sleep(Duration::from_millis(11_500));
        }
        ((!action.contains("forbidden"), action.ends_with("ask"), HashMap::new()),)
    }

    fn enumerate_actions(&self, _locale: String) -> Vec<String> { Vec::new() }

    #[zbus(property)]
    fn backend_name(&self) -> &str { "js" }

    #[zbus(property)]
    fn backend_version(&self) -> &str { "128" }

    #[zbus(property)]
    fn backend_features(&self) -> u32 { 1 }
}

/// One line of text in a file, and whether it can be written.
type Files = BTreeMap<String, (String, bool)>;

fn computer(r: &mut Random) -> Files {
    let mut files = Files::new();
    let mut add = |path: String, text: String, writable: bool| _ = files.insert(path, (text, writable));
    add("class/leds/input3::capslock/brightness".into(), "0".into(), true);
    let mut light = |r: &mut Random, place: String| {
        let most = r.one(&[1, 7, 15, 255, 1023, 96_000, i32::MAX]);
        add(format!("{place}/max_brightness"), most.to_string(), false);
        add(format!("{place}/brightness"), r.below(most as u64 + 1).to_string(), true);
        if place.contains("backlight/") {
            let kind = r.one(&["firmware", "platform", "raw", "raw", "raw", "new"]);
            add(format!("{place}/type"), kind.into(), false);
            if r.below(3) != 0 {
                add(format!("{place}/device/enabled"), r.one(&["enabled", "disabled"]).into(), false);
            }
        }
    };
    for lamp in ["lcd-backlight", "WLED:white"] {
        if r.below(9) == 0 {
            light(r, format!("class/leds/{lamp}"));
        }
    }
    for screen in ["acpi_video0", "acpi_video1", "amdgpu_bl0", "intel_backlight", "nvidia_0"] {
        if r.below(3) == 0 {
            light(r, format!("class/backlight/{screen}"));
        }
    }
    add("class/backlight/.keep".into(), String::new(), false);
    add("class/power_supply/AC/type".into(), "Mains".into(), false);
    add("class/power_supply/hidpp_battery_0/type".into(), "Battery".into(), false);
    for battery in ["BAT0", "BAT1", "CMB1"].into_iter().take(r.below(4) as usize) {
        let place = format!("class/power_supply/{battery}");
        add(format!("{place}/type"), "Battery".into(), false);
        for which in ["start", "end"] {
            if r.below(6) != 0 {
                add(format!("{place}/charge_control_{which}_threshold"), r.one(&[0, 40, 60, 75, 80, 80, 100, 101]).to_string(), r.below(9) != 0);
            }
        }
        if r.below(2) == 0 {
            add(format!("{place}/charge_types"), "[Standard] Fast Custom".into(), r.below(9) != 0);
        }
    }
    if r.below(2) == 0 {
        add("bus/platform/drivers/ideapad_acpi/VPC2004:00/conservation_mode".into(), r.one(&["0", "1", "1", "2"]).into(), r.below(9) != 0);
    }
    if r.below(9) != 0 {
        add("power/mem_sleep".into(), r.one(&["[s2idle] deep", "s2idle [deep]", "[s2idle]", "s2idle shallow [deep]"]).into(), true);
    }
    if r.below(6) != 0 {
        add("power/wakeup_count".into(), r.below(900).to_string(), true);
    }
    if r.below(3) == 0 {
        add("kernel/debug/vgaswitcheroo/switch".into(), "0:IGD:+:Pwr".into(), true);
    }
    files
}

/// Make the computer from these files.
fn build(files: &Files) -> Result<()> {
    let pretend = Path::new(PRETEND);
    for entry in fs::read_dir(pretend)? {
        fs::remove_dir_all(entry?.path())?;
    }
    for (path, (text, writable)) in files {
        let path = pretend.join(path);
        fs::create_dir_all(path.parent().context("no folder")?)?;
        fs::write(&path, format!("{text}\n"))?;
        let file = File::options().write(true).open(&path)?;
        file.set_modified(SystemTime::UNIX_EPOCH)?;
        file.set_permissions(Permissions::from_mode(if *writable { 0o644 } else { 0o444 }))?;
    }
    for path in files.keys() {
        for folder in Path::new(path).ancestors().skip(1) {
            fs::set_permissions(pretend.join(folder), Permissions::from_mode(0o555))?;
        }
    }
    Ok(())
}

/// Each file with its last line, and whether somebody wrote to it.
fn look(files: &Files) -> Result<Vec<String>> {
    files.iter().map(|(path, (before, _))| {
        let file = Path::new(PRETEND).join(path);
        let (text, changed) = (fs::read_to_string(&file)?, file.metadata()?.modified()? != SystemTime::UNIX_EPOCH);
        // KDE's writes the number of wake-ups behind the one it read, each time. Linux doesn't mind.
        let text = if path.ends_with("wakeup_count") && text.replace(&**before, "").trim().is_empty() { before } else { &text };
        Ok(format!("{path}: {} {changed}", text.lines().last().unwrap_or_default()))
    }).collect()
}

/// Only one computer can be at /sys.
fn sys() -> MutexGuard<'static, ()> {
    static ONE: Mutex<bool> = Mutex::new(false);
    static TURN: Mutex<()> = Mutex::new(());
    let mut there = ONE.lock().unwrap();
    if !*there {
        fs::create_dir_all(PRETEND).unwrap();
        assert!(Command::new("mount").args(["--bind", PRETEND, "/sys"]).status().unwrap().success());
        *there = true;
    }
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// As Qt packs them. A type and the bytes after it.
fn pack(arguments: &[(&str, Argument)]) -> Vec<u8> {
    let text = |t: &str| [((t.len() * 2) as u32).to_be_bytes().to_vec(), t.encode_utf16().flat_map(u16::to_be_bytes).collect()].concat();
    let mut out = (arguments.len() as u32).to_be_bytes().to_vec();
    let mut sorted = arguments.to_vec();
    sorted.sort_by_key(|(name, _)| *name);
    for (name, value) in sorted {
        out.extend(text(name));
        let (kind, bytes): (u32, _) = match value {
            Argument::Yes(yes) => (1, vec![u8::from(yes)]),
            Argument::Number(n) => (2, n.to_be_bytes().to_vec()),
            Argument::Text(t) => (10, text(t)),
            Argument::Bytes(t) => (12, [(t.len() as u32).to_be_bytes().to_vec(), t.into()].concat()),
        };
        out.extend(kind.to_be_bytes());
        out.push(0);
        out.extend(bytes);
    }
    out
}

#[derive(Clone, Copy, Debug)]
enum Argument {
    Yes(bool),
    Number(i32),
    Text(&'static str),
    Bytes(&'static str),
}

type Signal = (i32, String, Vec<u8>);

struct Side {
    world: World,
    who: usize,
    bus: Connection,
    log: Arc<Mutex<Vec<String>>>,
    signals: Mutex<Receiver<Signal>>,
    _polkit: Connection,
}

impl Side {
    fn new(who: usize) -> Result<Self> {
        let world = World::new("UTC")?;
        let log = Arc::new(Mutex::new(Vec::new()));
        let polkit = connection::Builder::address(&*world.system.address)?
            .serve_at("/org/freedesktop/PolicyKit1/Authority", Authority { log: log.clone() })?
            .name("org.freedesktop.PolicyKit1")?
            .build()?;
        let (send, signals) = mpsc::channel();
        let ears = world.system.connect()?;
        let rule = MatchRule::builder().interface("org.kde.kf6auth")?.member("remoteSignal")?.build();
        let heard = MessageIterator::for_match_rule(rule, &ears, Some(4096))?;
        thread::spawn(move || heard.flatten().filter_map(|s| s.body().deserialize().ok()).try_for_each(|s| send.send(s)));
        Ok(Self { bus: world.system.connect()?, world, who, log, signals: Mutex::new(signals), _polkit: polkit })
    }

    fn start(&self, helper: &str) -> Result<Running> {
        let child = self.world.command(&program(self.who, helper)).stderr(Stdio::null()).spawn()?;
        let running = Running(child);
        let names = DBusProxy::new(&self.bus)?;
        let start = Instant::now();
        while !names.name_has_owner(format!("{FAMILY}{helper}").try_into()?)? {
            ensure!(start.elapsed() < Duration::from_secs(10), "{helper} did not start");
            thread::sleep(Duration::from_millis(2));
        }
        Ok(running)
    }

    fn call(&self, helper: &str, action: &str, arguments: &[u8]) -> Result<Vec<u8>> {
        let what = (action, b"".as_slice(), HashMap::<&str, Value>::new(), arguments, HashMap::<&str, Fd>::new());
        Ok(self.bus.call_method(Some(format!("{FAMILY}{helper}")), "/", Some("org.kde.kf6auth"), "performAction", &what)?.body().deserialize()?)
    }

    /// The signals up to the one that says it is done. The other kinds are messages for people.
    fn heard(&self) -> Result<Vec<Signal>> {
        let signals = self.signals.lock().expect("ears");
        let mut all: Vec<Signal> = Vec::new();
        while all.last().is_none_or(|(kind, ..)| *kind != 1) {
            all.push(signals.recv_timeout(Duration::from_secs(5)).context("no signal")?);
        }
        all.retain(|(kind, ..)| *kind < 2);
        Ok(all)
    }
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

type Task = (&'static str, String, Vec<(&'static str, Argument)>);

fn task(r: &mut Random) -> Task {
    use Argument::{Bytes, Number, Text, Yes};
    let whole = |helper: &'static str, action: &str, arguments| (helper, format!("{FAMILY}{helper}.{action}"), arguments);
    let percent = |r: &mut Random| Number(r.one(&[-5, -1, 0, 0, 40, 60, 75, 80, 100, 100, 101]));
    match r.below(13) {
        0 => whole("backlighthelper", "brightness", vec![]),
        1 => whole("backlighthelper", "brightnessmax", vec![]),
        2 => whole("backlighthelper", "syspath", vec![]),
        3 | 4 => whole("backlighthelper", "setbrightness", vec![("brightness", Number(r.one(&[-1, 0, 1, 5, 200, 1000, 96_000, i32::MAX])))]),
        5 => whole("chargethresholdhelper", "getthreshold", vec![]),
        6 | 7 => {
            let mut all = Vec::new();
            for name in ["chargeStartThreshold", "chargeStopThreshold"] {
                if r.below(6) != 0 {
                    all.push((name, percent(r)));
                }
            }
            if r.below(3) == 0 {
                all.push(("chargeType", r.one(&[Text(""), Text("Custom"), Text("Standard"), Bytes("Fast"), Bytes("Custom")])));
            }
            whole("chargethresholdhelper", "setthreshold", all)
        }
        8 => whole("chargethresholdhelper", "getconservationmode", vec![]),
        9 => whole("chargethresholdhelper", "setconservationmode", vec![("batteryConservationModeEnabled", r.one(&[Yes(true), Yes(false), Number(1), Number(0)]))]),
        10 => whole("discretegpuhelper", "hasdualgpu", vec![]),
        11 => whole("wakeupsourcehelper", "setwakeupcount", vec![]),
        _ => {
            let other = ["backlighthelper.forbidden", "backlighthelper.nothing", "backlighthelper", "chargethresholdhelper.setthreshold", "backlighthelper.brightness.more", "chargethresholdhelper.forbidden.ask"];
            (r.one(&["backlighthelper", "wakeupsourcehelper"]), format!("{FAMILY}{}", r.one(&other)), vec![])
        }
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_computers() -> Result<()> {
    let _sys = sys();
    let sides = [Side::new(0)?, Side::new(1)?];
    let mut r = Random(4711);
    let (mut done, mut fine) = (0, 0);
    for n in 0..150 {
        let files = computer(&mut r);
        let tasks: Vec<Task> = (0..14).map(|_| task(&mut r)).collect();
        let mut stories = Vec::new();
        for side in &sides {
            build(&files)?;
            let _all = HELPERS.iter().map(|h| side.start(h)).collect::<Result<Vec<_>>>()?;
            let mut story = Vec::new();
            for (helper, action, arguments) in &tasks {
                let mut reply = side.call(helper, action, &pack(arguments)).with_context(|| format!("{} {action}", WHO[side.who]))?;
                let mut signals = side.heard()?;
                // A slip in one of KDE's functions: the error looks as if it were from the library.
                if action.ends_with(".brightnessmax") && reply[4..] == [255, 255, 255, 255, 0, 0, 0, 0, 255, 255, 255, 255] {
                    reply[11] = 1;
                    signals[1].2[11] = 1;
                }
                // Without a battery there is nothing to limit. KDE's says that it has worked.
                if action.ends_with(".setthreshold") && !files.iter().any(|(path, (text, _))| path.starts_with("class/power_supply/") && path.ends_with("/type") && text == "Battery" && !path.contains("hidpp")) {
                    reply.clear();
                    signals.clear();
                }
                let mut now = look(&files)?;
                // If the limits only work for some of the batteries, KDE's has one of the two limits everywhere, ours both here
                // and there.
                if reply.windows(8).any(|w| w == [255, 255, 255, 255, 0, 0, 0, 1]) {
                    now.clear();
                    build(&files)?;
                }
                let asked = std::mem::take(&mut *side.log.lock().unwrap());
                story.push((reply, signals, asked, now));
            }
            stories.push(story);
        }
        for (task, (theirs, ours)) in tasks.iter().zip(stories[0].iter().zip(&stories[1])) {
            let other: Vec<_> = theirs.3.iter().zip(&ours.3).filter(|(a, b)| a != b).collect();
            ensure!(theirs == ours, "computer {n}, {task:?}:\n{:?}\ninstead\n{:?}\nand files {other:?}\nof {files:#?}", (&theirs.0, &theirs.1, &theirs.2), (&ours.0, &ours.1, &ours.2));
            done += 1;
            fine += usize::from(theirs.0.ends_with(&[0, 0, 0, 0, 0, 0, 0, 2, 255, 255, 255, 255]));
        }
    }
    println!("{done} actions on 150 computers, {fine} worked, 0 differ");
    Ok(())
}

/// Where KDE's does something that nobody wants.
#[test]
#[ignore = "needs KDE's program"]
fn careful() -> Result<()> {
    let _sys = sys();
    let mut files = Files::new();
    for (path, text) in [("class/backlight/intel_backlight/type", "raw"), ("class/backlight/intel_backlight/max_brightness", "100"), ("class/backlight/intel_backlight/brightness", "80")] {
        files.insert(path.into(), (text.into(), true));
    }
    let mut after = Vec::new();
    for who in [0, 1] {
        let side = Side::new(who)?;
        for arguments in [pack(&[]), b"\0\0\0\x01\0\0".to_vec()] {
            build(&files)?;
            let _helper = side.start("backlighthelper")?;
            side.call("backlighthelper", "org.kde.powerdevil.backlighthelper.setbrightness", &arguments)?;
            after.push(fs::read_to_string("/sys/class/backlight/intel_backlight/brightness")?.trim().to_owned());
        }
    }
    println!("brightness after a call without one: {after:?}");
    ensure!(after == ["0", "0", "80", "80"], "{after:?}");
    // Nobody can write to this one.
    files.insert("class/backlight/intel_backlight/brightness".into(), ("80".into(), false));
    let fine = [0, 1].into_iter().map(|who| {
        let side = Side::new(who)?;
        build(&files)?;
        let _helper = side.start("backlighthelper")?;
        Ok(side.call("backlighthelper", "org.kde.powerdevil.backlighthelper.setbrightness", &pack(&[("brightness", Argument::Number(50))]))?[11] == 2)
    }).collect::<Result<Vec<_>>>()?;
    println!("says that it set what it could not set: {fine:?}");
    ensure!(fine == [true, false], "{fine:?}");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn one_at_a_time() -> Result<()> {
    let _sys = sys();
    build(&Files::from([("power/x".into(), (String::new(), true))]))?;
    let one = |who: usize| -> Result<_> {
        let side = Side::new(who)?;
        let mut helper = side.start("backlighthelper")?;
        let pair = thread::scope(|s| {
            let slow = s.spawn(|| side.call("backlighthelper", "org.kde.powerdevil.backlighthelper.slow", &pack(&[])));
            thread::sleep(Duration::from_millis(500));
            let start = Instant::now();
            let second = side.call("backlighthelper", "org.kde.powerdevil.backlighthelper.syspath", &pack(&[]))?;
            ensure!(start.elapsed() < Duration::from_millis(500), "{}: the second had to wait", WHO[who]);
            Ok((slow.join().expect("a call")?, second))
        })?;
        let interfaces = interface(&side.bus, "org.kde.powerdevil.backlighthelper", "/")?;
        let start = Instant::now();
        while helper.0.try_wait()?.is_none() {
            ensure!(start.elapsed() < Duration::from_secs(13), "{} doesn't end", WHO[who]);
            thread::sleep(Duration::from_millis(50));
        }
        println!("{}: ends after {:.1} s without work", WHO[who], start.elapsed().as_secs_f32());
        ensure!(start.elapsed() > Duration::from_secs(9), "too early");
        Ok((pair, interfaces))
    };
    let answers = thread::scope(|s| [0, 1].map(|who| s.spawn(move || one(who))).map(|t| t.join().expect("a helper"))).into_iter().collect::<Result<Vec<_>>>()?;
    ensure!(answers[0] == answers[1], "{answers:#?}");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    let _sys = sys();
    build(&Files::from([("power/x".into(), (String::new(), true))]))?;
    let mut all = Vec::new();
    for who in [0, 1] {
        let side = Side::new(who)?;
        let start = Instant::now();
        let helper = side.start("wakeupsourcehelper")?;
        side.call("wakeupsourcehelper", "org.kde.powerdevil.wakeupsourcehelper.setwakeupcount", &pack(&[]))?;
        let time = start.elapsed().as_millis();
        let memory = fs::read_to_string(format!("/proc/{}/smaps_rollup", helper.0.id()))?;
        let own: u64 = memory.lines().filter(|l| l.starts_with("Private")).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum();
        println!("{}: first answer after {time} ms, {own} kB of its own", WHO[who]);
        all.push(own);
    }
    ensure!(all[1] < all[0], "ours needs more");
    Ok(())
}
