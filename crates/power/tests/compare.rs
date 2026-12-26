// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's `PowerDevil` next to ours, on two pretend computers where the same things happen. Everything they call, announce,
//! show and answer has to be the same. Run with tests/services/compare.sh power.
#[path = "compare/around.rs"]
mod around;
#[path = "../src/edid.rs"]
#[allow(dead_code)]
mod edid;
#[path = "compare/stage.rs"]
mod stage;

use anyhow::{Context, Result, ensure};
use around::{Around, Facts, Inhibitor, battery, path, profile_list, properties};
use saphirre_kde::testing::{Random, World, interface};
use stage::{Screen, Stage};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedValue, Structure};

const PROGRAMS: [&str; 2] = ["/usr/lib/org_kde_powerdevil", "/work/target/release/saphirre-power"];
const WHO: [&str; 2] = ["KDE's", "ours"];
const NAME: &str = "org.kde.Solid.PowerManagement";
const POWER: &str = "/org/kde/Solid/PowerManagement";
const POLICY: &str = "/org/kde/Solid/PowerManagement/PolicyAgent";
const ACTIONS: &str = "/org/kde/Solid/PowerManagement/Actions";
const SCREENS: &str = "/org/kde/ScreenBrightness";
const PATIENCE: Duration = Duration::from_millis(2500);

struct Side {
    world: World,
    stage: Stage,
    around: Around,
    bus: Connection,
}

/// What a method gives back, as text
fn answer(bus: &Connection, name: &str, path: &str, interface: &str, member: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> String {
    match bus.call_method(Some(name), path, Some(interface), member, body) {
        Ok(reply) => reply.body().deserialize::<Structure<'_>>().map(|s| s.to_string()).or_else(|_| reply.body().deserialize::<OwnedValue>().map(|v| v.to_string())).unwrap_or_default(),
        Err(zbus::Error::MethodError(name, ..)) => format!("error {name}"),
        Err(e) => format!("error {e}"),
    }
}

impl Side {
    fn new(who: usize, settings: &str, facts: Facts, screens: Vec<Screen>) -> Result<Self> { Self::late(who, settings, facts, screens, &[]) }

    /// Without some of the services
    fn late(who: usize, settings: &str, facts: Facts, screens: Vec<Screen>, missing: &[&'static str]) -> Result<Self> {
        let mut world = World::new("UTC")?;
        world.set_clock(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs().cast_signed())?;
        world.write("config/powerdevilrc", settings)?;
        world.write("config/kdeglobals", "[Sounds]\nEnable=false\n")?;
        // Without this, some of them would only be sounds.
        let events = ["pluggedin", "unplugged", "fullbattery", "lowbattery", "criticalbattery", "lowperipheralbattery"].map(|e| format!("[Event/{e}]\nAction=Popup\n"));
        world.write("config/powerdevil.notifyrc", &events.concat())?;
        let socket = world.folder.join("wayland");
        let stage = Stage::open(&socket, screens)?;
        let words = [("WAYLAND_DISPLAY", &*socket.to_string_lossy()), ("QT_QPA_PLATFORM", "wayland"), ("KSCREEN_BACKEND_INPROCESS", "1"), ("KSCREEN_BACKEND", "KSC_KWayland"),
            // The real screens of the computer that runs the test
            ("POWERDEVIL_NO_DDCUTIL", "1")];
        world.variables = words.map(|(k, v)| (k.to_owned(), v.to_owned())).into();
        if std::env::var_os("TRACE").is_some() {
            world.variables.push(("QT_LOGGING_RULES".into(), "org.kde.powerdevil=true;*powerdevil*.debug=true".into()));
        }
        let driver = world.session.connect()?;
        let around = Around::new(&world, facts, &driver)?;
        for name in missing {
            around.system.release_name(*name)?;
        }
        drop(world.start(PROGRAMS[who], NAME)?);
        Ok(Self { world, stage, around, bus: driver })
    }

    fn ask(&self, path: &str, interface: &str, member: &str) -> String { answer(&self.bus, NAME, path, interface, member, &()) }

    fn action(&self, action: &str, member: &str) -> String { self.ask(&format!("{ACTIONS}/{action}"), &format!("{NAME}.Actions.{action}"), member) }

    /// How everything is now, what has happened since the last time, and how many lines that was
    fn view(&self) -> (Vec<String>, usize) {
        let mut all = self.around.log().clone();
        let count = all.len();
        // Two of three are 67 percent, but not everywhere in KDE's program.
        all.iter_mut().filter(|l| l.ends_with("keyboardBrightnessChanged (66,)")).for_each(|l| *l = l.replace("(66,)", "(67,)"));
        // After sleeping, both make sure that the light is still what it was, but not in the same cases. The light counts.
        all.retain(|l| !l.contains("KbdBacklight.SetBrightness"));
        all.sort();
        // Several in a row look the same as one.
        all.dedup();
        all.push(format!("waits {:?}", self.stage.waits()));
        all.push(format!("screens {:?}", self.stage.screens()));
        all.push(format!("power {:?}", self.stage.with(|s, _| s.modes.clone())));
        {
            let facts = self.around.facts();
            all.push(format!("lights {:?} {:?}", facts.keyboard, facts.backlight));
        }
        for member in ["currentProfile", "isLidClosed", "isLidPresent", "hasDualGpu", "isBatteryConservationModeEnabled", "chargeStartThreshold", "chargeStopThreshold", "backendCapabilities", "batteryRemainingTime", "smoothedBatteryRemainingTime"] {
            all.push(format!("{member} {}", self.ask(POWER, NAME, member)));
        }
        let supports = |a: &str| answer(&self.bus, NAME, POWER, NAME, "isActionSupported", &a);
        let actions = ["BrightnessControl", "DimDisplay", "DPMSControl", "HandleButtonEvents", "KeyboardBrightnessControl", "PowerProfile", "RunScript", "ScreenBrightnessControl", "SuspendSession", "Nonsense"];
        all.push(format!("supports {:?}", actions.map(supports)));
        for (action, member) in [("BrightnessControl", "brightness"), ("BrightnessControl", "brightnessMax"), ("BrightnessControl", "brightnessMin"), ("BrightnessControl", "knownSafeBrightnessMin"), ("BrightnessControl", "brightnessSteps"),
            ("KeyboardBrightnessControl", "keyboardBrightness"), ("KeyboardBrightnessControl", "keyboardBrightnessMax"), ("KeyboardBrightnessControl", "keyboardBrightnessSteps"), ("HandleButtonEvents", "lidAction"),
            ("HandleButtonEvents", "triggersLidAction"), ("PowerProfile", "configuredProfile"), ("PowerProfile", "currentProfile"), ("PowerProfile", "profileChoices"), ("PowerProfile", "performanceInhibitedReason"),
            ("PowerProfile", "performanceDegradedReason"), ("PowerProfile", "profileHolds")]
        {
            all.push(format!("{action}.{member} {}", self.action(action, member)));
        }
        for member in ["CanSuspend", "CanHibernate", "CanHybridSuspend", "CanSuspendThenHibernate", "GetPowerSaveStatus"] {
            all.push(format!("{member} {}", answer(&self.bus, "org.freedesktop.PowerManagement", "/org/freedesktop/PowerManagement", "org.freedesktop.PowerManagement", member, &())));
        }
        all.push(format!("commands {:?}", self.world.read("home/ran")));
        all.push(format!("HasInhibit {}", answer(&self.bus, "org.freedesktop.PowerManagement.Inhibit", "/org/freedesktop/PowerManagement/Inhibit", "org.freedesktop.PowerManagement.Inhibit", "HasInhibit", &())));
        let get_all = |path: &str, interface: &str| answer(&self.bus, NAME, path, "org.freedesktop.DBus.Properties", "GetAll", &interface);
        all.push(format!("policy {} {}", get_all(POLICY, "org.kde.Solid.PowerManagement.PolicyAgent"), self.ask(POLICY, "org.kde.Solid.PowerManagement.PolicyAgent", "ListInhibitions")));
        for what in [1u32, 4, 5, 2] {
            all.push(format!("forbidden {what} {}", answer(&self.bus, NAME, POLICY, "org.kde.Solid.PowerManagement.PolicyAgent", "HasInhibition", &what)));
        }
        all.push(format!("displays {}", get_all(SCREENS, "org.kde.ScreenBrightness")));
        for i in 0..5 {
            let display = get_all(&format!("{SCREENS}/display{i}"), "org.kde.ScreenBrightness.Display");
            if !display.starts_with("error") {
                all.push(format!("display {i} {display}"));
            }
        }
        (all, count)
    }

    /// At first there's nobody who could hear a signal. And KDE's program registers some keys twice, or gives them up
    /// at once if the computer has nothing for them.
    fn tidy_start(&self) {
        let mut log = self.around.log();
        log.retain(|l| !l.starts_with("signal "));
        let key = |line: &str| Some(line.split_once("[\"org_kde_powerdevil\", \"")?.1.split_once('"')?.0.to_owned());
        let last: BTreeMap<_, _> = log.iter().enumerate().filter_map(|(i, l)| Some((key(l)?, i))).collect();
        let mut i = 0;
        log.retain(|l| {
            i += 1;
            key(l).is_none_or(|k| last[&k] == i - 1 && !l.contains("setInactive"))
        });
    }
}

struct Pair {
    sides: [Side; 2],
    wrong: Mutex<Vec<String>>,
    trail: Mutex<Vec<String>>,
}

impl Pair {
    fn new(settings: &str, facts: fn() -> Facts, screens: &[Screen]) -> Result<Self> {
        let sides = thread::scope(|s| [0, 1].map(|who| s.spawn(move || Side::new(who, settings, facts(), screens.to_vec()))).map(|h| h.join().unwrap()));
        let [theirs, ours] = sides;
        let pair = Self { sides: [theirs.context("KDE's")?, ours.context("ours")?], wrong: Mutex::default(), trail: Mutex::default() };
        // There's a lot to say at the start, in no particular order.
        thread::sleep(Duration::from_millis(700));
        pair.sides.iter().for_each(Side::tidy_start);
        pair.check("start");
        Ok(pair)
    }

    /// Waits until both are the same, and notes the difference if that doesn't happen.
    fn check(&self, what: &str) {
        let (start, mut same) = (Instant::now(), 0);
        let [theirs, ours] = loop {
            let [theirs, ours] = thread::scope(|s| [0, 1].map(|i| s.spawn(move || self.sides[i].view())).map(|h| h.join().unwrap()));
            same = if theirs.0 == ours.0 { same + 1 } else { 0 };
            if same == 2 {
                break [theirs.1, ours.1];
            }
            if start.elapsed() > PATIENCE {
                let trail = std::mem::take(&mut *self.trail.lock().unwrap());
                let mut text = format!("{}after {what}:\n", trail[trail.len().saturating_sub(60)..].concat());
                let mut only = |who: &str, these: &[String], those: &[String]| these.iter().filter(|l| !those.contains(l)).for_each(|l| _ = writeln!(text, "  only {who}: {l}"));
                only(WHO[0], &theirs.0, &ours.0);
                only(WHO[1], &ours.0, &theirs.0);
                self.wrong.lock().unwrap().push(text);
                break [theirs.1, ours.1];
            }
            thread::sleep(Duration::from_millis(15));
        };
        // Whatever has come since then counts for the next step.
        for ((side, count), who) in self.sides.iter().zip([theirs, ours]).zip(WHO) {
            let done: Vec<_> = side.around.log().drain(..count).collect();
            if std::env::var_os("TRACE").is_some() {
                done.iter().for_each(|l| println!("{:?} {what}: {who} {l}", start.elapsed()));
            }
        }
        self.trail.lock().unwrap().push(format!("  {what}\n"));
    }

    fn both(&self, what: &str, work: impl Fn(&Side) -> Result<String>) -> Result<()> {
        let [theirs, ours] = [work(&self.sides[0])?, work(&self.sides[1])?];
        if theirs != ours {
            self.wrong.lock().unwrap().push(format!("{what} answers:\n  KDE's: {theirs}\n  ours: {ours}\n"));
        }
        self.check(what);
        Ok(())
    }

    fn step(&self, step: &Step) -> Result<()> { self.both(&format!("{step:?}"), |side| step.go(side)) }

    fn is_wrong(&self) -> bool { self.wrong.lock().unwrap().len() > 2 }

    /// After a few differences, everything is different.
    fn steps(&self, steps: &[Step]) -> Result<()> { steps.iter().take_while(|_| !self.is_wrong()).try_for_each(|s| self.step(s)) }

    fn end(mut self) -> Result<()> {
        thread::sleep(Duration::from_millis(200));
        self.check("the end");
        let mut wrong = std::mem::take(self.wrong.get_mut().unwrap());
        for (side, who) in self.sides.iter_mut().zip(WHO) {
            if !side.world.running() {
                wrong.push(format!("{who} has ended: {}", side.world.end()));
            }
        }
        let ours = self.sides[1].world.read("log").unwrap_or_default();
        if std::env::var_os("TRACE").is_some() {
            println!("KDE's says:\n{}", self.sides[0].world.read("log").unwrap_or_default());
        }
        ensure!(wrong.is_empty(), "{} differences\n{}\nours says:\n{ours}", wrong.len(), wrong[..wrong.len().min(12)].concat());
        Ok(())
    }
}

#[derive(Clone, Debug)]
enum Step {
    Away(u32),
    Back,
    Plugged(bool),
    Lid(bool),
    Battery(f64, u32),
    /// Another one: its kind, percent and state
    Device(&'static str, u32, f64, u32),
    NoDevice(&'static str),
    Energy(f64, f64, u32, u64),
    Press(&'static str),
    Lock(bool),
    Sleeps(bool),
    Front(bool),
    Tablet(bool),
    Activity(&'static str),
    Inhibitors(Vec<Inhibitor>),
    Light(i32),
    /// The computer wakes up, but the keyboard's light doesn't.
    WakesDark,
    Lamp(u32),
    Profile(&'static str, &'static str),
    Profiles(&'static [&'static str], &'static str),
    Shine(&'static str, u32),
    Add(Screen),
    Remove(&'static str),
    Refuse(bool),
    Settings(String),
    Answer(&'static str),
    Dismiss,
    Wait(u64),
    Set(&'static str, &'static str, i32),
    Hold(u32, &'static str, &'static str),
    Release(u32),
    Allow(&'static str, &'static str, bool),
    Inhibit(&'static str),
    UnInhibit(u32),
    Bright(i32, u32),
    Ratio(f64, u32),
    Notch(u32, u32),
    Fast(&'static str),
    HoldFast(&'static str),
    ReleaseFast(u32),
    /// One after the other, but without a look in between
    Together(Vec<Step>),
}

impl Step {
    fn go(&self, side: &Side) -> Result<String> {
        let Side { stage, around, bus, world } = side;
        let nothing = Ok(String::new());
        let policy = "org.kde.Solid.PowerManagement.PolicyAgent";
        let inhibit = |member: &str, body: &dyn Fn(&str) -> String| Ok(body(member));
        match self {
            Self::Together(steps) => return steps.iter().map(|s| {
                let said = s.go(side);
                thread::sleep(Duration::from_millis(200));
                said
            }).collect(),
            Self::Away(ms) => stage.away(*ms),
            Self::Back => stage.back(),
            Self::Plugged(plugged) => around.upower("OnBattery", !plugged)?,
            Self::Lid(closed) => around.upower("LidIsClosed", *closed)?,
            Self::Battery(percent, state) => around.device(&path("battery_BAT0"), battery(*percent, *state))?,
            Self::Device(name, kind, percent, state) => {
                let mut device = battery(*percent, *state);
                device.extend(properties([("Type", (*kind).into()), ("PowerSupply", (*kind <= 3).into()), ("Vendor", "Logi".into()), ("Model", (*name).into())]));
                around.device(&path(name), device)?;
            }
            Self::NoDevice(name) => around.no_device(&path(name))?,
            Self::Energy(energy, rate, state, time) => {
                let new = properties([("Energy", (*energy).into()), ("EnergyRate", (*rate).into()), ("State", (*state).into()), ("UpdateTime", (*time).into())]);
                around.device(&path("DisplayDevice"), new)?;
            }
            Self::Press(key) => around.press(key)?,
            Self::Lock(locked) => around.lock(*locked)?,
            Self::Sleeps(sleeps) => around.sleeps(*sleeps)?,
            Self::Front(front) => around.in_front(*front)?,
            Self::Tablet(tablet) => around.tablet(*tablet)?,
            Self::Activity(id) => around.activity(id)?,
            Self::Inhibitors(all) => around.inhibitors(all.clone())?,
            Self::Light(now) => around.light(*now)?,
            Self::WakesDark => {
                around.forget_light();
                around.sleeps(false)?;
            }
            Self::Lamp(value) => stage.ask_lamps(*value),
            Self::Profile(key, value) => around.profiles(key, (*value).into())?,
            Self::Profiles(names, driver) => around.profiles("Profiles", profile_list(names, driver))?,
            Self::Shine(name, value) => {
                let value = *value;
                stage.change(name, move |s| s.brightness = value);
            }
            Self::Add(screen) => stage.add(screen.clone()),
            Self::Remove(name) => stage.remove(name),
            Self::Refuse(refuses) => {
                let refuses = *refuses;
                stage.with(move |s, _| s.refuses = refuses);
            }
            Self::Settings(text) => {
                world.write("config/powerdevilrc", text)?;
                return Ok(side.ask(POWER, NAME, "refreshStatus"));
            }
            Self::Answer(button) => around.answer(button)?,
            Self::Dismiss => around.dismiss()?,
            // Both wait at the same time.
            Self::Wait(ms) => thread::sleep(Duration::from_millis(*ms / 2)),
            Self::Set(action, member, value) => return Ok(answer(bus, NAME, &format!("{ACTIONS}/{action}"), &format!("{NAME}.Actions.{action}"), member, value)),
            Self::Hold(what, who, why) => return Ok(answer(bus, NAME, POLICY, policy, "AddInhibition", &(what, who, why))),
            Self::Release(id) => return Ok(answer(bus, NAME, POLICY, policy, "ReleaseInhibition", id)),
            Self::Allow(who, why, yes) => return Ok(answer(bus, NAME, POLICY, policy, "SetInhibitionAllowed", &(who, why, yes))),
            Self::Inhibit(who) => return inhibit("Inhibit", &|m| answer(bus, "org.freedesktop.PowerManagement.Inhibit", "/org/freedesktop/PowerManagement/Inhibit", "org.freedesktop.PowerManagement.Inhibit", m, &(who, "Reason"))),
            Self::UnInhibit(id) => return inhibit("UnInhibit", &|m| answer(bus, "org.freedesktop.PowerManagement.Inhibit", "/org/freedesktop/PowerManagement/Inhibit", "org.freedesktop.PowerManagement.Inhibit", m, id)),
            Self::Bright(value, flags) => return Ok(answer(bus, NAME, &format!("{SCREENS}/display0"), "org.kde.ScreenBrightness.Display", "SetBrightness", &(value, flags))),
            Self::Ratio(by, flags) => return Ok(answer(bus, NAME, SCREENS, "org.kde.ScreenBrightness", "AdjustBrightnessRatio", &(by, flags))),
            Self::Notch(press, flags) => return Ok(answer(bus, NAME, SCREENS, "org.kde.ScreenBrightness", "AdjustBrightnessStepWithContext", &(press, flags, "test"))),
            Self::Fast(name) => return Ok(answer(bus, NAME, &format!("{ACTIONS}/PowerProfile"), "org.kde.Solid.PowerManagement.Actions.PowerProfile", "setProfile", name)),
            Self::HoldFast(name) => return Ok(answer(bus, NAME, &format!("{ACTIONS}/PowerProfile"), "org.kde.Solid.PowerManagement.Actions.PowerProfile", "holdProfile", &(name, "Game", "game"))),
            Self::ReleaseFast(id) => return Ok(answer(bus, NAME, &format!("{ACTIONS}/PowerProfile"), "org.kde.Solid.PowerManagement.Actions.PowerProfile", "releaseProfile", id)),
        }
        nothing
    }
}

fn inside() -> Vec<Screen> { vec![Screen::new("eDP-1", 1, 6000)] }

fn outside(name: &str, priority: u32) -> Screen { Screen { label: Some((*b"DEL", "U2720Q".into())), ..Screen::new(name, priority, 8000) } }

#[test]
#[ignore = "needs KDE's program"]
fn interfaces() -> Result<()> {
    let pair = Pair::new("", Facts::laptop, &inside())?;
    let paths = ["/", POWER, POLICY, SCREENS, "/org/kde/ScreenBrightness/display0", "/org/freedesktop/PowerManagement", "/org/freedesktop/PowerManagement/Inhibit", ACTIONS].map(str::to_owned);
    let actions = ["BrightnessControl", "KeyboardBrightnessControl", "HandleButtonEvents", "SuspendSession", "PowerProfile"].map(|a| format!("{ACTIONS}/{a}"));
    for path in paths.iter().chain(&actions) {
        // KDE's program describes these two in another way than it sends them (`holds` compares that), and one object is empty.
        let known = |l: &String| ["ListInhibitions", "InhibitionsChanged", "node ScreenBrightnessControl"].iter().any(|k| l.contains(k));
        let [theirs, ours] = [0, 1].map(|i| interface(&pair.sides[i].bus, NAME, path).unwrap_or_default().into_iter().filter(|l| !known(l)).collect::<Vec<_>>());
        let mut text = String::new();
        theirs.iter().filter(|l| !ours.contains(l)).for_each(|l| _ = writeln!(text, "  only KDE's: {l}"));
        ours.iter().filter(|l| !theirs.contains(l)).for_each(|l| _ = writeln!(text, "  only ours: {l}"));
        if !text.is_empty() {
            pair.wrong.lock().unwrap().push(format!("{path}\n{text}"));
        }
    }
    pair.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn a_day() -> Result<()> {
    use Step::*;
    let pair = Pair::new("", Facts::laptop, &inside())?;
    pair.steps(&[
        Away(300_000), Back, Away(300_000), Away(600_000), Back, Away(900_000), Sleeps(true), Sleeps(false), Back, Light(3), Sleeps(true), WakesDark, Plugged(false), Away(120_000), Plugged(true), Back, Plugged(false), Battery(50., 2), Battery(11., 2), Battery(10., 2), Battery(9., 2),
        Plugged(true), Battery(12., 1), Battery(99., 1), Battery(100., 4), Lid(true), Plugged(false), Plugged(true), Sleeps(true), Lid(false), Sleeps(false), Lock(true), Away(60_000), Back, Lock(false), Front(false), Away(900_000), Back, Front(true), Lock(true), Sleeps(true), Sleeps(false), Lock(false),
    ])?;
    pair.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn keys() -> Result<()> {
    use Step::*;
    let pair = Pair::new("[AC][SuspendAndShutdown]\nPowerButtonAction=32\nPowerDownAction=16\n", Facts::laptop, &[Screen::new("eDP-1", 1, 6000), outside("DP-3", 2)])?;
    pair.steps(&[
        Press("Increase Screen Brightness"), Press("Increase Screen Brightness"), Press("Increase Screen Brightness Small"), Press("Decrease Screen Brightness Small"), Press("Decrease Screen Brightness"), Press("Decrease Screen Brightness"),
        Press("Increase Keyboard Brightness"), Press("Increase Keyboard Brightness"), Press("Toggle Keyboard Backlight"), Press("Toggle Keyboard Backlight"), Press("Decrease Keyboard Brightness"), Light(0), Press("Decrease Keyboard Brightness"),
        Press("powerProfile"), Press("powerProfile"), Press("powerProfile"), Press("PowerOff"), Press("PowerDown"), Press("Turn Off Screen"), Press("Sleep"), Press("Hibernate"), Tablet(true), Press("PowerOff"), Tablet(false),
    ])?;
    pair.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn holds() -> Result<()> {
    use Step::*;
    let pair = Pair::new("[Inhibitions]\nBlockedInhibitions=Bad:Always\n", Facts::laptop, &inside())?;
    let logind = |what: &str, who: &str| -> Inhibitor { (what.into(), who.into(), "Because".into(), "block".into(), 1000, 4242) };
    pair.steps(&[
        // It takes five seconds until a wish counts.
        Hold(4, "Player", "Film"), Wait(1500), Hold(1, "Browser", "Download"), Hold(5, "Bad", "Always"), Inhibit("Old"), Wait(5300), Away(900_000), Back, Lock(true), Away(900_000), Back, Lock(false), Release(1), Release(1), Allow("Browser", "Download", false),
        Allow("Bad", "Always", true), Away(900_000), Back, UnInhibit(4), Release(2), Release(3), Inhibitors(vec![logind("sleep:idle", "Updater"), logind("handle-lid-switch", "Somebody")]), Wait(5300), Inhibitors(vec![]),
        Hold(4, "Short", "Moment"), Release(5), Release(6), Release(77), Wait(5300),
    ])?;
    pair.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn screens() -> Result<()> {
    use Step::*;
    let pair = Pair::new("", Facts::laptop, &inside())?;
    pair.steps(&[
        Bright(7000, 0), Bright(7000, 0), Bright(20_000, 1), Bright(-5, 0), Set("BrightnessControl", "setBrightness", 3000), Set("BrightnessControl", "setBrightnessSilent", 3100), Shine("eDP-1", 4000), Add(outside("DP-3", 2)), Ratio(0.1, 0),
        Ratio(-0.9, 1), Notch(0, 0), Notch(1, 1), Notch(2, 0), Notch(3, 0), Notch(9, 0), Lamp(700), Lid(true), Lid(false), Away(300_000), Shine("DP-3", 100), Back, Refuse(true), Bright(500, 0), Refuse(false), Bright(600, 0), Remove("DP-3"), Lid(true),
        Set("KeyboardBrightnessControl", "setKeyboardBrightness", 1), Set("KeyboardBrightnessControl", "setKeyboardBrightnessSilent", 3), Set("KeyboardBrightnessControl", "setKeyboardBrightness", 0),
    ])?;
    pair.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn performance() -> Result<()> {
    use Step::*;
    let settings = "[AC][Performance]\nPowerProfile=performance\n[LowBattery][Performance]\nPowerProfile=power-saver\n";
    let pair = Pair::new(settings, Facts::laptop, &inside())?;
    pair.steps(&[
        Plugged(false), Plugged(true), Fast("balanced"), Fast("nonsense"), HoldFast("performance"), HoldFast("nonsense"), ReleaseFast(1), Profile("PerformanceInhibited", "lap-detected"), Profile("PerformanceDegraded", "high-operating-temperature"),
        Profile("ActiveProfile", "power-saver"), Profiles(&["power-saver", "balanced"], "platform_profile"), Profiles(&["balanced"], "placeholder"), Settings(String::new()), Plugged(false), Battery(5., 2),
    ])?;
    pair.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn activities() -> Result<()> {
    use Step::*;
    let settings = "[Activities][one]\nInhibitSuspend=true\n[Activities][two]\nInhibitScreenManagement=true\nInhibitSuspend=true\n[Activities][three]\nInhibitSuspend=true\n";
    let pair = Pair::new(settings, Facts::laptop, &inside())?;
    // Between two that both keep it awake, KDE's lets go for five seconds. Ours doesn't, see the tests of `mind`.
    pair.steps(&[
        Activity("two"), Wait(5300), Away(900_000), Back, Activity("none"), Away(900_000), Back, Activity("three"), Wait(5300), Away(900_000), Back, Activity("none"), Activity("two"), Wait(1000), Activity("none"), Wait(5300), Plugged(false),
        Activity("one"), Wait(5300), Away(600_000), Back,
    ])?;
    pair.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn commands() -> Result<()> {
    use Step::*;
    // KDE's program doesn't look after the words, only after quotes.
    let run = |words: &str| format!(r#"sh -c "echo {words} >> $HOME/ran" "a  """b" c""d"#);
    let of = |source: &str| format!("[{source}][RunScript]\nProfileLoadCommand={}\nProfileUnloadCommand={}\nIdleTimeoutCommand={}\nRunScriptIdleTimeoutSec=7\n", run(&format!("{source} comes $0 $1")), run(&format!("{source} goes")), run(&format!("{source} waits")));
    let pair = Pair::new(&(of("AC") + &of("Battery") + "[LowBattery][RunScript]\nProfileLoadCommand=/nowhere/at/all\n"), Facts::laptop, &inside())?;
    pair.steps(&[Away(7000), Back, Plugged(false), Away(7000), Hold(4, "Player", "Film"), Wait(5300), Back, Away(7000), Battery(8., 2), Plugged(true), Settings(of("AC")), Settings(String::new())])?;
    pair.end()
}

#[test]
#[ignore = "needs KDE's program"]
fn messages() -> Result<()> {
    use Step::*;
    let pair = Pair::new("[BatteryManagement]\nBatteryCriticalAction=8\n", Facts::laptop, &inside())?;
    pair.steps(&[
        Device("Mouse", 5, 50., 2), Device("Mouse", 5, 9., 2), Device("Mouse", 5, 8., 2), Device("Head", 17, 4., 0), Device("Phone", 8, 3., 1), Device("Ears", 28, 3., 2), Device("Pad", 12, 0., 2), NoDevice("Mouse"),
        Plugged(false), Battery(10., 2), Dismiss, Battery(9., 2), Battery(5., 2), Battery(4., 2), Answer("2"), Battery(3., 2), Lock(true), Lock(false), Answer("1"), Plugged(true), Battery(60., 1), Plugged(false), Battery(2., 2),
        // KDE's only follows the settings for a battery that isn't low once it has a reason to look at them.
        Together(vec![Device("battery_BAT1", 2, 60., 2), Settings("[BatteryManagement]\nBatteryCriticalAction=8\n".into())]), Plugged(true), NoDevice("battery_BAT1"),
        // KDE's doesn't know how long ago the first one was.
        Energy(20., 10., 2, 1010), Energy(19., 20., 2, 1080), Energy(18., 14., 2, 1110), Energy(30., 15., 1, 1170), Energy(50., 0., 4, 1200),
        // Nobody has closed the first warning when the next one comes.
        Device("Keys", 6, 7., 2), Battery(60., 2), Plugged(false), Battery(9., 2), Battery(4., 2), Plugged(true), Battery(100., 4), Plugged(false),
    ])?;
    pair.end()
}

/// Settings that people could have chosen
fn settings(r: &mut Random) -> String {
    let mut text = String::new();
    for profile in ["AC", "Battery", "LowBattery"] {
        let mut group = |name: &str, all: Vec<(&str, String)>| {
            _ = writeln!(text, "[{profile}][{name}]");
            all.into_iter().for_each(|(k, v)| _ = writeln!(text, "{k}={v}"));
        };
        let yes = |r: &mut Random| (r.below(2) == 0).to_string();
        let seconds = |r: &mut Random| r.one(&["1", "30", "60", "120", "300", "0", "-1"]).to_owned();
        let deed = |r: &mut Random| r.one(&["0", "1", "2", "8", "16", "32", "64", "128", "1"]).to_owned();
        if r.below(2) == 0 {
            group("Display", vec![
                ("DimDisplayWhenIdle", yes(r)), ("DimDisplayIdleTimeoutSec", r.one(&["1", "30", "60", "120", "300", "0"]).into()), ("TurnOffDisplayWhenIdle", yes(r)), ("TurnOffDisplayIdleTimeoutSec", seconds(r)), ("TurnOffDisplayIdleTimeoutWhenLockedSec", seconds(r)),
                ("LockBeforeTurnOffDisplay", yes(r)), ("UseProfileSpecificDisplayBrightness", yes(r)), ("DisplayBrightness", r.below(101).to_string()),
            ]);
        }
        if r.below(2) == 0 {
            group("SuspendAndShutdown", vec![
                ("AutoSuspendAction", deed(r)), ("AutoSuspendIdleTimeoutSec", seconds(r)), ("PowerButtonAction", deed(r)), ("PowerDownAction", deed(r)), ("LidAction", deed(r)), ("InhibitLidActionWhenExternalMonitorPresent", yes(r)),
                ("SleepMode", r.one(&["1", "2", "3"]).into()),
            ]);
        }
        // When it comes back from being dark, KDE's program takes these percents for steps, so that only full works.
        if r.below(3) == 0 {
            group("Keyboard", vec![("UseProfileSpecificKeyboardBrightness", yes(r)), ("KeyboardBrightness", r.one(&["0", "90", "100"]).into())]);
        }
        if r.below(3) == 0 {
            group("Performance", vec![("PowerProfile", r.one(&["", "performance", "balanced", "power-saver"]).into())]);
        }
    }
    if r.below(3) == 0 {
        _ = writeln!(text, "[BatteryManagement]\nBatteryLowLevel={}\nBatteryCriticalLevel={}\nBatteryCriticalAction={}", 5 + r.below(30), r.below(15), r.one(&["0", "1", "2", "8"]));
    }
    text
}

/// What the next steps depend on
struct Now {
    /// The user's session is the one that's visible.
    front: bool,
    away: bool,
    asleep: bool,
    /// The settings say how bright the keyboard has to be.
    keyboard: bool,
    percent: f64,
}

/// Without the few cases where ours is different on purpose:
/// - While somebody else's session is in front, KDE's program waits for this user again after every change, but doesn't do
///   anything with it. Ours doesn't wait.
/// - If the cord moves while the keyboard is dark, KDE's program follows the settings and then forgets about them.
/// - Pulling out the cord when the battery is almost empty is no reason for a warning to KDE's program.
fn random_step(r: &mut Random, now: &mut Now) -> Step {
    let step = match now {
        Now { asleep: true, .. } => r.one(&[Step::Sleeps(false), Step::Sleeps(false), Step::Lock(true), Step::Lid(true), Step::Lid(false), Step::Battery(20., 2)]),
        Now { front: false, .. } => r.one(&[Step::Away(900_000), Step::Front(true)]),
        _ => any_step(r),
    };
    let step = if now.away && now.keyboard && matches!(step, Step::Plugged(_) | Step::Battery(..)) { Step::Back } else { step };
    // The settings call at most 34 percent low.
    let step = if now.percent < 35. && matches!(step, Step::Plugged(false)) { Step::Battery(80., 1) } else { step };
    match &step {
        Step::Battery(percent, _) => now.percent = *percent,
        Step::Away(_) => now.away = true,
        Step::Back => now.away = false,
        Step::Front(front) => now.front = *front,
        Step::Sleeps(sleeps) => now.asleep = *sleeps,
        Step::Settings(text) => now.keyboard = text.contains(KEYBOARD),
        _ => {}
    }
    step
}

const KEYBOARD: &str = "UseProfileSpecificKeyboardBrightness=true";

fn any_step(r: &mut Random) -> Step {
    use Step::*;
    match r.below(28) {
        0..=3 => Away(r.one(&[1_000, 30_000, 60_000, 300_000, 900_000])),
        4..=6 => Back,
        7 | 8 => Plugged(r.below(2) == 0),
        9 | 10 => Lid(r.below(2) == 0),
        11 | 12 => Battery(r.one(&[3., 5., 8., 10., 15., 30., 80., 100.]), r.one(&[1, 2, 4])),
        13 | 14 => Press(r.one(&["Increase Screen Brightness", "Decrease Screen Brightness", "Increase Keyboard Brightness", "Decrease Keyboard Brightness", "Toggle Keyboard Backlight", "powerProfile", "PowerOff", "PowerDown", "Sleep", "Turn Off Screen"])),
        15 | 16 => Lock(r.below(2) == 0),
        17 => Front(false),
        18 => Settings(settings(r)),
        19 => Bright(r.below(10_001) as i32, r.below(2) as u32),
        20 => Shine("eDP-1", r.below(10_001) as u32),
        21 => Light(r.below(4) as i32),
        22 => Notch(r.below(4) as u32, 0),
        23 => Set("KeyboardBrightnessControl", "setKeyboardBrightnessSilent", r.below(4) as i32),
        24 | 25 => Sleeps(true),
        26 => Fast(r.one(&["balanced", "performance", "power-saver"])),
        _ => Tablet(r.below(3) == 0),
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn anything() -> Result<()> {
    let seeds = |name: &str, default: u64| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(default);
    let (first, last) = (seeds("FIRST", 1), seeds("LAST", 16));
    let one = |seed: u64| -> Result<()> {
        let mut r = Random(seed * 7919 + 5);
        let first = settings(&mut r);
        let screens = if r.below(3) == 0 { vec![Screen::new("eDP-1", 1, 6000), outside("HDMI-A-1", 2)] } else { inside() };
        let pair = Pair::new(&first, Facts::laptop, &screens)?;
        let mut now = Now { front: true, away: false, asleep: false, keyboard: first.contains(KEYBOARD), percent: 80. };
        // Until a screen that was only gone for a moment is gone for good
        thread::sleep(Duration::from_millis(1800));
        for _ in 0..60 {
            pair.step(&random_step(&mut r, &mut now))?;
            if !pair.wrong.lock().unwrap().is_empty() {
                break;
            }
        }
        pair.end().with_context(|| first)
    };
    let (next, failed) = (AtomicU64::new(first), Mutex::new(Vec::new()));
    thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(seed) = Some(next.fetch_add(1, Ordering::Relaxed)).filter(|s| *s <= last) {
                    if let Err(e) = one(seed) {
                        failed.lock().unwrap().push(format!("seed {seed}: {e:#}\n"));
                    }
                }
            });
        }
    });
    let failed = failed.into_inner()?;
    ensure!(failed.is_empty(), "{}", failed.concat());
    Ok(())
}

/// What it's called, what it has, and its screens
type Computer = (&'static str, fn() -> Facts, Vec<Screen>);

#[test]
#[ignore = "needs KDE's program"]
fn other_computers() -> Result<()> {
    let low = || {
        let mut facts = Facts::laptop();
        facts.upower.insert("OnBattery".into(), true.into());
        facts.devices.insert(path("battery_BAT0"), battery(4., 2));
        facts
    };
    let closed = || {
        let mut facts = Facts::laptop();
        facts.upower.insert("LidIsClosed".into(), true.into());
        (facts.careful, facts.two_graphics) = (Some(true), true);
        facts
    };
    let machine = || {
        let mut facts = Facts::desktop();
        (facts.virtual_machine, facts.profiles) = ("kvm".into(), None);
        facts.can = BTreeMap::from([("CanSuspend", "yes"), ("CanHibernate", "na"), ("CanHybridSleep", "no"), ("CanSuspendThenHibernate", "challenge")].map(|(k, v)| (k.to_owned(), v.to_owned())));
        facts
    };
    let tablet = || Facts { tablet: true, ..Facts::laptop() };
    let all: [Computer; 6] = [
        ("low", low, inside()), ("closed", closed, inside()), ("docked", closed, vec![Screen::new("eDP-1", 1, 6000), outside("DP-3", 2)]), ("virtual", machine, vec![Screen { adjustable: false, ..Screen::new("Virtual-1", 1, 0) }]),
        ("desktop", Facts::desktop, vec![outside("DP-1", 2), Screen { label: None, ..outside("DP-2", 1) }]), ("tablet", tablet, inside()),
    ];
    let failed = thread::scope(|s| {
        let all = all.map(|(name, facts, screens)| (name, s.spawn(move || -> Result<()> {
            let pair = Pair::new("", facts, &screens)?;
            // Until a screen that was only gone for a moment is gone for good
            thread::sleep(Duration::from_millis(2300));
            pair.end()
        })));
        all.into_iter().filter_map(|(name, h)| Some(format!("{name}: {:#}\n", h.join().unwrap().err()?))).collect::<Vec<_>>()
    });
    ensure!(failed.is_empty(), "{}", failed.concat());
    Ok(())
}

/// UPower comes late, and starts again while nobody listens. So does logind. Only ours.
#[test]
#[ignore = "needs the finished system"]
fn services_start_again() -> Result<()> {
    let mut side = Side::late(1, "", Facts::laptop(), inside(), &[around::UPOWER])?;
    let until = |what: &str, is: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !is() {
            ensure!(start.elapsed() < PATIENCE, "{what}: {:#?}\n{}", side.view().0, side.world.read("log").unwrap_or_default());
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    };
    let says = |member: &str, what: &str| side.ask(POWER, NAME, member).contains(what);
    let heard = |what: &str| side.around.log().iter().any(|l| l.contains(what));
    let anew = |name: &'static str, change: &dyn Fn()| -> Result<()> {
        side.around.system.release_name(name)?;
        thread::sleep(Duration::from_millis(100));
        change();
        side.around.log().clear();
        Ok(side.around.system.request_name(name)?)
    };
    ensure!(says("currentProfile", "AC") && says("isLidPresent", "false"), "{:?}", side.view().0);
    side.around.system.request_name(around::UPOWER)?;
    until("the lid", &|| says("isLidPresent", "true"))?;

    // While it's away, somebody pulls out the cord, uses the battery and closes the lid.
    anew(around::UPOWER, &|| {
        let mut facts = side.around.facts();
        facts.upower.extend([("OnBattery".to_owned(), true.into()), ("LidIsClosed".to_owned(), true.into())]);
        facts.devices.insert(path("battery_BAT0"), battery(8., 2));
    })?;
    until("the low battery", &|| says("currentProfile", "LowBattery") && says("isLidClosed", "true") && heard("Battery Low (8% Remaining)"))?;
    until("sleeping", &|| heard("Manager.Suspend"))?;
    // It still listens.
    side.around.upower("LidIsClosed", false)?;
    side.around.upower("OnBattery", false)?;
    until("the cord", &|| says("currentProfile", "AC") && says("isLidClosed", "false"))?;

    anew("org.freedesktop.login1", &|| side.around.facts().in_front = false)?;
    until("a new promise to look after the lid", &|| heard("handle-lid-switch"))?;
    until("the other session", &|| side.stage.waits().is_empty())?;
    side.around.in_front(true)?;
    until("our session", &|| !side.stage.waits().is_empty())?;
    side.around.log().clear();
    side.around.sleeps(false)?;
    until("waking up", &|| heard("resumingFromSuspend"))?;
    ensure!(side.world.running(), "it has ended");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    let mut all = Vec::new();
    for who in [0, 1] {
        let start = Instant::now();
        let side = Side::new(who, "", Facts::laptop(), inside())?;
        let ready = start.elapsed().as_millis();
        // Until everything has been loaded. Then the battery gets emptier sixty times.
        thread::sleep(Duration::from_secs(3));
        for i in 0..60 {
            Step::Battery(80. - f64::from(i), 2).go(&side)?;
            thread::sleep(Duration::from_millis(20));
        }
        let (own, _, time) = side.world.cost()?;
        println!("{}: ready after {ready} ms, {own} kB of its own, {time} ms of work", PROGRAMS[who]);
        all.push(own);
    }
    ensure!(all[1] < all[0], "ours needs more");
    Ok(())
}
