// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A computer and a session that aren't there: UPower, logind, performance profiles, helpers with root's rights, messages
//! and the panel. Everything a program calls or announces is written down.
use anyhow::{Context, Result};
use saphirre_kde::qt;
use saphirre_kde::testing::{Bus, World};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::{Header, Type};
use zbus::zvariant::{DynamicType, ObjectPath, OwnedValue, Structure, Value};
use zbus::{Message, blocking};

pub const UPOWER: &str = "org.freedesktop.UPower";
pub const UPOWER_PATH: &str = "/org/freedesktop/UPower";
pub const DEVICE: &str = "org.freedesktop.UPower.Device";
const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const PROFILES: &str = "org.freedesktop.UPower.PowerProfiles";
const LOGIN: &str = "org.freedesktop.login1";
const SESSION: &str = "/org/freedesktop/login1/session/_32";
const OTHER_SESSION: &str = "/org/freedesktop/login1/session/_33";
const SEAT: &str = "/org/freedesktop/login1/seat/seat0";
const HELPERS: [&str; 4] = ["backlighthelper", "chargethresholdhelper", "discretegpuhelper", "wakeupsourcehelper"];
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const LOCKER: &str = "org.freedesktop.ScreenSaver";
const ACTIVITIES: &str = "org.kde.ActivityManager";
/// What somebody wants from one of KDE's helpers, and what they want to show the user
type Helped = (String, Vec<u8>, HashMap<String, OwnedValue>, Vec<u8>, HashMap<String, zbus::zvariant::OwnedFd>);
type Notice = (String, u32, String, String, String, Vec<String>, HashMap<String, OwnedValue>, i32);

const TABLET: &str = "org.kde.TabletMode";
const COMPONENT: &str = "/component/org_kde_powerdevil";

pub type Properties = BTreeMap<String, Value<'static>>;
pub type Inhibitor = (String, String, String, String, u32, u32);

pub fn properties<const N: usize>(all: [(&str, Value<'static>); N]) -> Properties { all.into_iter().map(|(k, v)| (k.into(), v)).collect() }

pub fn copy(all: &Properties) -> Properties { all.iter().map(|(k, v)| (k.clone(), v.try_clone().unwrap())).collect() }

/// Everything about the computer
pub struct Facts {
    pub upower: Properties,
    pub devices: BTreeMap<String, Properties>,
    /// Now and at most
    pub keyboard: Option<(i32, i32)>,
    pub can: BTreeMap<String, String>,
    pub virtual_machine: String,
    pub in_front: bool,
    pub inhibitors: Vec<Inhibitor>,
    pub profiles: Option<Properties>,
    pub backlight: Option<(i32, i32)>,
    pub limits: Option<(i32, i32)>,
    pub careful: Option<bool>,
    pub two_graphics: bool,
    pub locked: bool,
    pub activity: String,
    pub tablet: bool,
    pub last: u32,
}

pub fn profile_list(names: &[&str], driver: &str) -> Value<'static> {
    let all: Vec<HashMap<String, Value<'static>>> = names.iter().map(|n| HashMap::from([("Profile".to_owned(), Value::from((*n).to_owned())), ("Driver".to_owned(), Value::from(driver.to_owned()))])).collect();
    Value::from(all)
}

pub fn battery(percent: f64, state: u32) -> Properties {
    properties([
        ("Type", 2u32.into()), ("PowerSupply", true.into()), ("IsPresent", true.into()), ("IsRechargeable", true.into()), ("Percentage", percent.into()), ("State", state.into()),
        ("Energy", (percent / 2.).into()), ("EnergyFull", 50f64.into()), ("EnergyRate", 10f64.into()), ("UpdateTime", 1_000u64.into()), ("BatteryLevel", 1u32.into()),
        ("NativePath", "BAT0".into()), ("Vendor", "SMP".into()), ("Model", "02DL031".into()), ("Technology", 1u32.into()), ("Capacity", 97f64.into()),
        ("Serial", "5042".into()), ("Online", false.into()), ("HasHistory", true.into()), ("TimeToEmpty", 0i64.into()), ("TimeToFull", 0i64.into()),
    ])
}

pub fn path(device: &str) -> String { format!("/org/freedesktop/UPower/devices/{device}") }

impl Facts {
    /// A laptop at the wall socket
    pub fn laptop() -> Self {
        let profiles = properties([
            ("ActiveProfile", "balanced".into()), ("PerformanceInhibited", "".into()), ("PerformanceDegraded", "".into()), ("Profiles", profile_list(&["power-saver", "balanced", "performance"], "platform_profile")),
            ("ActiveProfileHolds", Value::from(Vec::<HashMap<String, Value<'static>>>::new())),
        ]);
        let can = ["CanSuspend", "CanHibernate", "CanHybridSleep", "CanSuspendThenHibernate", "CanPowerOff", "CanReboot"].map(|w| (w.to_owned(), "yes".to_owned()));
        Self {
            upower: properties([("OnBattery", false.into()), ("LidIsPresent", true.into()), ("LidIsClosed", false.into()), ("DaemonVersion", "1.90.9".into())]),
            devices: BTreeMap::from([(path("battery_BAT0"), battery(80., 1)), (DISPLAY.into(), battery(80., 1)), (path("line_power_AC"), properties([("Type", 1u32.into()), ("Online", true.into()), ("PowerSupply", true.into())]))]),
            keyboard: Some((2, 3)), can: can.into(), virtual_machine: String::new(), in_front: true, inhibitors: Vec::new(), profiles: Some(profiles), backlight: Some((900, 1500)), limits: Some((0, 80)),
            careful: None, two_graphics: false, locked: false, activity: "one".into(), tablet: false, last: 0,
        }
    }

    pub fn desktop() -> Self {
        let mut facts = Self::laptop();
        facts.upower.insert("LidIsPresent".into(), false.into());
        facts.devices = BTreeMap::from([(DISPLAY.into(), properties([("Type", 0u32.into()), ("IsPresent", false.into())]))]);
        (facts.keyboard, facts.backlight, facts.limits) = (None, None, None);
        facts
    }

    fn properties(&self, path: &str, interface: &str) -> Option<Properties> {
        let named = |path: &'static str| Value::from(("2".to_owned(), ObjectPath::from_static_str_unchecked(path)));
        Some(match (path, interface) {
            (UPOWER_PATH, UPOWER) => copy(&self.upower),
            (_, DEVICE) => copy(self.devices.get(path)?),
            (_, PROFILES) => copy(self.profiles.as_ref()?),
            (SESSION, "org.freedesktop.login1.Session") => properties([("Seat", named(SEAT)), ("Active", self.in_front.into())]),
            (SEAT, "org.freedesktop.login1.Seat") => properties([("ActiveSession", named(if self.in_front { SESSION } else { OTHER_SESSION }))]),
            ("/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager") => properties([("Virtualization", self.virtual_machine.clone().into())]),
            ("/org/freedesktop/login1", "org.freedesktop.login1.Manager") => properties([("BlockInhibited", "".into())]),
            ("/org/freedesktop/PolicyKit1/Authority", _) => properties([("BackendName", "js".into()), ("BackendVersion", "128".into()), ("BackendFeatures", 1u32.into())]),
            _ => return None,
        })
    }

    fn helper(&mut self, action: &str, arguments: &qt::Map) -> Option<qt::Map> {
        use qt::Value::{Number, Text, Yes};
        let map = |all: &[(&str, qt::Value)]| Some(all.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect());
        match action {
            "backlighthelper.brightness" => map(&[("brightness", Number(self.backlight?.0))]),
            "backlighthelper.brightnessmax" => map(&[("brightnessmax", Number(self.backlight?.1))]),
            "backlighthelper.syspath" => map(&[("syspath", Text("/tmp/there-is-no-lamp".into()))]).filter(|_| self.backlight.is_some()),
            "backlighthelper.setbrightness" => {
                if let Some(Number(value)) = arguments.get("brightness") {
                    self.backlight.as_mut()?.0 = *value;
                }
                map(&[])
            }
            "chargethresholdhelper.getthreshold" => map(&[("chargeStartThreshold", Number(self.limits?.0)), ("chargeStopThreshold", Number(self.limits?.1))]),
            "chargethresholdhelper.getconservationmode" => map(&[("batteryConservationModeEnabled", Yes(self.careful?))]),
            "discretegpuhelper.hasdualgpu" => map(&[("hasdualgpu", Yes(self.two_graphics))]),
            _ => map(&[]),
        }
    }
}

type Log = Arc<Mutex<Vec<String>>>;

pub struct Around {
    facts: Arc<Mutex<Facts>>,
    pub session: Connection,
    pub system: Connection,
    log: Log,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> { of.lock().unwrap_or_else(PoisonError::into_inner) }

fn serve(bus: &Connection, facts: &Arc<Mutex<Facts>>, answer: fn(&Connection, &Message, &Header<'_>, &mut Facts) -> Result<()>) {
    let (messages, bus, facts) = (MessageIterator::from(bus), bus.clone(), facts.clone());
    thread::spawn(move || {
        for message in messages.flatten().filter(|m| m.message_type() == Type::MethodCall) {
            let header = message.header();
            if let Err(e) = answer(&bus, &message, &header, &mut lock(&facts)) {
                _ = bus.reply_error(&header, "org.freedesktop.DBus.Error.UnknownMethod", &format!("{e:#}"));
            }
        }
    });
}

fn read_property(bus: &Connection, message: &Message, header: &Header<'_>, facts: &Facts) -> Result<()> {
    let path = header.path().context("no path")?.as_str();
    if header.member().is_some_and(|m| m == "GetAll") {
        let interface: String = message.body().deserialize()?;
        return Ok(bus.reply(header, &facts.properties(path, &interface).context("no such interface")?)?);
    }
    let (interface, key): (String, String) = message.body().deserialize()?;
    Ok(bus.reply(header, &facts.properties(path, &interface).and_then(|mut p| p.remove(&key)).context("no such property")?)?)
}

fn computer(bus: &Connection, message: &Message, header: &Header<'_>, facts: &mut Facts) -> Result<()> {
    let body = message.body();
    let (interface, member) = (header.interface().map(|i| i.to_string()).unwrap_or_default(), header.member().context("no member")?.to_string());
    let changed = |path: &str, interface: &str, key: &str, value: Value<'static>| bus.emit_signal(None::<&str>, path, PROPERTIES, "PropertiesChanged", &(interface, BTreeMap::from([(key, value)]), Vec::<&str>::new()));
    match (&*interface, &*member) {
        (PROPERTIES, "Get" | "GetAll") => read_property(bus, message, header, facts)?,
        (PROPERTIES, "Set") => {
            let (interface, key, value): (String, String, OwnedValue) = body.deserialize()?;
            let value: String = value.try_into()?;
            facts.profiles.as_mut().context("no profiles")?.insert(key.clone(), value.clone().into());
            bus.reply(header, &())?;
            changed("/org/freedesktop/UPower/PowerProfiles", &interface, &key, value.into())?;
        }
        (UPOWER, "EnumerateDevices") => bus.reply(header, &facts.devices.keys().filter(|p| *p != DISPLAY).map(|p| ObjectPath::try_from(p.clone())).collect::<Result<Vec<_>, _>>()?)?,
        (UPOWER, "GetDisplayDevice") => bus.reply(header, &ObjectPath::try_from(DISPLAY)?)?,
        ("org.freedesktop.UPower.KbdBacklight", _) => {
            let (now, max) = facts.keyboard.context("no light")?;
            match &*member {
                "GetMaxBrightness" => bus.reply(header, &max)?,
                "GetBrightness" => bus.reply(header, &now)?,
                _ => {
                    let new = body.deserialize::<i32>()?.clamp(0, max);
                    facts.keyboard = Some((new, max));
                    bus.reply(header, &())?;
                    light(bus, new, "external")?;
                }
            }
        }
        // KDE's program only listens to signals that it finds here.
        (_, "Introspect") if header.path().is_some_and(|p| p.as_str() == "/org/freedesktop/login1") => {
            let signal = "<signal name=\"PrepareForSleep\"><arg type=\"b\"/></signal>";
            let methods = ["Suspend", "Hibernate", "HybridSleep", "SuspendThenHibernate"].map(|m| format!("<method name=\"{m}\"><arg type=\"b\" direction=\"in\"/></method>")).concat();
            bus.reply(header, &format!("<node><interface name=\"org.freedesktop.login1.Manager\">{signal}{methods}</interface></node>"))?;
        }
        ("org.freedesktop.login1.Manager", "GetSession") => bus.reply(header, &ObjectPath::try_from(SESSION)?)?,
        ("org.freedesktop.login1.Manager", "ListInhibitors") => bus.reply(header, &facts.inhibitors)?,
        ("org.freedesktop.login1.Manager", "Inhibit") => bus.reply(header, &zbus::zvariant::OwnedFd::from(std::os::fd::OwnedFd::from(File::open("/dev/null")?)))?,
        ("org.freedesktop.login1.Manager", can) if can.starts_with("Can") => bus.reply(header, facts.can.get(can).context("no such thing")?)?,
        ("org.freedesktop.login1.Manager", _) => bus.reply(header, &())?,
        (PROFILES, "HoldProfile") => {
            facts.last += 1;
            bus.reply(header, &facts.last)?;
        }
        (PROFILES, "ReleaseProfile") => bus.reply(header, &())?,
        ("org.freedesktop.PolicyKit1.Authority", "CheckAuthorization") => bus.reply(header, &((true, false, HashMap::<&str, &str>::new()),))?,
        ("org.freedesktop.PolicyKit1.Authority", "EnumerateActions") => bus.reply(header, &Vec::<(&str, &str, &str, &str, &str, &str, u32, u32, u32, HashMap<&str, &str>)>::new())?,
        ("org.freedesktop.PolicyKit1.Authority", _) => bus.reply(header, &())?,
        ("org.kde.kf6auth", "performAction") => {
            let (action, _, _, arguments, _): Helped = body.deserialize()?;
            let answer = facts.helper(action.trim_start_matches("org.kde.powerdevil."), &qt::read(&arguments).unwrap_or_default());
            let (error, from) = if answer.is_some() { (0i32, 2u32) } else { (-1, 1) };
            let mut bytes = Vec::new();
            qt::write(&mut bytes, &answer.unwrap_or_default());
            bytes.extend(error.to_be_bytes());
            bytes.extend(from.to_be_bytes());
            qt::write_text(&mut bytes, None);
            let nothing: &[u8] = &[];
            bus.emit_signal(None::<&str>, "/", "org.kde.kf6auth", "remoteSignal", &(0i32, &action, nothing))?;
            bus.emit_signal(None::<&str>, "/", "org.kde.kf6auth", "remoteSignal", &(1i32, &action, &bytes))?;
            bus.reply(header, &bytes)?;
        }
        _ => anyhow::bail!("{interface} {member}"),
    }
    Ok(())
}

fn light(bus: &Connection, now: i32, source: &str) -> zbus::Result<()> {
    let place = "/org/freedesktop/UPower/KbdBacklight";
    bus.emit_signal(None::<&str>, place, "org.freedesktop.UPower.KbdBacklight", "BrightnessChanged", &now)?;
    bus.emit_signal(None::<&str>, place, "org.freedesktop.UPower.KbdBacklight", "BrightnessChangedWithSource", &(now, source))
}

fn desktop(bus: &Connection, message: &Message, header: &Header<'_>, facts: &mut Facts) -> Result<()> {
    let body = message.body();
    let (interface, member) = (header.interface().map(|i| i.to_string()).unwrap_or_default(), header.member().context("no member")?.to_string());
    match (&*interface, &*member) {
        // KDE's program asks one, ours the other.
        ("org.freedesktop.portal.Settings", "ReadAll") => bus.reply(header, &BTreeMap::from([(TABLET, properties([("enabled", facts.tablet.into()), ("available", true.into())]))]))?,
        (PROPERTIES, "GetAll") if body.deserialize::<String>().is_ok_and(|i| i == "org.kde.KWin.TabletModeManager") => bus.reply(header, &properties([("tabletMode", facts.tablet.into()), ("tabletModeAvailable", true.into())]))?,
        (NOTIFICATIONS, "Notify") => {
            let (_, instead, ..): Notice = body.deserialize()?;
            if instead == 0 {
                facts.last += 1;
            }
            bus.reply(header, &if instead == 0 { facts.last } else { instead })?;
        }
        (NOTIFICATIONS, "CloseNotification") => {
            let id: u32 = body.deserialize()?;
            bus.reply(header, &())?;
            bus.emit_signal(None::<&str>, "/org/freedesktop/Notifications", NOTIFICATIONS, "NotificationClosed", &(id, 3u32))?;
        }
        (NOTIFICATIONS, "GetCapabilities") => bus.reply(header, &vec!["body", "body-markup", "actions", "icon-static", "persistence"])?,
        (NOTIFICATIONS, "GetServerInformation") => bus.reply(header, &("Plasma", "KDE", "6.8.4", "1.2"))?,
        (LOCKER, "GetActive") => bus.reply(header, &facts.locked)?,
        (_, "CurrentActivity") => bus.reply(header, &facts.activity)?,
        (_, "ServiceVersion" | "serviceVersion") => bus.reply(header, &"6.8.4")?,
        (_, "ListActivities") => bus.reply(header, &vec!["one", "two"])?,
        (_, "ListActivitiesWithInformation") => bus.reply(header, &vec![("one", "One", "", "", 2i32), ("two", "Two", "", "", 2i32)])?,
        ("org.kde.KGlobalAccel", "getComponent") => bus.reply(header, &ObjectPath::try_from(COMPONENT)?)?,
        ("org.kde.KGlobalAccel", "setShortcutKeys") => {
            let (_, keys, _): (Vec<String>, Vec<(Vec<i32>,)>, u32) = body.deserialize()?;
            bus.reply(header, &keys)?;
        }
        (LOCKER | "org.kde.KGlobalAccel" | "org.kde.osdService" | "org.kde.LogoutPrompt" | "org.mpris.MediaPlayer2.Player", _) => bus.reply(header, &())?,
        _ => anyhow::bail!("{interface} {member}"),
    }
    Ok(())
}

/// What a program only wants to know. The two may ask in different ways.
const QUESTIONS: [&str; 20] = [
    "Get", "GetAll", "Introspect", "Ping", "EnumerateDevices", "GetDisplayDevice", "GetMaxBrightness", "GetBrightness", "GetSession", "ListInhibitors", "GetActive", "CurrentActivity", "GetCapabilities",
    "GetServerInformation", "getComponent", "doRegister", "ServiceVersion", "ListActivitiesWithInformation",
    "ReadAll", "Register",
];

/// One line for people, or nothing if it doesn't matter
fn describe(message: &Message) -> Option<String> {
    let (header, body) = (message.header(), message.body());
    let (interface, member) = (header.interface().map(|i| i.to_string()).unwrap_or_default(), header.member()?.to_string());
    let path = header.path()?.as_str().to_owned();
    let words = body.deserialize::<Structure<'_>>().map(|s| s.to_string()).or_else(|_| body.deserialize::<OwnedValue>().map(|v| v.to_string())).unwrap_or_default();
    if message.message_type() == Type::Signal {
        return Some(format!("signal {path} {interface}.{member} {words}"));
    }
    if message.message_type() != Type::MethodCall || header.destination().is_some_and(|d| d == "org.freedesktop.DBus") {
        return None;
    }
    if QUESTIONS.contains(&&*member) || member.starts_with("Can") || ["PolicyKit", "ConsoleKit"].iter().any(|k| interface.contains(k)) || interface.contains("ActivityManager") {
        return None;
    }
    match &*member {
        "performAction" => {
            let (action, _, _, arguments, _): Helped = body.deserialize().ok()?;
            action.contains(".set").then(|| format!("helper {action} {:?}", qt::read(&arguments)))
        }
        "Notify" => {
            let (name, instead, icon, title, text, buttons, hints, time): Notice = body.deserialize().ok()?;
            let hint = |key: &str| hints.get(key).map(|v| v.to_string()).unwrap_or_default();
            Some(format!("message {name:?} instead of {instead} {icon:?} {title:?} {text:?} {buttons:?} {time} {} {} {}", hint("urgency"), hint("x-kde-appname"), hint("x-kde-eventId")))
        }
        "setShortcutKeys" => {
            let (action, keys, flags): (Vec<String>, Vec<(Vec<i32>,)>, u32) = body.deserialize().ok()?;
            // Those that there are now. The others are what they were at first.
            (flags & 2 != 0).then(|| format!("key {action:?} {:?}", keys.iter().map(|k| k.0[0]).collect::<Vec<_>>()))
        }
        _ => Some(format!("call {} {path} {interface}.{member} {words}", header.destination().map(|d| d.to_string()).unwrap_or_default())),
    }
}

/// Writes down what everybody says who isn't one of us.
fn listen(bus: &Bus, ours: &[&Connection], log: &Log) -> Result<()> {
    let ours: Vec<String> = ours.iter().filter_map(|c| Some(c.unique_name()?.to_string())).collect();
    let (ear, log) = (bus.connect()?, log.clone());
    let messages = MessageIterator::from(&ear);
    blocking::fdo::MonitoringProxy::new(&ear)?.become_monitor(&[], 0)?;
    thread::spawn(move || {
        let _ear = ear;
        for message in messages.flatten() {
            let from = message.header().sender().map(|s| s.to_string()).unwrap_or_default();
            if from != "org.freedesktop.DBus" && !ours.contains(&from) && let Some(line) = describe(&message) {
                lock(&log).push(line);
            }
        }
    });
    Ok(())
}

impl Around {
    /// `driver` is the connection with which the test asks the program.
    pub fn new(world: &World, facts: Facts, driver: &Connection) -> Result<Self> {
        let (session, system) = (world.session.connect()?, world.system.connect()?);
        let (facts, log) = (Arc::new(Mutex::new(facts)), Log::default());
        serve(&system, &facts, computer);
        serve(&session, &facts, desktop);
        let has_profiles = lock(&facts).profiles.is_some();
        for name in [UPOWER, LOGIN, "org.freedesktop.systemd1", "org.freedesktop.PolicyKit1"].into_iter().chain(has_profiles.then_some(PROFILES)) {
            system.request_name(name)?;
        }
        for helper in HELPERS {
            system.request_name(format!("org.kde.powerdevil.{helper}"))?;
        }
        for name in [NOTIFICATIONS, LOCKER, ACTIVITIES, "org.kde.kglobalaccel", "org.kde.plasmashell", "org.kde.KWin", "org.freedesktop.portal.Desktop", "org.kde.LogoutPrompt", "org.mpris.MediaPlayer2.music", "org.mpris.MediaPlayer2.kdeconnect.mpris_1"] {
            session.request_name(name)?;
        }
        listen(&world.session, &[&session, driver], &log)?;
        listen(&world.system, &[&system], &log)?;
        Ok(Self { facts, session, system, log })
    }

    pub fn facts(&self) -> MutexGuard<'_, Facts> { lock(&self.facts) }

    /// Everything since the start, or since the last time somebody cleared it
    pub fn log(&self) -> MutexGuard<'_, Vec<String>> { lock(&self.log) }

    pub fn say(&self, path: &str, interface: &str, member: &str, body: &(impl serde::Serialize + DynamicType)) -> Result<()> { Ok(self.system.emit_signal(None::<&str>, path, interface, member, body)?) }

    fn changed(&self, path: &str, interface: &str, key: &str, value: Value<'static>) -> Result<()> { self.say(path, PROPERTIES, "PropertiesChanged", &(interface, BTreeMap::from([(key, value)]), Vec::<&str>::new())) }

    pub fn upower(&self, key: &str, value: bool) -> Result<()> {
        self.facts().upower.insert(key.into(), value.into());
        self.changed(UPOWER_PATH, UPOWER, key, value.into())
    }

    pub fn device(&self, path: &str, new: Properties) -> Result<()> {
        let is_new = !self.facts().devices.contains_key(path);
        self.facts().devices.entry(path.into()).or_default().extend(copy(&new));
        if is_new {
            return self.say(UPOWER_PATH, UPOWER, "DeviceAdded", &ObjectPath::try_from(path)?);
        }
        self.say(path, PROPERTIES, "PropertiesChanged", &(DEVICE, new, Vec::<&str>::new()))
    }

    pub fn no_device(&self, path: &str) -> Result<()> {
        self.facts().devices.remove(path);
        self.say(UPOWER_PATH, UPOWER, "DeviceRemoved", &ObjectPath::try_from(path)?)
    }

    pub fn light(&self, now: i32) -> Result<()> {
        let mut facts = self.facts();
        facts.keyboard = facts.keyboard.map(|(_, max)| (now, max));
        Ok(light(&self.system, now, "internal")?)
    }

    /// Some computers forget it while they sleep, and nobody says so.
    pub fn forget_light(&self) {
        let mut facts = self.facts();
        facts.keyboard = facts.keyboard.map(|(_, max)| (0, max));
    }

    pub fn profiles(&self, key: &str, value: Value<'static>) -> Result<()> {
        self.facts().profiles.as_mut().context("no profiles")?.insert(key.into(), value.try_clone()?);
        self.changed("/org/freedesktop/UPower/PowerProfiles", PROFILES, key, value)
    }

    pub fn sleeps(&self, sleeps: bool) -> Result<()> { self.say("/org/freedesktop/login1", "org.freedesktop.login1.Manager", "PrepareForSleep", &sleeps) }

    pub fn inhibitors(&self, all: Vec<Inhibitor>) -> Result<()> {
        self.facts().inhibitors = all;
        self.changed("/org/freedesktop/login1", "org.freedesktop.login1.Manager", "BlockInhibited", "something".into())
    }

    pub fn in_front(&self, yes: bool) -> Result<()> {
        self.facts().in_front = yes;
        let value = Value::from(("2".to_owned(), ObjectPath::from_static_str_unchecked(if yes { SESSION } else { OTHER_SESSION })));
        self.changed(SEAT, "org.freedesktop.login1.Seat", "ActiveSession", value)
    }

    fn tell(&self, path: &str, interface: &str, member: &str, body: &(impl serde::Serialize + DynamicType)) -> Result<()> { Ok(self.session.emit_signal(None::<&str>, path, interface, member, body)?) }

    pub fn lock(&self, locked: bool) -> Result<()> {
        self.facts().locked = locked;
        self.tell("/ScreenSaver", LOCKER, "ActiveChanged", &locked)
    }

    pub fn press(&self, key: &str) -> Result<()> { self.tell(COMPONENT, "org.kde.kglobalaccel.Component", "globalShortcutPressed", &("org_kde_powerdevil", key, 0i64)) }

    pub fn activity(&self, id: &str) -> Result<()> {
        self.facts().activity = id.into();
        self.tell("/ActivityManager/Activities", "org.kde.ActivityManager.Activities", "CurrentActivityChanged", &id)
    }

    pub fn tablet(&self, tablet: bool) -> Result<()> {
        self.facts().tablet = tablet;
        self.tell("/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings", "SettingChanged", &(TABLET, "enabled", Value::from(tablet)))?;
        self.tell("/org/kde/KWin", "org.kde.KWin.TabletModeManager", "tabletModeChanged", &tablet)
    }

    /// The user presses this button on the last message.
    pub fn answer(&self, button: &str) -> Result<()> {
        let id = self.facts().last;
        self.tell("/org/freedesktop/Notifications", NOTIFICATIONS, "ActionInvoked", &(id, button))
    }

    pub fn dismiss(&self) -> Result<()> {
        let id = self.facts().last;
        self.tell("/org/freedesktop/Notifications", NOTIFICATIONS, "NotificationClosed", &(id, 2u32))
    }
}
