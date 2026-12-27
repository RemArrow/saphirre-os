// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kscreen-doctor` and `kscreen-console`, KDE's and ours, with a compositor that only writes down what it is asked for. Only for
//! tests/services/compare.sh, which sets everything up. With the real compositor: tests/shell/screen-tools.sh.
use anyhow::{Context, Result, ensure};
use compositor::{Compositor, Manner, Mode, Screen};
use saphirre_kde::testing::{Random, World};
use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::fdo;

#[path = "compare/compositor.rs"]
mod compositor;

const OURS: &str = "/work/target/release/saphirre-screen-tools";
const DOCTOR: &str = "kscreen-doctor";
const CONSOLE: &str = "kscreen-console";
/// Longer than both need, and shorter than ours waits
const LONG: Duration = Duration::from_secs(12);

/// What the made-up KWin says on the bus
#[derive(Default)]
struct Kwin {
    active: Option<String>,
    tablet: [bool; 2],
    /// Somebody pulls a plug while it answers.
    pulls: Option<Box<dyn FnOnce() + Send>>,
}

struct Talk(Arc<Mutex<Kwin>>);
struct Tablet(Arc<Mutex<Kwin>>);

#[zbus::interface(name = "org.kde.KWin")]
impl Talk {
    #[zbus(name = "activeOutputName")]
    fn active_output_name(&self) -> fdo::Result<String> {
        let mut kwin = self.0.lock().unwrap();
        if let Some(pull) = kwin.pulls.take() {
            pull();
        }
        kwin.active.clone().ok_or_else(|| fdo::Error::Failed("Nobody \"works\" here".into()))
    }
}

#[zbus::interface(name = "org.kde.KWin.TabletModeManager")]
impl Tablet {
    #[zbus(property, name = "tabletModeAvailable")]
    fn available(&self) -> bool { self.0.lock().unwrap().tablet[0] }

    #[zbus(property, name = "tabletMode")]
    fn engaged(&self) -> bool { self.0.lock().unwrap().tablet[1] }
}

#[derive(Clone, Debug)]
struct Case {
    tool: &'static str,
    /// What the compositor remembers about screens
    file: Option<&'static str>,
    screens: Vec<Screen>,
    manner: Manner,
    arguments: Vec<String>,
    active: Option<String>,
    tablet: Option<[bool; 2]>,
    /// Which one goes while KWin says where somebody is working
    pulled: Option<String>,
    language: &'static str,
}

#[derive(Clone, Default, PartialEq)]
struct Seen {
    /// None if it had to be stopped
    code: Option<i32>,
    out: String,
    complaints: Vec<String>,
    heard: Vec<String>,
}

struct Stage {
    world: World,
    bus: Connection,
    kwin: Arc<Mutex<Kwin>>,
    count: AtomicU32,
}

impl Stage {
    fn new() -> Result<Self> {
        let world = World::new("UTC")?;
        let (bus, kwin) = (world.session.connect()?, Arc::new(Mutex::new(Kwin::default())));
        bus.object_server().at("/KWin", Talk(kwin.clone()))?;
        bus.object_server().at("/org/kde/KWin", Tablet(kwin.clone()))?;
        Ok(Self { world, bus, kwin, count: AtomicU32::new(0) })
    }

    fn command(&self, tool: &str, is_ours: bool, arguments: &[String], socket: &str, language: &str) -> Command {
        let mut c = self.world.command(&if is_ours { OURS.into() } else { format!("/usr/bin/{tool}") });
        c.arg0(tool).args(arguments).stdin(Stdio::null()).env_remove("LD_PRELOAD").env_remove("LC_ALL");
        c.env("QT_QPA_PLATFORM", "wayland").env("WAYLAND_DISPLAY", socket).env("LANG", language).env("QT_FORCE_STDERR_LOGGING", "1");
        c
    }

    fn run(&self, is_ours: bool, case: &Case, patience: Duration) -> Result<Seen> {
        let file = self.world.folder.join("config/kwinoutputconfig.json");
        _ = fs::remove_file(&file);
        case.file.map(|text| fs::write(&file, text)).transpose()?;
        let socket = self.world.folder.join(format!("wayland-{}", self.count.fetch_add(1, Ordering::Relaxed)));
        let compositor = Compositor::open(&socket, case.screens.clone(), case.manner.clone())?;
        let pulls = case.pulled.clone().map(|name| -> Box<dyn FnOnce() + Send> {
            let remove = compositor.remover();
            Box::new(move || remove(&name))
        });
        *self.kwin.lock().unwrap() = Kwin { active: case.active.clone(), tablet: case.tablet.unwrap_or_default(), pulls };
        if case.tablet.is_some() {
            self.bus.request_name("org.kde.KWin")?;
        }
        let seen = ended(self.command(case.tool, is_ours, &case.arguments, socket.to_str().context("no name")?, case.language), patience);
        if case.tablet.is_some() {
            self.bus.release_name("org.kde.KWin")?;
        }
        let mut seen = seen?;
        seen.heard = compositor.heard();
        Ok(seen)
    }

    /// KDE's sometimes hears too late that an output has gone, and changes the others. Then it may try again.
    fn both(&self, case: &Case) -> Result<[Seen; 2]> {
        let is_gone = |s: &Seen| s.complaints.iter().any(|c| c.starts_with("kscreen.kwayland: Cannot find output"));
        let (mut theirs, mine) = (self.run(false, case, LONG)?, self.run(true, case, LONG)?);
        for _ in 0..8 {
            if !is_gone(&mine) || is_gone(&theirs) {
                break;
            }
            LATE.fetch_add(1, Ordering::Relaxed);
            theirs = self.run(false, case, LONG)?;
        }
        Ok([theirs, mine])
    }
}

/// How often KDE's changed something although one of the outputs was gone
static LATE: AtomicU32 = AtomicU32::new(0);

/// KDE's libraries write remarks for developers.
fn is_remark(line: &str) -> bool {
    let all = ["kscreen.doctor: Taddaaa! ", "kscreen.doctor: Set output position", "org.kde.kscreen.edid: ", "kf.", "qt.", "Detected locale", "Qt depends on", "If this causes", "for more information"];
    all.iter().any(|s| line.starts_with(s)) || line.starts_with("kscreen.doctor: Output ") && line.contains(" set mode ")
}

/// What the program says until it ends, or until this much time is over
fn ended(mut command: Command, patience: Duration) -> Result<Seen> {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (mut out, mut complaints) = (child.stdout.take().context("no output")?, child.stderr.take().context("no output")?);
    let all = [thread::spawn(move || read(&mut out)), thread::spawn(move || read(&mut complaints))];
    let start = Instant::now();
    let code = loop {
        if let Some(end) = child.try_wait()? {
            break end.code();
        }
        if start.elapsed() > patience {
            child.kill()?;
            child.wait()?;
            break None;
        }
        thread::sleep(Duration::from_micros(500));
    };
    let [out, complaints] = all.map(|t| t.join().expect("nothing to read"));
    Ok(Seen { code, out, complaints: complaints.lines().filter(|l| !l.is_empty() && !is_remark(l)).map(str::to_owned).collect(), heard: Vec::new() })
}

fn read(from: &mut impl Read) -> String {
    let mut all = Vec::new();
    _ = from.read_to_end(&mut all);
    String::from_utf8_lossy(&all).into_owned()
}

fn describe(case: &Case, seen: &[Seen; 2]) -> String {
    let mut text = format!("\n=== {} {:?}\n{:?} active {:?} tablet {:?} pulled {:?} {}\n", case.tool, case.arguments, case.manner, case.active, case.tablet, case.pulled, case.language);
    case.screens.iter().for_each(|s| _ = writeln!(text, "--- {s:?}"));
    for (side, seen) in ["KDE", "ours"].iter().zip(seen) {
        _ = writeln!(text, "+++ {side}: {:?} {:?} {:?}", seen.code, seen.complaints, seen.heard);
    }
    if seen[0].out == seen[1].out {
        return text + &format!("both: {:?}\n", seen[0].out);
    }
    // Only the lines that aren't the same
    let [theirs, mine] = [&seen[0].out, &seen[1].out].map(|o| o.lines().collect::<Vec<_>>());
    for n in 0..theirs.len().max(mine.len()) {
        if theirs.get(n) != mine.get(n) {
            _ = writeln!(text, "line {n}\n  KDE  {:?}\n  ours {:?}", theirs.get(n), mine.get(n));
        }
    }
    text
}

/// All cases with a little less in them
fn less(case: &Case) -> Vec<Case> {
    let mut all = Vec::new();
    let mut without = |change: &dyn Fn(&mut Case)| {
        let mut new = case.clone();
        change(&mut new);
        all.push(new);
    };
    (0..case.screens.len()).for_each(|n| without(&|c| _ = c.screens.remove(n)));
    (0..case.arguments.len()).for_each(|n| without(&|c| _ = c.arguments.remove(n)));
    for (n, screen) in case.screens.iter().enumerate() {
        if screen.modes.len() > 1 {
            without(&|c| (c.screens[n].mode, _) = (None, c.screens[n].modes.pop()));
        }
        for bit in (0..18).filter(|b| screen.can & 1 << b != 0) {
            without(&|c| c.screens[n].can &= !(1 << bit));
        }
    }
    // Without a word, this one never ends.
    all.retain(|c| c.tool != CONSOLE || !c.arguments.is_empty());
    all
}

/// Many random calls. `settle` takes away what is different on purpose.
fn compare(rounds: u64, make: impl Fn(&mut Random) -> Case + Sync, settle: impl Fn(&Case, &mut [Seen; 2]) + Sync) -> Result<()> {
    let [bad, done, applied] = [0; 3].map(AtomicU32::new);
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let work = |thread: u64| -> Result<()> {
        let (stage, mut r) = (Stage::new()?, Random(seed * 7919 + thread * 977 + 13));
        for _ in 0..rounds {
            let case = make(&mut r);
            let look = |case: &Case| -> Result<_> {
                let mut seen = stage.both(case)?;
                settle(case, &mut seen);
                Ok(seen)
            };
            let mut seen = look(&case)?;
            done.fetch_add(1, Ordering::Relaxed);
            applied.fetch_add(u32::from(seen[0].heard.iter().any(|h| h == "apply")), Ordering::Relaxed);
            if seen[0] != seen[1] && bad.fetch_add(1, Ordering::Relaxed) < 8 {
                // The smallest case is easier to read.
                let mut case = case;
                'smaller: loop {
                    for new in less(&case) {
                        let now = look(&new)?;
                        if now[0] != now[1] {
                            (case, seen) = (new, now);
                            continue 'smaller;
                        }
                    }
                    break;
                }
                println!("{}", describe(&case, &seen));
            }
        }
        Ok(())
    };
    thread::scope(|scope| {
        let threads: Vec<_> = (0..5).map(|i| scope.spawn({ let work = &work; move || work(i + 1) })).collect();
        threads.into_iter().try_for_each(|t| t.join().expect("a thread failed"))
    })?;
    let [bad, done, applied] = [&bad, &done, &applied].map(|a| a.load(Ordering::Relaxed));
    println!("{done} calls, {applied} of them asked for changes: {bad} differ. KDE's was late {} times until now", LATE.load(Ordering::Relaxed));
    ensure!(bad == 0);
    Ok(())
}

const NAMES: [&str; 14] = ["eDP-1", "HDMI-A-1", "DP-1", "DP-2", "DP-10", "DVI-I-1", "DVI-D-1", "VGA-1", "Virtual-1", "TV-C4", "TV-SVideo-2", "lvds", "3", "Größe 1"];
const SIZES: [(i32, i32); 8] = [(1920, 1080), (1920, 1200), (2560, 1440), (3840, 2160), (1366, 768), (800, 600), (640, 480), (1080, 1920)];
const REFRESHES: [i32; 12] = [60_000, 59_951, 59_940, 75_000, 74_973, 143_999, 119_880, 50_000, 23_976, 59_125, 59_375, 164_995];

fn mode(r: &mut Random) -> Mode {
    let signal = (r.below(3) == 0).then(|| std::array::from_fn(|n| r.below(if n == 0 { 600_000 } else { 60_000 }) as u32));
    let refresh = if r.below(3) == 0 { r.below(200_000) as i32 + 1 } else { r.one(&REFRESHES) };
    Mode { size: r.one(&SIZES), refresh, is_preferred: r.below(4) == 0, flags: r.one(&[0, 0, 0, 1, 2, 3]), signal }
}

/// Sometimes the compositor is newer than we are.
fn known(r: &mut Random, count: u64) -> u32 { if r.below(30) == 0 { 7 } else { r.below(count) as u32 } }

/// What a screen says about itself, with everything in it that somebody reads
fn label(r: &mut Random) -> Vec<u8> {
    let length = r.one(&[0, 128, 128, 128, 256, 100]);
    let mut all: Vec<_> = (0..length).map(|_| r.below(256) as u8).collect();
    if length >= 128 {
        all[..8].copy_from_slice(if r.below(12) == 0 { &[1, 2, 3, 4, 5, 6, 7, 8] } else { &[0, 255, 255, 255, 255, 255, 255, 0] });
        // Dell, Lenovo, Samsung, or whatever comes
        let maker = r.one(&[[0x10, 0xac], [0x30, 0xae], [0x4c, 0x2d], [all[8], all[9]]]);
        all[8..10].copy_from_slice(&maker);
        for n in 0..4 {
            if r.below(3) == 0 {
                all[[12, 21, 22, 23][n]] = r.one(&[0, 0xff]);
            }
            let block = &mut all[54 + 18 * n..72 + 18 * n];
            if r.below(4) > 0 {
                block[..5].copy_from_slice(&[0, 0, 0, r.one(&[0xfc, 0xff, 0xfe, 0xfb, 0x10]), 0]);
                let text: &[u8; 13] = r.one(&[b"DELL U2723QE\n", b"  a  b\t\xa0c\n   ", b"             ", b"\0\x01\xad\xe4\x7f \x85xyz\n  ", b"0123456789abc"]);
                if r.below(4) > 0 {
                    block[5..].copy_from_slice(text);
                }
                if r.below(3) == 0 {
                    (block[12], block[17]) = (r.one(&[0xff, 120]), r.one(&[0xff, 0]));
                }
            }
        }
        if r.below(12) == 0 {
            all[12..16].fill(0);
        }
    }
    all
}

fn screen(r: &mut Random, n: usize) -> Screen {
    let modes: Vec<_> = (0..1 + r.below(12)).map(|_| mode(r)).collect();
    let part = |r: &mut Random| r.one(&[0, 100, 3300, 4950, 5049, 10_000, 12_345]);
    let switch = |r: &mut Random| r.below(2) as u32;
    let path = |r: &mut Random| r.one(&["", "", "/a/b.icc", "/with \"signs\"/ü.icc"]).to_owned();
    let nits = |r: &mut Random| r.one(&[-1, -1, 0, 1, 250, 1000, 123_456, 1_234_567]);
    Screen {
        name: r.one(&NAMES).into(), uuid: if r.below(12) == 0 { String::new() } else { format!("{:08x}-uuid-{n}", r.below(1 << 32)) }, label: label(r),
        can: match r.below(4) { 0 => 0x3ffff, 1 => 0, _ => r.below(1 << 18) as u32 },
        enabled: r.below(4) > 0, place: [r.below(8000) as i32 - 2000, r.below(4000) as i32 - 1000, r.below(900) as i32, r.below(500) as i32], transform: if r.below(2) == 0 { 0 } else { r.below(8) as i32 },
        scale: if r.below(3) == 0 { 128 + r.below(900) as i32 } else { r.one(&[256, 256, 320, 384, 512, 427]) }, mode: (r.below(8) > 0).then(|| r.below(modes.len() as u64) as usize), modes,
        priority: r.below(5) as u32, source: String::new(), overscan: r.below(101) as u32, vrr: known(r, 3), range: known(r, 3), hdr: switch(r), sdr_brightness: r.below(1000) as u32, wide: switch(r),
        rotates: known(r, 3), profiles: [path(r), path(r)], sources: [known(r, 3), known(r, 3)], limits: [r.one(&[0, 400, 1499]), r.one(&[0, 250, 1_234_567]), r.one(&[0, 5, 100, 12_345])],
        overrides: [nits(r), nits(r), nits(r)], gamut: part(r), brightness: part(r), dimming: part(r), sharpness: part(r), accuracy: known(r, 2), ddc: switch(r),
        bits: [r.one(&[0, 0, 8, 10, 12]), r.one(&[0, 6]), r.one(&[0, 12, 16]), r.one(&[0, 8, 10, 12])], edr: known(r, 2), auto_brightness: switch(r), saving: r.below(5) as u32,
    }
}

const SETTINGS: [(&str, &[&str]); 37] = [
    ("primary", &[]), ("enable", &[]), ("disable", &[]), ("priority", &["1", "2", "0", "100", "101", "x", "-1", " 3 "]), ("position", &["0,0", "1920,0", "-5,7", "1", "1,2,3", "a,b", " 4 ,+5", "", "2147483648,0"]),
    ("scale", &["1.1", "1.5", "1", "1,3", "1.333", "1.001953125", "1.005859375", "0", "0.0", "x", "-1", "-1.1", "2.0", "1e1", "1.2.3", "1.", "0,5"]), ("orientation", &["none", "left", "Right", "inverted", "flipped", "flipped90", "up", "\"\\\t"]),
    ("rotation", &["normal", "LEFT", "right", "flipped180", "flipped270", "90", ""]), ("overscan", &["0", "50", "100", "101", "-1", "x"]), ("vrrpolicy", &["never", "Always", "automatic", "auto"]),
    ("rgbrange", &["automatic", "Full", "limited", "x"]), ("hdr", &["enable", "Disable", "toggle", "on"]), ("sdr-brightness", &["50", "49", "300", "10000", "10001", "x", "-60"]), ("wcg", &["enable", "disable", "Toggle", "x"]),
    ("hdrAndWcg", &["enable", "disable", "toggle", "x"]), ("iccprofile", &["/a/b.c.icc", "", "x", "/ü \"z\".icc"]), ("hdrIccProfile", &["/a/b.c.icc", "", "x"]), ("sdrGamut", &["0", "33", "100", "101", "x", "-1", "5.6"]),
    ("maxBrightnessOverride", &["disable", "0", "300", "x", "4294967295", "5.6"]), ("maxAverageBrightnessOverride", &["disable", "0", "300", "x"]), ("minBrightnessOverride", &["disable", "0", "300", "x", "5.6"]),
    ("colorProfileSource", &["sRGB", "ICC", "EDID", "icc"]), ("hdrColorProfileSource", &["sRGB", "ICC", "EDID"]), ("brightness", &["0", "33", "100", "101", "x", "50.7"]), ("colorPowerTradeoff", &["preferEfficiency", "preferAccuracy", "x"]),
    ("dimming", &["0", "50", "100", "101", "x"]), ("mirror", &["none", "1", "2", "9", "DP-1", "eDP-1", "nobody"]), ("ddcCi", &["allow", "Disallow", "x"]), ("maxbpc", &["automatic", "6", "8", "9", "16", "18", "0", "x"]),
    ("edrPolicy", &["never", "always", "x"]), ("sharpness", &["0", "50", "101", "x"]), ("autoBrightness", &["enable", "disable", "x"]), ("autoRotatePolicy", &["never", "inTabletMode", "always", "x"]), ("abm", &["0", "4", "5", "x"]),
    ("addCustomMode", &["1920.1080.75000", "800.600.59951.reduced", "800.600.60000.full", "800.600.60000.x", "1.2", "x.y.z", "4294967295.1.1", "1.2.3.full.more"]), ("removeCustomMode", &["0", "1", "5", "-1", "x"]), ("nonsense", &["1", ""]),
];

/// `is_right` leaves out most mistakes: with one of them, the compositor hears nothing.
fn order(r: &mut Random, screens: &[Screen], is_right: bool) -> String {
    let n = r.below(screens.len().max(1) as u64) as usize;
    let name = match (r.below(if is_right { 9 } else { 12 }), screens.get(n)) {
        (0..5, Some(s)) => s.name.clone(),
        (5, Some(s)) => s.uuid.clone(),
        (6 | 7, _) => (n + 1).to_string(),
        (8, _) => "activeOutput".into(),
        _ => r.one(&["9", "nobody", "", "0", "-1", " 1"]).to_owned(),
    };
    if let (Some(s), 0) = (screens.get(n), r.below(8)) {
        let m = r.one(&s.modes);
        let before: usize = screens[..n].iter().map(|s| s.modes.len()).sum();
        let own = [format!("{}x{}@{}", m.size.0, m.size.1, (f64::from(m.refresh) / 1000.).round()), (before + 1 + r.below(s.modes.len() as u64) as usize).to_string()];
        return format!("output.{name}.mode.{}", if is_right { r.one(&own) } else { r.one(&["1", "99", "800x600", "640x480@60", ""]).to_owned() });
    }
    let (setting, values) = r.one(&SETTINGS);
    let value = if values.is_empty() { None } else if is_right { Some(values[r.below(2.min(values.len() as u64)) as usize]) } else { Some(r.one(values)) };
    let value = if r.below(40) == 0 { r.one(&[None, Some("x"), Some("1.2.3")]) } else { value };
    let order = format!("output.{name}.{setting}{}", value.map(|v| format!(".{v}")).unwrap_or_default());
    if r.below(60) == 0 { r.one(&["output", "output.1", "Output.1.enable", "x.1.enable", "", "output..", "output.1.", "eDP-1.enable"]).into() } else { order }
}

fn case(r: &mut Random) -> Case {
    let mut screens: Vec<_> = (0..r.one(&[1, 2, 2, 3, 3, 4, 11, 0])).map(|n| screen(r, n)).collect();
    for n in 0..screens.len() {
        if r.below(4) == 0 {
            screens[n].source = if r.below(5) == 0 { "nobody".into() } else { r.one(&screens).uuid };
        }
    }
    let is_right = r.below(3) > 0;
    let mut arguments: Vec<_> = (0..r.one(&[0, 1, 1, 2, 3, 5, 9])).map(|_| order(r, &screens, is_right)).collect();
    if arguments.is_empty() || r.below(8) == 0 {
        arguments.push(r.one(&["-o", "-j", "-oj", "--outputs", "--json"]).into());
    }
    let active = (r.below(10) > 0).then(|| if screens.is_empty() { "nobody".into() } else { r.one(&screens).name });
    let manner = Manner {
        registry: if r.below(2) == 0 { 26 } else { 21 + r.below(6) as u32 }, management: if r.below(2) == 0 { 22 } else { 6 + r.below(17) as u32 },
        refuses: (r.below(8) == 0).then(|| r.one(&[None, Some("Because \"of\" ünicode".into()), Some(String::new())])), has_lamps: true, ..Manner::default()
    };
    let pulled = (!screens.is_empty() && r.below(6) == 0).then(|| r.one(&screens).name);
    Case { tool: DOCTOR, file: None, screens, manner, arguments, active, pulled, tablet: (r.below(6) > 0).then(|| [r.below(2) == 0, r.below(2) == 0]), language: r.one(&["C.UTF-8", "en_US.UTF-8", "de_DE.UTF-8"]) }
}

/// KDE's goes on without the rest if nobody knows where somebody is working, and changes half of what it should.
fn settle(case: &Case, [theirs, mine]: &mut [Seen; 2]) {
    // An older compositor doesn't hear about a change in which nothing is new. KDE's may have begun to say it, which does nothing.
    for seen in [&mut *theirs, &mut *mine] {
        seen.heard.retain({ let is_whole = seen.heard.iter().any(|h| h == "apply"); move |_| is_whole });
    }
    // KDE's doesn't tell that something was refused if there's no reason.
    if mine.out.ends_with("applying config failed! The compositor doesn't say why.\n") && !theirs.out.contains("failed!") {
        theirs.out += "applying config failed! The compositor doesn't say why.\n";
    }
    let is_lost = |s: &Seen| s.complaints.iter().any(|c| c.contains("DBus error from KWin"));
    if (case.active.is_none() || case.tablet.is_none()) && is_lost(theirs) && is_lost(mine) {
        theirs.heard.clear();
        theirs.complaints.retain(|c| !c.starts_with("kscreen.kwayland: Cannot find output"));
        theirs.out = theirs.out.lines().filter(|l| !l.starts_with("applying config failed! ")).map(|l| l.to_owned() + "\n").collect();
    }
    // Too bright for KDE's. It sends the darkest there is.
    for line in theirs.heard.iter_mut().filter(|l| l.contains(": overrides ")) {
        *line = line.replace("-2147483648", "2147483647");
    }
}

/// One screen without anything special, for the tests that look at one thing
fn plain(name: &str, uuid: &str) -> Screen {
    let modes = [((1920, 1080), 60_000), ((1280, 720), 60_000)].map(|(size, refresh)| Mode { size, refresh, is_preferred: false, flags: 0, signal: None });
    Screen {
        name: name.into(), uuid: uuid.into(), label: Vec::new(), can: 0x3ffff, enabled: true, place: [0, 0, 300, 200], transform: 0, scale: 256, modes: modes.into(), mode: Some(0), priority: 1, source: String::new(), overscan: 0, vrr: 0, range: 0, hdr: 0,
        sdr_brightness: 200, wide: 0, rotates: 1, profiles: Default::default(), sources: [0, 2], limits: [0; 3], overrides: [-1; 3], gamut: 0, brightness: 10_000, dimming: 10_000, sharpness: 0, accuracy: 0, ddc: 1, bits: [0, 6, 16, 0],
        edr: 1, auto_brightness: 0, saving: 0,
    }
}

fn simple(arguments: &[&str]) -> Case {
    let manner = Manner { registry: 26, management: 22, has_lamps: true, ..Manner::default() };
    let screens = vec![plain("eDP-1", "one"), Screen { priority: 2, place: [1920, 0, 300, 200], ..plain("DP-2", "two") }];
    Case { tool: DOCTOR, file: None, screens, manner, arguments: arguments.iter().map(|a| (*a).to_owned()).collect(), active: Some("DP-2".into()), tablet: Some([false; 2]), pulled: None, language: "C.UTF-8" }
}

/// Only shows what both do with each line of a file. For whoever wants to know how KDE's behaves.
#[test]
#[ignore = "needs KDE's program"]
fn show() -> Result<()> {
    let stage = Stage::new()?;
    let lines = fs::read_to_string("/work/lines").unwrap_or_default();
    for line in lines.lines() {
        let mut case = simple(&line.trim_start_matches("console ").split(' ').filter(|w| !w.is_empty() && !w.starts_with(':')).collect::<Vec<_>>());
        if line.starts_with("console ") {
            case.tool = CONSOLE;
        }
        for word in line.split(' ') {
            match word {
                ":refuses" => case.manner.refuses = Some(Some("No".into())),
                ":mute" => case.manner.is_mute = true,
                ":silent" => case.manner.is_silent = true,
                ":dies" => case.manner.dies = true,
                ":unmanaged" => case.manner.management = 0,
                ":unknown" => case.manner.registry = 0,
                ":lampless" => case.manner.has_lamps = false,
                ":dark" => case.manner.dark = vec![3, 1],
                ":pulled" => case.pulled = Some("DP-2".into()),
                ":busless" => case.tablet = None,
                ":lost" => case.active = None,
                ":german" => case.language = "de_DE.UTF-8",
                _ => {}
            }
        }
        let start = Instant::now();
        println!("{} in {:?}", describe(&case, &stage.both(&case)?), start.elapsed());
    }
    Ok(())
}

/// Without an order: help, mistakes, and screens that are dark
#[test]
#[ignore = "needs KDE's program"]
fn words() -> Result<()> {
    let make = |r: &mut Random| {
        let words = ["--help", "-h", "--help-all", "-v", "--version", "-i", "--json=1", "--dpms", "--dpms=show", "--dpms=on", "--dpms=off", "-doff", "-don", "-d", "show", "on", "off", "-o", "-j", "-x", "-oxj", "--", "", "output", "a.b", "-reverse", "-platform=x"];
        let mut screens: Vec<_> = (0..=r.one(&[0, 1, 2, 3])).map(|n| screen(r, n)).collect();
        // Without any, KDE's waits for good, or Qt makes one up.
        screens[0].enabled = true;
        let dark = (0..4).map(|_| r.below(4) as u32).collect();
        let arguments = (0..r.below(4)).map(|_| r.one(&words).to_owned()).collect();
        Case { manner: Manner { registry: 26, management: 22, has_lamps: true, dark, ..Manner::default() }, screens, arguments, language: r.one(&["C.UTF-8", "de_DE.UTF-8"]), ..simple(&[]) }
    };
    // What KDE's never ends with has a test of its own.
    let settle = |_: &Case, seen: &mut [Seen; 2]| if seen[1].complaints.iter().any(|c| c.starts_with("--dpms argument")) { seen[0] = seen[1].clone() };
    compare(60, make, settle)
}

/// What is left of what kscreen-console says: without the time, and what its libraries add
fn settle_console(_: &Case, seen: &mut [Seen; 2]) {
    for seen in seen {
        seen.out = seen.out.lines().filter(|l| !is_remark(l)).map(|l| if l.starts_with("Received config. Took ") { "Received" } else { l }.to_owned() + "\n").collect();
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn console() -> Result<()> {
    let make = |r: &mut Random| {
        let arguments = match r.below(8) { 0 => r.one(&["--help", "-h", "--help-all", "-v", "--x", "nonsense", "-reverse outputs"]).split(' ').map(str::to_owned).collect(), _ => vec![r.one(&["outputs", "outputs", "config", "bug", "json"]).to_owned()] };
        // Qt translates its own part of the help and of complaints.
        Case { tool: CONSOLE, file: r.one(&[None, Some("[\n    { \"ü\": 1 }\n]\n"), Some("")]), arguments, language: r.one(&["C.UTF-8", "en_US.UTF-8"]), ..case(r) }
    };
    compare(150, make, settle_console)
}

/// Says what changes until somebody stops it.
#[test]
#[ignore = "needs KDE's program"]
fn following() -> Result<()> {
    let stage = Stage::new()?;
    for arguments in [&[][..], &["monitor"]] {
        let case = Case { tool: CONSOLE, ..simple(arguments) };
        let mut seen = [false, true].map(|is_ours| -> Result<Seen> {
            let socket = stage.world.folder.join(format!("wayland-follow-{is_ours}"));
            let compositor = Compositor::open(&socket, case.screens.clone(), case.manner.clone())?;
            thread::scope(|scope| {
                scope.spawn(|| {
                    for (n, brightness, place) in [(0, 5000, (0, 0)), (1, 10_000, (7, 8)), (1, 10_000, (7, 8))] {
                        thread::sleep(Duration::from_millis(700));
                        compositor.change(n, brightness, place);
                    }
                    thread::sleep(Duration::from_millis(700));
                    compositor.remover()("DP-2");
                });
                ended(stage.command(CONSOLE, is_ours, &case.arguments, socket.to_str().context("no name")?, "C.UTF-8"), Duration::from_millis(3600))
            })
        }).into_iter().collect::<Result<Vec<_>>>()?;
        let mut seen = [seen.remove(0), seen.remove(0)];
        settle_console(&case, &mut seen);
        // KDE's says one more of these after each change.
        for seen in &mut seen {
            let mut lines: Vec<_> = seen.out.lines().map(str::to_owned).collect();
            lines.dedup_by(|a, b| a == b && a.starts_with("Priorities changed"));
            seen.out = lines.join("\n");
        }
        println!("{:?}: {} lines, {} of them about changes", case.arguments, seen[1].out.lines().count(), seen[1].out.matches("Priorities changed").count());
        ensure!(seen[0] == seen[1], "{}", describe(&case, &seen));
    }
    Ok(())
}

/// What is different on purpose: here KDE's changes half of it, sends nonsense or never ends.
#[test]
#[ignore = "needs KDE's program"]
fn own() -> Result<()> {
    let stage = Stage::new()?;
    let order = &["output.1.scale.2", "output.2.disable"][..];
    let with = |arguments: &[&str], change: &dyn Fn(&mut Case)| {
        let mut case = simple(arguments);
        change(&mut case);
        case
    };
    let (mute, silent) = ("The compositor doesn't answer.", "The compositor has gone: ");
    for (case, code, complaint, is_asked) in [
        (with(order, &|c| c.manner.dies = true), 1, silent, false),
        (with(&["output.1.scale.2", "output.activeOutput.enable"], &|c| c.active = None), 0, "kscreen.doctor: DBus error from KWin: ", false),
        (with(&["output.2.scale.2", "output.1.scale.nan"], &|_| {}), 0, "kscreen.doctor: Could not set scale  0  to output  1", false),
        (with(&["output.2.scale.2", "output.1.scale.inf"], &|_| {}), 0, "kscreen.doctor: Could not set scale  0  to output  1", false),
        (with(order, &|c| c.manner.refuses = Some(None)), 0, "", true),
        (with(&["--dpms", "x"], &|_| {}), 1, "--dpms argument not understood (x)", false),
        (with(&["--dpms", "on"], &|c| c.manner.has_lamps = false), 1, "DPMS not supported in this system", false),
        (with(&["--dpms", "show"], &|c| c.screens.clear()), 0, "", false),
        (with(order, &|c| c.manner.is_mute = true), 1, mute, false),
        (with(&["--dpms", "show"], &|c| c.manner.is_mute = true), 1, mute, false),
        (with(order, &|c| c.manner.is_silent = true), 1, mute, true),
    ] {
        let start = Instant::now();
        let seen = stage.run(true, &case, Duration::from_secs(40))?;
        let is_said = seen.complaints.iter().any(|c| c.starts_with(complaint)) || complaint.is_empty() && seen.complaints.is_empty();
        ensure!(seen.code == Some(code) && is_said && seen.heard.contains(&"apply".into()) == is_asked, "{}", describe(&case, &[seen.clone(), seen]));
        println!("{:?}: {:?} after {:?}", case.arguments, seen.complaints, start.elapsed());
    }
    let refused = stage.run(true, &with(order, &|c| c.manner.refuses = Some(None)), LONG)?;
    ensure!(refused.out == "Disabling output 2\napplying config failed! The compositor doesn't say why.\n", "{}", refused.out);
    // What PORTING.md says about KDE's: it crashes without a compositor, and is quiet in a pipe where it isn't told to talk.
    let theirs = ended(stage.command(DOCTOR, false, &["-o".into()], "/nowhere", "C.UTF-8"), LONG)?;
    println!("KDE's without a compositor: {:?} {:?}", theirs.code, theirs.complaints);
    let socket = stage.world.folder.join("wayland-pipe");
    let wrong = with(&["output.1.priority.x"], &|_| {});
    let _compositor = Compositor::open(&socket, wrong.screens, wrong.manner)?;
    for is_ours in [false, true] {
        let mut command = stage.command(DOCTOR, is_ours, &wrong.arguments, socket.to_str().context("no name")?, "C.UTF-8");
        command.env_remove("QT_FORCE_STDERR_LOGGING");
        println!("ours: {is_ours}, in a pipe: {:?}", ended(command, LONG)?.complaints);
    }
    let seen = ended(stage.command(DOCTOR, true, &["-o".into()], "/nowhere", "C.UTF-8"), LONG)?;
    ensure!(seen.code == Some(1) && seen.complaints == ["There is no Wayland compositor (/nowhere: No such file or directory (os error 2))."], "{:?}", seen.complaints);
    Ok(())
}

/// Says at the end how much memory a program has had, in kB: all, and what no other program can share with it
const PEAK: &str = r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
__attribute__((destructor)) static void end(void) {
    char line[256];
    long all = 0, own = 0, n;
    FILE *in = fopen("/proc/self/status", "r"), *out = fopen(getenv("PEAK"), "w");
    while (in && fgets(line, sizeof line, in)) {
        if (sscanf(line, "VmHWM: %ld", &n) == 1) all = n;
        if (sscanf(line, "RssAnon: %ld", &n) == 1) own = n;
    }
    if (out) fprintf(out, "%ld kB, %ld kB of its own", all, own), fclose(out);
}"#;

/// Time and memory
#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    let stage = Stage::new()?;
    let [source, library, peak] = ["peak.c", "peak.so", "peak"].map(|f| stage.world.folder.join(f));
    fs::write(&source, PEAK)?;
    ensure!(Command::new("gcc").args(["-shared", "-fPIC", "-o"]).args([&library, &source]).status()?.success(), "no gcc");
    let socket = stage.world.folder.join("wayland-cost");
    let case = simple(&[]);
    let _compositor = Compositor::open(&socket, case.screens, case.manner)?;
    let name = socket.to_str().context("no name")?;
    for arguments in [&["-o"][..], &["-j"], &["output.1.scale.2"]] {
        let arguments: Vec<_> = arguments.iter().map(|a| (*a).to_owned()).collect();
        for (side, is_ours) in [("KDE's", false), ("ours", true)] {
            let mut times: Vec<_> = (0..40).map(|_| -> Result<Duration> {
                let start = Instant::now();
                stage.command(DOCTOR, is_ours, &arguments, name, "C.UTF-8").output()?;
                Ok(start.elapsed())
            }).collect::<Result<_>>()?;
            times.sort();
            stage.command(DOCTOR, is_ours, &arguments, name, "C.UTF-8").env("LD_PRELOAD", &library).env("PEAK", &peak).output()?;
            println!("{arguments:?} {side}: {:?} in the middle of 40, {}", times[20], fs::read_to_string(&peak)?);
        }
    }
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn settings() -> Result<()> { compare(400, case, settle) }
