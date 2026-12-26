// SPDX-FileCopyrightText: 2008-2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2010 Alejandro Fiestas <alex@eyeos.org>
// SPDX-FileCopyrightText: 2015 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What happens around this program: batteries, the lid, keys, the lock. All of it goes to the main loop.
use crate::battery::{Energy, Supply};
use crate::bus::{Order, PROFILES};
use crate::holds::Foreign;
use crate::world::{self, KEYBOARD, LOCKER, LOGIND, PROPERTIES, Properties, complain};
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use futures_lite::{Stream, StreamExt, future, stream};
use rustix::event::{PollFd, PollFlags, poll};
use saphirre_kde::keys;
use saphirre_kde::qt::{Map, Value as Simple};
use saphirre_kde::service::{self, Place};
use saphirre_kde::text::Texts;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use zbus::fdo::DBusProxy;
use zbus::message::Type;
use zbus::names::BusName;
use zbus::zvariant::{OwnedFd, OwnedObjectPath, OwnedValue};
use zbus::{Connection, MatchRule, Message, MessageStream};

const UPOWER: Place = ["org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower"];
const DEVICE: &str = "org.freedesktop.UPower.Device";
const TABLET: Place = ["org.kde.KWin", "/org/kde/KWin", "org.kde.KWin.TabletModeManager"];
const ACTIVITIES: Place = ["org.kde.ActivityManager", "/ActivityManager/Activities", "org.kde.ActivityManager.Activities"];
const SESSION: &str = "org.freedesktop.login1.Session";
const SEAT: &str = "org.freedesktop.login1.Seat";
/// What logind would do by itself.
const OURS: &str = "handle-power-key:handle-suspend-key:handle-hibernate-key:handle-lid-switch";
/// The program's name for the keys, as KDE's settings know it
pub const COMPONENT: &str = "org_kde_powerdevil";

const POWER_KEY: i32 = 0x0100_00b7;
const SHIFT: i32 = 0x0200_0000;
/// Identifier, name in KDE's texts (and what it is for translators), and keys in Qt's numbers
type Key = (&'static str, &'static str, &'static str, &'static [i32]);
const MENU: &str = "@action:inmenu Global shortcut";
const LONG: &str = "@action:inmenu Global shortcut, used for long presses of the power button";
const KEYS: [Key; 11] = [
    ("Sleep", MENU, "Suspend", &[0x0102_0004]),
    ("Hibernate", MENU, "Hibernate", &[0x0100_0108]),
    ("PowerDown", LONG, "Power Down", &[0x0100_010b]),
    ("Increase Screen Brightness", MENU, "Increase Screen Brightness", &[0x0100_00b2]),
    ("Increase Screen Brightness Small", MENU, "Increase Screen Brightness by 1%", &[0x0100_00b2 | SHIFT]),
    ("Decrease Screen Brightness", MENU, "Decrease Screen Brightness", &[0x0100_00b3]),
    ("Decrease Screen Brightness Small", MENU, "Decrease Screen Brightness by 1%", &[0x0100_00b3 | SHIFT]),
    ("Increase Keyboard Brightness", MENU, "Increase Keyboard Brightness", &[0x0100_00b5]),
    ("Decrease Keyboard Brightness", MENU, "Decrease Keyboard Brightness", &[0x0100_00b6]),
    ("Toggle Keyboard Backlight", MENU, "Toggle Keyboard Backlight", &[0x0100_00b4]),
    ("powerProfile", "", "Switch Power Profile", &[0x0100_00fe, 0x1000_0042]),
];

type Orders = Sender<Order>;

/// Runs next to everything else. If it can't, the rest goes on without it.
pub fn follow(bus: &Connection, what: &'static str, work: impl Future<Output = Result<()>> + Send + 'static) {
    bus.executor().spawn(async move { _ = complain(what, work.await) }, what).detach();
}

/// Runs `work` for a service of the system, and once more whenever somebody else gets its name: after a crash or an
/// update, it doesn't know us any more, and nobody has told us what has changed. Without the service, this waits for it.
pub async fn with_service<F: Future<Output = Result<()>>>(system: Connection, service: &'static str, mut work: impl FnMut() -> F) -> Result<()> {
    let bus = DBusProxy::new(&system).await?;
    let mut owners = bus.receive_name_owner_changed_with_args(&[(0, service)]).await?;
    loop {
        // If that fails, `work` says what is missing.
        _ = bus.start_service_by_name(service.try_into()?, 0).await;
        let now = bus.get_name_owner(service.try_into()?).await.ok();
        let new = async {
            while let Some(change) = owners.next().await {
                let new = change.args()?.new_owner().as_ref().map(ToString::to_string);
                // Those from before `now` come late.
                if new.is_none() && now.is_some() || new.is_some() && new != now.as_ref().map(ToString::to_string) {
                    return anyhow::Ok(());
                }
            }
            future::pending().await
        };
        let work = async {
            complain(service, work().await);
            future::pending().await
        };
        future::or(new, work).await?;
    }
}

async fn signals(bus: &Connection, service: &str, path: Option<&str>, interface: &str, member: Option<&str>) -> Result<MessageStream> {
    let mut rule = MatchRule::builder().msg_type(Type::Signal).sender(service.to_owned())?.interface(interface.to_owned())?;
    if let Some(path) = path {
        rule = rule.path(path.to_owned())?;
    }
    if let Some(member) = member {
        rule = rule.member(member.to_owned())?;
    }
    Ok(MessageStream::for_match_rule(rule.build(), bus, Some(256)).await?)
}

/// The interface, and what has changed there
fn changes(signal: &Message) -> Option<(String, Properties)> {
    let (interface, changed, _): (String, Properties, Vec<String>) = signal.body().deserialize().ok()?;
    Some((interface, changed))
}

fn yes(all: &Properties, key: &str) -> Option<bool> { all.get(key)?.downcast_ref().ok() }

// Batteries

/// One of UPower's
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub kind: u32,
    pub maker: String,
    pub name: String,
    /// Nobody knows if it's below 0.
    pub percent: i32,
    pub state: u32,
    pub rechargeable: bool,
    /// The computer runs on it.
    pub supply: bool,
    pub present: bool,
    pub bluetooth: bool,
    pub energy: Energy,
}

pub const CHARGING: u32 = 1;
const DISCHARGING: u32 = 2;
const FULL: u32 = 4;
const CORD: u32 = 1;
const BLUETOOTH: u32 = 28;

impl Device {
    fn read(all: &Properties) -> Self {
        let number = |key: &str| all.get(key).and_then(|v| v.downcast_ref::<u32>().ok()).unwrap_or_default();
        let real = |key: &str| all.get(key).and_then(|v| v.downcast_ref::<f64>().ok()).unwrap_or_default();
        let text = |key: &str| all.get(key).and_then(|v| v.downcast_ref::<String>().ok()).unwrap_or_default();
        let is = |key: &str| yes(all, key).unwrap_or_default();
        let state = number("State");
        // Some drivers give the rate a sign, some don't.
        let rate = match state {
            CHARGING => real("EnergyRate").abs(),
            DISCHARGING => -real("EnergyRate").abs(),
            _ => 0.,
        };
        let known = all.get("BatteryLevel").and_then(|v| v.downcast_ref::<u32>().ok()) != Some(0);
        let measured = all.get("UpdateTime").and_then(|v| v.downcast_ref().ok()).unwrap_or_default();
        Self {
            kind: number("Type"), maker: text("Vendor"), name: text("Model"), percent: if known { real("Percentage").round() as i32 } else { -1 }, state,
            rechargeable: is("IsRechargeable"), supply: is("PowerSupply"), present: is("IsPresent"), bluetooth: text("NativePath").starts_with("/org/bluez/"),
            energy: Energy { now: real("Energy"), full: real("EnergyFull"), rate, measured },
        }
    }

    fn is_battery(&self) -> bool { matches!(self.kind, 2 | 3 | 5..=8 | 10 | 12..=14 | 17..=19 | 26 | BLUETOOTH) || self.kind == 0 && self.bluetooth }

    /// Mice, headphones and so on
    fn is_low(&self, before: i32, low: i32) -> bool { self.percent <= low && before > low && self.present && self.percent > 0 && !matches!(self.state, CHARGING | FULL) }

    pub fn is_bluetooth(&self) -> bool { self.kind == BLUETOOTH || self.kind == 0 && self.bluetooth }
}

/// What there is when the program starts
#[derive(Debug, Default)]
pub struct Start {
    pub plugged: bool,
    pub lid: bool,
    pub lid_closed: bool,
    pub supplies: BTreeMap<String, Supply>,
    pub energy: Option<Energy>,
}

#[derive(Default)]
struct Batteries {
    all: HashMap<String, Properties>,
    /// UPower adds up the batteries here.
    sum: Option<String>,
}

impl Batteries {
    async fn add(&mut self, system: &Connection, path: &str) -> Result<Device> {
        let all = world::properties(system, [UPOWER[0], path, DEVICE]).await?;
        let device = Device::read(&all);
        self.all.insert(path.into(), all);
        Ok(device)
    }

    fn is_sum(&self, path: &str) -> bool { self.sum.as_deref() == Some(path) }

    fn energy(&self) -> Option<Energy> { self.all.get(self.sum.as_deref()?).map(Device::read).filter(|d| d.present).map(|d| d.energy) }
}

/// Some laptops have room for a second battery. Without one, UPower still has a device for it.
fn supply(device: &Device) -> Option<Supply> { (device.is_battery() && device.supply && device.present).then_some(Supply { percent: device.percent, full: device.state == FULL }) }

/// How full mice, headphones and so on were, so that nobody hears twice about the same. Nothing before the first start
type Known = Arc<Mutex<Option<HashMap<String, i32>>>>;

/// The cord, the lid and all batteries
pub async fn power(system: Connection, orders: Orders) -> Result<()> {
    let known = Known::default();
    with_service(system.clone(), UPOWER[0], || watch_power(system.clone(), orders.clone(), known.clone())).await
}

async fn watch_power(system: Connection, orders: Orders, known: Known) -> Result<()> {
    let all = || known.lock().unwrap_or_else(PoisonError::into_inner);
    let (first, mut batteries, mut events) = match start_power(&system).await {
        Ok(started) => started,
        Err(e) => {
            // A computer without UPower has a cord and no lid. If it was there before, what it said last is a better guess.
            if all().is_none() {
                *all() = Some(HashMap::new());
                orders.send(Order::Start(Start { plugged: true, ..Start::default() })).await?;
            }
            return Err(e.context("Nothing is known about batteries"));
        }
    };
    let tell = async |path: &str, device: Device| -> Result<()> {
        let before = all().get_or_insert_default().insert(path.to_owned(), device.percent);
        if before.is_none_or(|b| device.percent < b) {
            orders.send(Order::Device(device, before)).await?;
        }
        Ok(())
    };
    orders.send(Order::Start(first)).await?;
    for (path, device) in batteries.all.iter().map(|(p, d)| (p, Device::read(d))).filter(|(_, d)| d.is_battery() && !d.supply) {
        tell(path, device).await?;
    }
    while let Some(signal) = events.next().await {
        let signal = signal?;
        let header = signal.header();
        let member = header.member().map(|m| m.to_string()).unwrap_or_default();
        if member != "PropertiesChanged" {
            let Ok(path) = signal.body().deserialize::<OwnedObjectPath>() else { continue };
            if member == "DeviceRemoved" {
                batteries.all.remove(path.as_str());
                all().get_or_insert_default().remove(path.as_str());
                orders.send(Order::NoSupply(path.to_string())).await?;
            } else if let Some(device) = complain("Can't read a battery", batteries.add(&system, &path).await) {
                match supply(&device) {
                    Some(supply) => orders.send(Order::Supply(path.to_string(), supply)).await?,
                    None if device.is_battery() && !device.supply => tell(&path, device).await?,
                    None => {}
                }
            }
            continue;
        }
        let (Some((interface, changed)), Some(path)) = (changes(&signal), header.path()) else { continue };
        if interface == UPOWER[2] {
            // First where the power comes from: closing the lid may do something else then.
            if let Some(on_battery) = yes(&changed, "OnBattery") {
                orders.send(Order::Plugged(!on_battery)).await?;
            }
            if let Some(closed) = yes(&changed, "LidIsClosed") {
                orders.send(Order::Lid(closed)).await?;
            }
        } else if let Some(all) = batteries.all.get_mut(path.as_str()) {
            let before = Device::read(all);
            all.extend(changed);
            let now = Device::read(all);
            if batteries.is_sum(path) {
                if let Some(energy) = batteries.energy() {
                    orders.send(Order::Energy(energy)).await?;
                }
            } else if let Some(new) = supply(&now) {
                if supply(&before) != Some(new) {
                    orders.send(Order::Supply(path.to_string(), new)).await?;
                }
            } else if supply(&before).is_some() {
                orders.send(Order::NoSupply(path.to_string())).await?;
            } else if now.is_battery() && !now.supply {
                tell(path, now).await?;
            }
        }
    }
    Ok(())
}

async fn start_power(system: &Connection) -> Result<(Start, Batteries, impl Stream<Item = zbus::Result<Message>> + Unpin + use<>)> {
    let changed = signals(system, UPOWER[0], None, PROPERTIES, Some("PropertiesChanged")).await?;
    let events = stream::or(changed, signals(system, UPOWER[0], Some(UPOWER[1]), UPOWER[2], None).await?);
    let all = world::properties(system, UPOWER).await?;
    let is = |key| yes(&all, key).unwrap_or_default();
    let mut batteries = Batteries::default();
    let mut start = Start { plugged: !is("OnBattery"), lid: is("LidIsPresent"), lid_closed: is("LidIsClosed"), ..Start::default() };
    let paths: Vec<OwnedObjectPath> = service::ask(system, UPOWER, "EnumerateDevices", &()).await?.body().deserialize()?;
    for path in paths {
        if let Some(device) = complain("Can't read a battery", batteries.add(system, &path).await).filter(|d| d.kind != CORD) {
            start.supplies.extend(supply(&device).map(|s| (path.to_string(), s)));
        }
    }
    let sum: OwnedObjectPath = service::ask(system, UPOWER, "GetDisplayDevice", &()).await?.body().deserialize()?;
    if batteries.add(system, &sum).await.is_ok() {
        batteries.sum = Some(sum.to_string());
    }
    start.energy = batteries.energy();
    Ok((start, batteries, events))
}

/// Whether to tell the user that a mouse or the like runs out
pub fn is_worth_telling(device: &Device, before: Option<i32>, low: i32) -> bool { device.is_low(before.unwrap_or(i32::MAX), low) }

/// The light under the keys
pub async fn keyboard(system: Connection, orders: Orders) -> Result<()> { with_service(system.clone(), KEYBOARD[0], || watch_keyboard(system.clone(), orders.clone())).await }

async fn watch_keyboard(system: Connection, orders: Orders) -> Result<()> {
    let mut changes = signals(&system, KEYBOARD[0], Some(KEYBOARD[1]), KEYBOARD[2], Some("BrightnessChangedWithSource")).await?;
    // Most computers have none.
    let Ok(reply) = service::ask(&system, KEYBOARD, "GetMaxBrightness", &()).await else { return Ok(()) };
    let max: i32 = reply.body().deserialize()?;
    if max <= 0 {
        return Ok(());
    }
    orders.send(Order::Keyboard(keyboard_now(&system).await?, max, false)).await?;
    while let Some(signal) = changes.next().await {
        if let Ok((now, source)) = signal?.body().deserialize::<(i32, String)>() {
            orders.send(Order::Keyboard(now, max, source == "internal")).await?;
        }
    }
    Ok(())
}

pub async fn keyboard_now(system: &Connection) -> Result<i32> { Ok(service::ask(system, KEYBOARD, "GetBrightness", &()).await?.body().deserialize()?) }

// The session

async fn foreign(system: &Connection) -> Result<Vec<Foreign>> { Ok(service::ask(system, LOGIND, "ListInhibitors", &()).await?.body().deserialize()?) }

async fn named_path(system: &Connection, path: &str, interface: &str, name: &str) -> Result<String> {
    let value: OwnedValue = service::ask(system, [LOGIND[0], path, PROPERTIES], "Get", &(interface, name)).await?.body().deserialize()?;
    let (_, path): (String, OwnedObjectPath) = value.try_into()?;
    Ok(path.to_string())
}

/// Sleeping and waking up, and who else doesn't want the computer to sleep
pub async fn login(system: Connection, orders: Orders) -> Result<()> { with_service(system.clone(), LOGIND[0], || watch_login(system.clone(), orders.clone())).await }

async fn watch_login(system: Connection, orders: Orders) -> Result<()> {
    let sleeps = signals(&system, LOGIND[0], Some(LOGIND[1]), LOGIND[2], Some("PrepareForSleep")).await?;
    let changed = signals(&system, LOGIND[0], Some(LOGIND[1]), PROPERTIES, Some("PropertiesChanged")).await?;
    let ours = service::ask(&system, LOGIND, "Inhibit", &(OURS, "PowerDevil", "KDE handles power events", "block")).await?;
    // As long as this is open
    let _ours: OwnedFd = ours.body().deserialize()?;
    orders.send(Order::Foreign(foreign(&system).await?)).await?;
    let mut events = stream::or(sleeps, changed);
    while let Some(signal) = events.next().await {
        let signal = signal?;
        if let Ok(sleeps) = signal.body().deserialize::<bool>() {
            orders.send(Order::Sleeping(sleeps)).await?;
        } else if let Some(list) = complain("Can't read who keeps the computer awake", foreign(&system).await) {
            orders.send(Order::Foreign(list)).await?;
        }
    }
    Ok(())
}

/// Whether this session is the one on the screen
pub async fn seat(system: Connection, orders: Orders) -> Result<()> {
    let was_active = Arc::new(AtomicBool::new(true));
    with_service(system.clone(), LOGIND[0], || watch_seat(system.clone(), orders.clone(), was_active.clone())).await
}

async fn watch_seat(system: Connection, orders: Orders, was_active: Arc<AtomicBool>) -> Result<()> {
    let session: OwnedObjectPath = service::ask(&system, LOGIND, "GetSession", &"auto").await?.body().deserialize()?;
    let seat = named_path(&system, &session, SESSION, "Seat").await?;
    if seat == "/" {
        return Ok(());
    }
    let mut changed = signals(&system, LOGIND[0], Some(&seat), PROPERTIES, Some("PropertiesChanged")).await?;
    loop {
        let is_active = named_path(&system, &seat, SEAT, "ActiveSession").await? == session.as_str();
        if was_active.swap(is_active, Ordering::Relaxed) != is_active {
            orders.send(Order::Active(is_active)).await?;
        }
        if changed.next().await.is_none() {
            return Ok(());
        }
    }
}

pub async fn lock(session: Connection, orders: Orders) -> Result<()> {
    let mut changed = signals(&session, LOCKER[0], Some(LOCKER[1]), LOCKER[2], Some("ActiveChanged")).await?;
    if is_locked(&session).await {
        orders.send(Order::Locked(true)).await?;
    }
    while let Some(signal) = changed.next().await {
        if let Ok(locked) = signal?.body().deserialize() {
            orders.send(Order::Locked(locked)).await?;
        }
    }
    Ok(())
}

pub async fn is_locked(session: &Connection) -> bool { service::ask(session, LOCKER, "GetActive", &()).await.is_ok_and(|r| r.body().deserialize().unwrap_or_default()) }

pub async fn activity(session: Connection, orders: Orders) -> Result<()> {
    let mut changed = signals(&session, ACTIVITIES[0], Some(ACTIVITIES[1]), ACTIVITIES[2], Some("CurrentActivityChanged")).await?;
    if let Ok(reply) = service::ask(&session, ACTIVITIES, "CurrentActivity", &()).await {
        orders.send(Order::Activity(reply.body().deserialize()?)).await?;
    }
    while let Some(signal) = changed.next().await {
        if let Ok(id) = signal?.body().deserialize() {
            orders.send(Order::Activity(id)).await?;
        }
    }
    Ok(())
}

pub async fn is_tablet(session: &Connection) -> bool { world::properties(session, TABLET).await.is_ok_and(|all| yes(&all, "tabletMode").unwrap_or_default()) }

/// Folded, or without its keyboard
pub async fn tablet(session: Connection, orders: Orders) -> Result<()> {
    let mut changed = signals(&session, TABLET[0], Some(TABLET[1]), TABLET[2], Some("tabletModeChanged")).await?;
    while let Some(signal) = changed.next().await {
        if let Ok(tablet) = signal?.body().deserialize() {
            orders.send(Order::Tablet(tablet)).await?;
        }
    }
    Ok(())
}

/// After it, there's somebody who shows messages.
pub async fn messages(session: Connection, orders: Orders) -> Result<()> {
    let bus = DBusProxy::new(&session).await?;
    let mut comes = bus.receive_name_owner_changed_with_args(&[(0, saphirre_kde::notify::PLACE[0])]).await?;
    if !world::is_there(&session, saphirre_kde::notify::PLACE[0]).await {
        let late = async {
            async_io::Timer::after(std::time::Duration::from_secs(30)).await;
            None
        };
        future::or(comes.next(), late).await;
    }
    orders.send(Order::CanTell).await?;
    Ok(())
}

/// Somebody who holds something. Their program may crash.
pub async fn owner(bus: Connection, name: String, orders: Orders) -> Result<()> {
    let proxy = DBusProxy::new(&bus).await?;
    let mut ends = proxy.receive_name_owner_changed_with_args(&[(0, &name), (2, "")]).await?;
    if proxy.name_has_owner(BusName::try_from(&*name)?).await? {
        ends.next().await;
    }
    orders.send(Order::Gone(name)).await?;
    Ok(())
}

// Fast or saving power

/// Some computers get a service for this later, others never.
pub async fn performance(system: Connection, orders: Orders) -> Result<()> { with_service(system.clone(), PROFILES[0], || watch_performance(system.clone(), orders.clone())).await }

async fn watch_performance(system: Connection, orders: Orders) -> Result<()> {
    if !world::is_there(&system, PROFILES[0]).await {
        return Ok(());
    }
    let changed = signals(&system, PROFILES[0], Some(PROFILES[1]), PROPERTIES, Some("PropertiesChanged")).await?;
    let released = signals(&system, PROFILES[0], Some(PROFILES[1]), PROFILES[2], Some("ProfileReleased")).await?;
    orders.send(Order::Performance(world::properties(&system, PROFILES).await?)).await?;
    let mut events = stream::or(changed, released);
    while let Some(signal) = events.next().await {
        let signal = signal?;
        if let Ok(id) = signal.body().deserialize() {
            orders.send(Order::Released(id)).await?;
        } else if let Some((_, changed)) = changes(&signal) {
            orders.send(Order::Performance(changed)).await?;
        }
    }
    Ok(())
}

// Keys

/// Which keys do something depends on this.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    pub tablet: bool,
    pub actions: BTreeSet<&'static str>,
}

/// On a tablet, the power button only turns off the screen.
fn wanted_keys(wanted: &Wanted) -> BTreeMap<&'static str, Key> {
    let button: &[i32] = &[POWER_KEY];
    let [off, screen]: [&[i32]; 2] = if wanted.tablet { [&[], button] } else { [button, &[]] };
    let button = [("PowerOff", MENU, "Power Off", off), ("Turn Off Screen", MENU, "Turn Off Screen", screen)];
    let does_something = |id: &str| match id {
        "powerProfile" => wanted.actions.contains("PowerProfile"),
        id => !id.contains("Keyboard") || wanted.actions.contains("KeyboardBrightnessControl"),
    };
    KEYS.into_iter().chain(button).filter(|(id, ..)| does_something(id)).map(|key| (key.0, key)).collect()
}

async fn register(bus: &Connection, texts: &Texts, before: &BTreeMap<&str, Key>, now: &BTreeMap<&str, Key>) -> Result<()> {
    let action = |(id, context, text, _): Key| [COMPONENT.into(), id.into(), texts.get("Name for powerdevil shortcuts category", "Power Management"), texts.get(context, text)];
    for (_, key) in now.iter().filter(|(id, key)| before.get(*id) != Some(key)) {
        keys::register(bus, &action(*key), key.3, true).await?;
    }
    for (_, key) in before.iter().filter(|(id, _)| !now.contains_key(*id)) {
        keys::give_up(bus, &action(*key)).await?;
    }
    Ok(())
}

pub async fn keys(session: Connection, orders: Orders, wanted: Receiver<Wanted>) -> Result<()> {
    let texts = Texts::load("powerdevil");
    let mut pressed = Box::pin(keys::pressed(&session, COMPONENT).await?);
    let mut forgotten = Box::pin(keys::forgotten(&session).await?);
    let mut now = BTreeMap::new();
    enum Next {
        Key(Option<(String, bool)>),
        Others(Option<Wanted>),
        /// All of them again
        Again(Option<()>),
    }
    loop {
        let again = future::or(async { Next::Others(wanted.recv().await.ok()) }, async { Next::Again(forgotten.next().await) });
        match future::or(async { Next::Key(pressed.next().await) }, again).await {
            Next::Key(Some((key, held))) => orders.send(Order::Key(key, held)).await?,
            Next::Others(Some(wanted)) => {
                let before = std::mem::replace(&mut now, wanted_keys(&wanted));
                complain("Can't register the keys", register(&session, &texts, &before, &now).await);
            }
            Next::Again(Some(())) => _ = complain("Can't register the keys", register(&session, &texts, &BTreeMap::new(), &now).await),
            Next::Key(None) | Next::Others(None) | Next::Again(None) => return Ok(()),
        }
    }
}

// The lamp of the built-in screen

fn brightness(lamp: &Path) -> Option<i32> { fs::read_to_string(lamp.join("brightness")).ok()?.trim().parse().ok() }

/// Linux says when the lamp has changed, but only to those who wait for it.
fn watch_lamp(lamp: &Path) -> Result<Receiver<()>> {
    let file = File::open(lamp.join("actual_brightness"))?;
    let (sender, changed) = async_channel::bounded(1);
    thread::spawn(move || {
        loop {
            // Only what has been read can change.
            let read = rustix::io::pread(&file, &mut [0u8; 32], 0);
            if read.is_err() || poll(&mut [PollFd::new(&file, PollFlags::PRI)], None).is_err() || sender.is_closed() {
                return;
            }
            _ = sender.try_send(());
        }
    });
    Ok(changed)
}

/// Adjusts the lamp, and tells how bright it is if somebody else has changed it.
pub async fn lamp(system: Connection, orders: Orders, wanted: Receiver<i32>) -> Result<()> {
    let nothing = Map::new();
    let ask = async |action: &'static str| -> Result<Simple> { world::helper(&system, "backlighthelper", action, &nothing).await?.remove(action).context("No answer") };
    // A desktop computer has none.
    let (Ok(Simple::Number(mut now)), Ok(Simple::Number(max)), Ok(Simple::Text(place))) = (ask("brightness").await, ask("brightnessmax").await, ask("syspath").await) else { return Ok(()) };
    orders.send(Order::Lamp { now, max }).await?;
    let place = PathBuf::from(place);
    let changed = watch_lamp(&place).unwrap_or_else(|_| async_channel::bounded(1).1);
    loop {
        let new = async { wanted.recv().await.map(Some) };
        let other = async {
            match changed.recv().await {
                Ok(()) => Ok(None),
                Err(_) => future::pending().await,
            }
        };
        if let Some(mut value) = future::or(new, other).await? {
            // Only the last one counts.
            while let Ok(newer) = wanted.try_recv() {
                value = newer;
            }
            let arguments = Map::from([("brightness".into(), Simple::Number(value))]);
            if complain("Can't adjust the screen", world::helper(&system, "backlighthelper", "setbrightness", &arguments).await).is_some() {
                now = value;
                continue;
            }
        }
        let Some(is) = brightness(&place).filter(|b| *b != now) else { continue };
        now = is;
        orders.send(Order::Lamp { now, max }).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    fn device(all: &[(&str, Value<'_>)]) -> Device { Device::read(&all.iter().map(|(k, v)| ((*k).to_owned(), v.try_to_owned().unwrap())).collect()) }

    #[test]
    fn batteries() {
        let laptop = device(&[("Type", 2u32.into()), ("PowerSupply", true.into()), ("Percentage", 79.6.into()), ("State", 2u32.into()), ("EnergyRate", 8.5.into()), ("IsPresent", true.into())]);
        assert_eq!((supply(&laptop), laptop.energy.rate), (Some(Supply { percent: 80, full: false }), -8.5));
        assert_eq!(supply(&Device { present: false, ..laptop }), None, "there is only room for one");
        let mouse = device(&[("Type", 5u32.into()), ("Percentage", 9.0.into()), ("State", 2u32.into()), ("IsPresent", true.into())]);
        assert_eq!((supply(&mouse), mouse.is_battery()), (None, true));
        assert!(is_worth_telling(&mouse, None, 10) && is_worth_telling(&mouse, Some(11), 10));
        assert!(!is_worth_telling(&mouse, Some(10), 10) && !is_worth_telling(&mouse, None, 8));
        assert!(!is_worth_telling(&Device { state: CHARGING, ..mouse.clone() }, None, 10) && !is_worth_telling(&Device { percent: 0, ..mouse }, None, 10));
        assert_eq!(device(&[("BatteryLevel", 0u32.into()), ("Percentage", 50.0.into())]).percent, -1);
        assert!(!device(&[("Type", 1u32.into())]).is_battery());
        let unknown = device(&[("NativePath", "/org/bluez/hci0/dev_1".into())]);
        assert!(unknown.is_battery() && unknown.is_bluetooth());
    }
}
