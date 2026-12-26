// SPDX-FileCopyrightText: 2008-2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2024 Jakob Petsovits <jpetso@petsovits.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What other programs can ask and hear. KDE's programs know these interfaces, so names and numbers are KDE's.
use crate::compositor::Lamp;
use crate::battery::{Energy, Remaining, Supply};
use crate::holds::{Foreign, Listed, What};
use crate::mind::{Do, Mind, Why};
use crate::screens::By;
use crate::senses::{Device, Start};
use crate::settings::{Deed, Sleep};
use crate::steps::{Light, Press};
use anyhow::Result;
use async_channel::Sender;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::mem::take;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, fdo, interface};

pub const POWER: &str = "/org/kde/Solid/PowerManagement";
pub const POLICY: &str = "/org/kde/Solid/PowerManagement/PolicyAgent";
pub const ACTIONS: &str = "/org/kde/Solid/PowerManagement/Actions";
pub const FREEDESKTOP: &str = "/org/freedesktop/PowerManagement";
pub const INHIBIT: &str = "/org/freedesktop/PowerManagement/Inhibit";
pub const SCREENS: &str = "/org/kde/ScreenBrightness";
pub const PROFILES: [&str; 3] = ["org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles", "org.freedesktop.UPower.PowerProfiles"];
/// "Without showing it", in the flags of programs that change the brightness
const SILENT: u32 = 1;

/// Fast, balanced or saving power
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Performance {
    pub configured: String,
    pub now: String,
    pub choices: Vec<String>,
    pub inhibited: String,
    pub degraded: String,
    /// Which one a program wants as long as it runs: its name, the profile and why
    pub holds: Vec<BTreeMap<String, String>>,
}

/// A program that wants the computer awake at a time
#[derive(Clone, Debug)]
pub struct Alarm {
    /// Seconds since 1970
    pub at: u64,
    pub id: u32,
    pub service: String,
    pub path: OwnedObjectPath,
}

#[derive(Debug, Default)]
pub struct Facts {
    pub sleeps: bool,
    pub hibernates: bool,
    pub sleeps_both: bool,
    pub sleeps_later: bool,
    pub lid: bool,
    pub two_graphics: bool,
    pub remaining: Remaining,
    /// Where charging starts and stops, in percent
    pub charge: [i32; 2],
    pub careful_charging: bool,
    pub performance: Performance,
    pub has_performance: bool,
    pub screens_turn_off: bool,
    pub alarms: Vec<Alarm>,
    pub last_alarm: u32,
    /// The numbers of the screens' objects
    pub numbers: BTreeMap<String, u32>,
    /// Who holds a performance profile: the numbers, and the names on the bus
    pub performance_holds: BTreeMap<u32, String>,
}

/// What the main loop has to do
#[derive(Debug)]
pub enum Order {
    Do(Vec<Do>),
    /// Read the settings again.
    Read,
    /// Follow them, even if nothing seems to have changed.
    Load(bool),
    Alarms,
    WakeUp,
    /// Somebody new holds something, so watch whether they leave.
    Owners,

    // From here on, what has happened outside.
    /// How everything is when this program starts, or when UPower does
    Start(Start),
    Plugged(bool),
    Lid(bool),
    Supply(String, Supply),
    NoSupply(String),
    Energy(Energy),
    /// A mouse or the like, and how full it was before if that's known
    Device(Device, Option<i32>),
    /// The light under the keys, the brightest, and whether the keyboard has done it by itself
    Keyboard(i32, i32, bool),
    /// Which key, and whether it's only still down
    Key(String, bool),
    /// Up, down, or on and off, now that it's known how bright it is
    KeyboardPress(Option<Press>, i32),
    Lamp { now: i32, max: i32 },
    /// The screens next to the computer that can be adjusted over their cable
    Monitors(Vec<Lamp>),
    /// A program has ended.
    Gone(String),
    Locked(bool),
    Active(bool),
    Activity(String),
    Foreign(Vec<Foreign>),
    Sleeping(bool),
    Tablet(bool),
    Performance(HashMap<String, OwnedValue>),
    /// This hold of a profile is over.
    Released(u32),
    Charge([Option<i32>; 2]),
    Careful(bool),
    TwoGraphics(bool),
    /// Somebody shows messages now.
    CanTell,
    /// The user has closed the warning, the critical one or the other.
    Closed(bool),
    /// The user has pressed a button on it: do it at once, or don't.
    Answered(bool),
}

pub struct Shared {
    mind: Mutex<Mind>,
    facts: Mutex<Facts>,
    orders: Sender<Order>,
    pub system: Connection,
}

#[derive(Clone)]
pub struct Handle(Arc<Shared>);

impl Handle {
    pub fn new(mind: Mind, facts: Facts, orders: Sender<Order>, system: Connection) -> Self { Self(Arc::new(Shared { mind: Mutex::new(mind), facts: Mutex::new(facts), orders, system })) }

    pub fn mind(&self) -> MutexGuard<'_, Mind> { self.0.mind.lock().unwrap_or_else(PoisonError::into_inner) }

    pub fn facts(&self) -> MutexGuard<'_, Facts> { self.0.facts.lock().unwrap_or_else(PoisonError::into_inner) }

    pub fn order(&self, order: Order) { _ = self.0.orders.try_send(order); }

    /// Change something, and leave what follows from it to the main loop.
    fn think(&self, change: impl FnOnce(&mut Mind, Instant) -> Vec<Do>) {
        let all = change(&mut self.mind(), Instant::now());
        self.order(Order::Do(all));
    }

    fn act(&self, deed: Deed, sleep: Option<Sleep>) {
        self.think(|mind, now| {
            let mut all = Vec::new();
            mind.act(deed, sleep, Why::User, now, &mut all);
            all
        });
    }

    fn hold(&self, what: What, who: &str, why: &str, header: &Header<'_>) -> u32 {
        let id = self.mind().holds.add(what, who, why, header.sender().map(|s| s.as_str()), Instant::now());
        self.order(Order::Owners);
        id
    }

    fn forbids(&self, what: What) -> bool { self.mind().forbids(what) != What::NOTHING }

    /// The main screen, for programs that only know about one
    pub fn first(&self) -> Option<(String, Light)> { self.mind().screens.all().first().map(|d| (d.id.clone(), d.light)) }

    fn light(&self) -> Light { self.first().map(|(_, l)| l).unwrap_or_default() }

    fn keyboard(&self) -> Light { self.mind().keyboard().unwrap_or_default() }

    /// What of this can change
    pub fn supported(&self) -> BTreeSet<&'static str> { CHANGING.into_iter().filter(|a| self.supports(a)).collect() }

    fn supports(&self, action: &str) -> bool {
        let screens = !self.mind().screens.all().is_empty();
        match action {
            "BrightnessControl" | "DimDisplay" => screens,
            "ScreenBrightnessControl" => {
                let mind = self.mind();
                !mind.supplies.0.is_empty() && mind.screens.all().iter().any(|d| d.built_in)
            }
            "KeyboardBrightnessControl" => self.mind().keyboard().is_some(),
            "DPMSControl" => self.facts().screens_turn_off,
            "PowerProfile" => self.facts().has_performance,
            "HandleButtonEvents" | "SuspendSession" | "RunScript" => true,
            _ => false,
        }
    }
}

fn sender(header: &Header<'_>) -> String { header.sender().map(|s| s.to_string()).unwrap_or_default() }

fn wrong(why: &str) -> fdo::Error { fdo::Error::InvalidArgs(why.into()) }

pub struct Power(pub Handle);

#[interface(name = "org.kde.Solid.PowerManagement")]
impl Power {
    #[zbus(name = "refreshStatus")]
    fn refresh_status(&self) {
        self.0.order(Order::Read);
        self.0.order(Order::Load(true));
    }

    #[zbus(name = "reparseConfiguration")]
    fn reparse_configuration(&self) { self.0.order(Order::Read); }

    /// It only says when the computer wakes up.
    #[zbus(name = "backendCapabilities")]
    fn backend_capabilities(&self) -> u32 { 1 }

    #[zbus(name = "loadProfile")]
    fn load_profile(&self, again: bool) { self.0.order(Order::Load(again)); }

    #[zbus(name = "currentProfile")]
    fn current_profile(&self) -> &'static str { self.0.mind().source().name() }

    #[zbus(name = "batteryRemainingTime")]
    fn battery_remaining_time(&self) -> u64 { self.0.facts().remaining.exact }

    #[zbus(name = "smoothedBatteryRemainingTime")]
    fn smoothed_battery_remaining_time(&self) -> u64 { self.0.facts().remaining.smooth }

    #[zbus(name = "isLidClosed")]
    fn is_lid_closed(&self) -> bool { self.0.mind().lid_closed }

    #[zbus(name = "isLidPresent")]
    fn is_lid_present(&self) -> bool { self.0.facts().lid }

    #[zbus(name = "isActionSupported")]
    fn is_action_supported(&self, action: &str) -> bool { self.0.supports(action) }

    #[zbus(name = "hasDualGpu")]
    fn has_dual_gpu(&self) -> bool { self.0.facts().two_graphics }

    #[zbus(name = "isBatteryConservationModeEnabled")]
    fn is_battery_conservation_mode_enabled(&self) -> bool { self.0.facts().careful_charging }

    #[zbus(name = "chargeStartThreshold")]
    fn charge_start_threshold(&self) -> i32 { self.0.facts().charge[0] }

    #[zbus(name = "chargeStopThreshold")]
    fn charge_stop_threshold(&self) -> i32 { self.0.facts().charge[1] }

    #[zbus(name = "scheduleWakeup")]
    fn schedule_wakeup(&self, service: String, path: OwnedObjectPath, timestamp: u64) -> fdo::Result<u32> {
        if timestamp < SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() {
            return Err(wrong("You can not schedule wakeup in past"));
        }
        let mut facts = self.0.facts();
        facts.last_alarm = facts.last_alarm.wrapping_add(1);
        let id = facts.last_alarm;
        facts.alarms.push(Alarm { at: timestamp, id, service, path });
        facts.alarms.sort_by_key(|a| (a.at, a.id));
        self.0.order(Order::Alarms);
        Ok(id)
    }

    #[zbus(name = "wakeup")]
    fn wakeup(&self) { self.0.order(Order::WakeUp); }

    #[zbus(name = "clearWakeup")]
    fn clear_wakeup(&self, cookie: i32) -> fdo::Result<()> {
        let mut facts = self.0.facts();
        let before = facts.alarms.len();
        facts.alarms.retain(|a| i64::from(a.id) != i64::from(cookie));
        if before > 0 && facts.alarms.len() == before {
            return Err(wrong("Can not clear the invalid wakeup"));
        }
        self.0.order(Order::Alarms);
        Ok(())
    }

    #[zbus(signal, name = "profileChanged")]
    pub async fn profile_changed(emitter: &SignalEmitter<'_>, profile: &str) -> zbus::Result<()>;
    #[zbus(signal, name = "configurationReloaded")]
    pub async fn configuration_reloaded(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal, name = "batteryRemainingTimeChanged")]
    pub async fn battery_remaining_time_changed(emitter: &SignalEmitter<'_>, time: u64) -> zbus::Result<()>;
    #[zbus(signal, name = "smoothedBatteryRemainingTimeChanged")]
    pub async fn smoothed_battery_remaining_time_changed(emitter: &SignalEmitter<'_>, time: u64) -> zbus::Result<()>;
    #[zbus(signal, name = "lidClosedChanged")]
    pub async fn lid_closed_changed(emitter: &SignalEmitter<'_>, closed: bool) -> zbus::Result<()>;
    #[zbus(signal, name = "batteryConservationModeChanged")]
    pub async fn battery_conservation_mode_changed(emitter: &SignalEmitter<'_>, enabled: bool) -> zbus::Result<()>;
    #[zbus(signal, name = "chargeStartThresholdChanged")]
    pub async fn charge_start_threshold_changed(emitter: &SignalEmitter<'_>, percent: i32) -> zbus::Result<()>;
    #[zbus(signal, name = "chargeStopThresholdChanged")]
    pub async fn charge_stop_threshold_changed(emitter: &SignalEmitter<'_>, percent: i32) -> zbus::Result<()>;
    #[zbus(signal, name = "supportedActionsChanged")]
    pub async fn supported_actions_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

pub struct Policy(pub Handle);

#[interface(name = "org.kde.Solid.PowerManagement.PolicyAgent")]
impl Policy {
    #[zbus(property(emits_changed_signal = "invalidates"))]
    pub fn requested_inhibitions(&self) -> Vec<Listed> { self.0.mind().holds.list(false) }

    #[zbus(property(emits_changed_signal = "invalidates"))]
    pub fn active_inhibitions(&self) -> Vec<Listed> { self.0.mind().holds.list(true) }

    fn add_inhibition(&self, types: u32, app_name: &str, reason: &str, #[zbus(header)] header: Header<'_>) -> u32 { self.0.hold(What(types), app_name, reason, &header) }

    fn release_inhibition(&self, cookie: u32) { self.0.think(|mind, _| mind.release(cookie)); }

    fn has_inhibition(&self, types: u32) -> bool { self.0.forbids(What(types)) }

    fn set_inhibition_allowed(&self, who: &str, why: &str, allowed: bool) {
        let mut mind = self.0.mind();
        let Some(news) = mind.holds.allow(who, why, allowed) else { return };
        let refused = mind.holds.refused();
        let all = mind.change_holds(|_| news);
        drop(mind);
        if let Err(e) = crate::settings::write_refused(&mut saphirre_kde::config::Config::open(crate::settings::FILE), &refused) {
            eprintln!("Can't remember who may keep the computer awake: {e:#}");
        }
        self.0.order(Order::Do(all));
    }

    /// Who and why, for older programs
    fn list_inhibitions(&self) -> Vec<Vec<String>> { self.0.mind().holds.list(true).into_iter().map(|(_, who, why, ..)| vec![who, why]).collect() }

    #[zbus(signal)]
    pub async fn inhibitions_changed(emitter: &SignalEmitter<'_>, added: Vec<Vec<String>>, removed: Vec<String>) -> zbus::Result<()>;
}

pub struct Freedesktop(pub Handle);

#[interface(name = "org.freedesktop.PowerManagement")]
impl Freedesktop {
    fn suspend(&self) { self.0.act(Deed::Sleep, None); }
    fn hibernate(&self) { self.0.act(Deed::Hibernate, None); }
    fn can_suspend(&self) -> bool { self.0.facts().sleeps }
    fn can_hibernate(&self) -> bool { self.0.facts().hibernates }
    fn can_hybrid_suspend(&self) -> bool { self.0.facts().sleeps_both }
    fn can_suspend_then_hibernate(&self) -> bool { self.0.facts().sleeps_later }
    fn get_power_save_status(&self) -> bool { !self.0.mind().plugged }

    // These four never change, but KDE's interface has them.
    #[zbus(signal)]
    async fn can_suspend_changed(emitter: &SignalEmitter<'_>, can_suspend: bool) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn can_hibernate_changed(emitter: &SignalEmitter<'_>, can_hibernate: bool) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn can_hybrid_suspend_changed(emitter: &SignalEmitter<'_>, can_hybrid_suspend: bool) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn can_suspend_then_hibernate_changed(emitter: &SignalEmitter<'_>, can_suspend_then_hibernate: bool) -> zbus::Result<()>;
    #[zbus(signal)]
    pub async fn power_save_status_changed(emitter: &SignalEmitter<'_>, save_power: bool) -> zbus::Result<()>;
}

pub struct Inhibit(pub Handle);

#[interface(name = "org.freedesktop.PowerManagement.Inhibit")]
impl Inhibit {
    fn inhibit(&self, application: &str, reason: &str, #[zbus(header)] header: Header<'_>) -> u32 { self.0.hold(What::SLEEP, application, reason, &header) }
    #[zbus(name = "UnInhibit")]
    fn uninhibit(&self, cookie: u32) { self.0.think(|mind, _| mind.release(cookie)); }
    fn has_inhibit(&self) -> bool { self.0.forbids(What::SLEEP) }

    #[zbus(signal)]
    pub async fn has_inhibit_changed(emitter: &SignalEmitter<'_>, has_inhibit: bool) -> zbus::Result<()>;
}

/// The main screen only, for older programs
pub struct Brightness(pub Handle);

impl Brightness {
    fn set(&self, value: i32, show: bool) {
        self.0.think(|mind, _| {
            let ids: Vec<_> = mind.screens.all().iter().map(|d| d.id.clone()).collect();
            ids.iter().filter_map(|id| mind.screens.set(id, value, &By::default(), show)).map(Do::Screens).collect()
        });
    }
}

#[interface(name = "org.kde.Solid.PowerManagement.Actions.BrightnessControl")]
impl Brightness {
    #[zbus(name = "setBrightness")]
    fn set_brightness(&self, value: i32) { self.set(value, true); }
    #[zbus(name = "setBrightnessSilent")]
    fn set_brightness_silent(&self, value: i32) { self.set(value, false); }
    #[zbus(name = "brightness")]
    fn brightness(&self) -> i32 { self.0.light().now }
    #[zbus(name = "brightnessMax")]
    fn brightness_max(&self) -> i32 { self.0.light().max }
    #[zbus(name = "brightnessMin")]
    fn brightness_min(&self) -> i32 { self.0.light().min }
    #[zbus(name = "knownSafeBrightnessMin")]
    fn known_safe_brightness_min(&self) -> i32 { self.0.light().min }
    #[zbus(name = "brightnessSteps")]
    fn brightness_steps(&self) -> i32 { self.0.first().map_or(1, |(_, l)| l.steps) }

    #[zbus(signal, name = "brightnessChanged")]
    pub async fn brightness_changed(emitter: &SignalEmitter<'_>, value: i32) -> zbus::Result<()>;
    #[zbus(signal, name = "brightnessMaxChanged")]
    pub async fn brightness_max_changed(emitter: &SignalEmitter<'_>, value: i32) -> zbus::Result<()>;
    #[zbus(signal, name = "brightnessMinChanged")]
    pub async fn brightness_min_changed(emitter: &SignalEmitter<'_>, value: i32) -> zbus::Result<()>;
}

pub struct Keyboard(pub Handle);

impl Keyboard {
    fn set(&self, value: i32) {
        self.0.think(|mind, _| {
            let mut all = Vec::new();
            mind.set_keyboard(value, &mut all);
            all
        });
    }
}

#[interface(name = "org.kde.Solid.PowerManagement.Actions.KeyboardBrightnessControl")]
impl Keyboard {
    #[zbus(name = "setKeyboardBrightness")]
    async fn set_keyboard_brightness(&self, value: i32, #[zbus(connection)] bus: &Connection) {
        self.set(value);
        let light = self.0.keyboard();
        crate::world::show_keyboard(bus, light).await;
    }
    #[zbus(name = "setKeyboardBrightnessSilent")]
    fn set_keyboard_brightness_silent(&self, value: i32) { self.set(value); }
    #[zbus(name = "keyboardBrightness")]
    fn keyboard_brightness(&self) -> i32 { self.0.keyboard().now }
    #[zbus(name = "keyboardBrightnessMax")]
    fn keyboard_brightness_max(&self) -> i32 { self.0.keyboard().max }
    #[zbus(name = "keyboardBrightnessSteps")]
    fn keyboard_brightness_steps(&self) -> i32 { self.0.keyboard().steps }

    #[zbus(signal, name = "keyboardBrightnessChanged")]
    pub async fn keyboard_brightness_changed(emitter: &SignalEmitter<'_>, value: i32) -> zbus::Result<()>;
    #[zbus(signal, name = "keyboardBrightnessMaxChanged")]
    pub async fn keyboard_brightness_max_changed(emitter: &SignalEmitter<'_>, value: i32) -> zbus::Result<()>;
}

pub struct Buttons(pub Handle);

#[interface(name = "org.kde.Solid.PowerManagement.Actions.HandleButtonEvents")]
impl Buttons {
    #[zbus(name = "lidAction")]
    fn lid_action(&self) -> i32 { self.0.mind().lid_deed() as i32 }
    #[zbus(name = "triggersLidAction")]
    fn triggers_lid_action(&self) -> bool { self.0.mind().lid_matters() }
    #[zbus(signal, name = "triggersLidActionChanged")]
    pub async fn triggers_lid_action_changed(emitter: &SignalEmitter<'_>, matters: bool) -> zbus::Result<()>;
}

pub struct Suspend(pub Handle);

#[interface(name = "org.kde.Solid.PowerManagement.Actions.SuspendSession")]
impl Suspend {
    #[zbus(name = "suspendToRam")]
    fn suspend_to_ram(&self) { self.0.act(Deed::Sleep, Some(Sleep::Memory)); }
    #[zbus(name = "suspendToDisk")]
    fn suspend_to_disk(&self) { self.0.act(Deed::Hibernate, None); }
    #[zbus(name = "suspendHybrid")]
    fn suspend_hybrid(&self) { self.0.act(Deed::Sleep, Some(Sleep::Both)); }
    #[zbus(signal, name = "aboutToSuspend")]
    pub async fn about_to_suspend(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal, name = "resumingFromSuspend")]
    pub async fn resuming_from_suspend(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

pub struct Profiles(pub Handle);

type Hold = HashMap<String, Value<'static>>;

pub fn as_values(holds: &[BTreeMap<String, String>]) -> Vec<Hold> { holds.iter().map(|h| h.iter().map(|(k, v)| (k.clone(), Value::from(v.clone()))).collect()).collect() }

#[interface(name = "org.kde.Solid.PowerManagement.Actions.PowerProfile")]
impl Profiles {
    #[zbus(name = "configuredProfile")]
    fn configured_profile(&self) -> String { self.0.facts().performance.configured.clone() }
    #[zbus(name = "currentProfile")]
    fn current_profile(&self) -> String { self.0.facts().performance.now.clone() }
    #[zbus(name = "profileChoices")]
    fn profile_choices(&self) -> Vec<String> { self.0.facts().performance.choices.clone() }
    #[zbus(name = "performanceInhibitedReason")]
    fn performance_inhibited_reason(&self) -> String { self.0.facts().performance.inhibited.clone() }
    #[zbus(name = "performanceDegradedReason")]
    fn performance_degraded_reason(&self) -> String { self.0.facts().performance.degraded.clone() }
    #[zbus(name = "profileHolds")]
    fn profile_holds(&self) -> Vec<Hold> { as_values(&self.0.facts().performance.holds) }

    #[zbus(name = "setProfile")]
    async fn set_profile(&self, profile: &str) -> fdo::Result<()> { Ok(crate::world::set_performance(&self.0.0.system, profile).await?) }

    #[zbus(name = "holdProfile")]
    async fn hold_profile(&self, profile: &str, reason: &str, application_id: &str, #[zbus(header)] header: Header<'_>) -> fdo::Result<u32> {
        if !self.0.facts().performance.choices.iter().any(|c| c == profile) {
            return Err(wrong(&format!("{profile} is not a valid profile")));
        }
        let id = saphirre_kde::service::ask(&self.0.0.system, PROFILES, "HoldProfile", &(profile, reason, application_id)).await?.body().deserialize()?;
        self.0.facts().performance_holds.insert(id, sender(&header));
        self.0.order(Order::Owners);
        Ok(id)
    }

    #[zbus(name = "releaseProfile")]
    async fn release_profile(&self, cookie: u32) -> fdo::Result<()> {
        saphirre_kde::service::ask(&self.0.0.system, PROFILES, "ReleaseProfile", &cookie).await?;
        self.0.facts().performance_holds.remove(&cookie);
        Ok(())
    }

    #[zbus(signal, name = "configuredProfileChanged")]
    pub async fn configured_profile_changed(emitter: &SignalEmitter<'_>, profile: &str) -> zbus::Result<()>;
    #[zbus(signal, name = "currentProfileChanged")]
    pub async fn current_profile_changed(emitter: &SignalEmitter<'_>, profile: &str) -> zbus::Result<()>;
    #[zbus(signal, name = "profileChoicesChanged")]
    pub async fn profile_choices_changed(emitter: &SignalEmitter<'_>, choices: &[String]) -> zbus::Result<()>;
    #[zbus(signal, name = "performanceInhibitedReasonChanged")]
    pub async fn performance_inhibited_reason_changed(emitter: &SignalEmitter<'_>, reason: &str) -> zbus::Result<()>;
    #[zbus(signal, name = "performanceDegradedReasonChanged")]
    pub async fn performance_degraded_reason_changed(emitter: &SignalEmitter<'_>, reason: &str) -> zbus::Result<()>;
    #[zbus(signal, name = "profileHoldsChanged")]
    pub async fn profile_holds_changed(emitter: &SignalEmitter<'_>, holds: Vec<Hold>) -> zbus::Result<()>;
}

pub struct All(pub Handle);

impl All {
    fn change(&self, by_part: f64, flags: u32, context: &str, header: &Header<'_>) {
        let by = (sender(header), context.to_owned());
        self.0.think(|mind, _| mind.screens.change(by_part, &by, flags & SILENT == 0).into_iter().map(Do::Screens).collect());
    }

    fn step(&self, action: u32, flags: u32, context: &str, header: &Header<'_>) {
        let Some(press) = Press::new(action) else { return };
        let by = (sender(header), context.to_owned());
        self.0.think(|mind, _| mind.screens.press(press, &by, flags & SILENT == 0).into_iter().map(Do::Screens).collect());
    }
}

#[interface(name = "org.kde.ScreenBrightness")]
impl All {
    #[zbus(property(emits_changed_signal = "invalidates"), name = "DisplaysDBusNames")]
    pub fn displays_dbus_names(&self) -> Vec<String> {
        let mind = self.0.mind();
        let facts = self.0.facts();
        mind.screens.all().iter().filter_map(|d| Some(format!("display{}", facts.numbers.get(&d.id)?))).collect()
    }

    fn adjust_brightness_ratio(&self, delta: f64, flags: u32, #[zbus(header)] header: Header<'_>) { self.change(delta, flags, "", &header); }
    fn adjust_brightness_ratio_with_context(&self, delta: f64, flags: u32, context: &str, #[zbus(header)] header: Header<'_>) { self.change(delta, flags, context, &header); }
    fn adjust_brightness_step(&self, action: u32, flags: u32, #[zbus(header)] header: Header<'_>) { self.step(action, flags, "", &header); }
    fn adjust_brightness_step_with_context(&self, action: u32, flags: u32, context: &str, #[zbus(header)] header: Header<'_>) { self.step(action, flags, context, &header); }

    #[zbus(signal)]
    pub async fn display_added(emitter: &SignalEmitter<'_>, name: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    pub async fn display_removed(emitter: &SignalEmitter<'_>, name: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    pub async fn brightness_changed(emitter: &SignalEmitter<'_>, name: &str, brightness: i32, client: &str, context: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn brightness_range_changed(emitter: &SignalEmitter<'_>, name: &str, max_brightness: i32, brightness: i32) -> zbus::Result<()>;
}

/// One screen
pub struct Display {
    pub handle: Handle,
    pub id: String,
}

impl Display {
    fn set(&self, value: i32, flags: u32, context: &str, header: &Header<'_>) {
        let by = (sender(header), context.to_owned());
        self.handle.think(|mind, _| mind.screens.set(&self.id, value, &by, flags & SILENT == 0).map(Do::Screens).into_iter().collect());
    }

    fn light(&self) -> Light { self.handle.mind().screens.find(&self.id).map(|d| d.light).unwrap_or_default() }
}

#[interface(name = "org.kde.ScreenBrightness.Display")]
impl Display {
    #[zbus(property)]
    fn label(&self) -> String { self.handle.mind().screens.find(&self.id).map(|d| d.label.clone()).unwrap_or_default() }
    #[zbus(property)]
    fn is_internal(&self) -> bool { self.handle.mind().screens.find(&self.id).is_some_and(|d| d.built_in) }
    #[zbus(property)]
    fn max_brightness(&self) -> i32 { self.light().max }
    #[zbus(property)]
    pub fn brightness(&self) -> i32 { self.light().now }

    #[zbus(name = "SetBrightness")]
    fn change_brightness(&self, brightness: i32, flags: u32, #[zbus(header)] header: Header<'_>) { self.set(brightness, flags, "", &header); }
    fn set_brightness_with_context(&self, brightness: i32, flags: u32, context: &str, #[zbus(header)] header: Header<'_>) { self.set(brightness, flags, context, &header); }
}

/// What the computer can do depends on its screens, its keyboard and other programs.
const CHANGING: [&str; 5] = ["BrightnessControl", "DimDisplay", "KeyboardBrightnessControl", "PowerProfile", "ScreenBrightnessControl"];

/// The object for something that the computer can do now, or can't do any more
pub async fn change(bus: &Connection, handle: &Handle, action: &str, there: bool) -> Result<()> {
    let (objects, path, handle) = (bus.object_server(), format!("{ACTIONS}/{action}"), handle.clone());
    match (action, there) {
        ("BrightnessControl", true) => _ = objects.at(path, Brightness(handle)).await?,
        ("BrightnessControl", false) => _ = objects.remove::<Brightness, _>(path).await?,
        ("KeyboardBrightnessControl", true) => _ = objects.at(path, Keyboard(handle)).await?,
        ("KeyboardBrightnessControl", false) => _ = objects.remove::<Keyboard, _>(path).await?,
        ("PowerProfile", true) => _ = objects.at(path, Profiles(handle)).await?,
        ("PowerProfile", false) => _ = objects.remove::<Profiles, _>(path).await?,
        _ => {}
    }
    Ok(())
}

/// Everything that is always there
pub async fn offer(bus: &Connection, handle: &Handle) -> Result<()> {
    let objects = bus.object_server();
    objects.at(POWER, Power(handle.clone())).await?;
    objects.at(POLICY, Policy(handle.clone())).await?;
    // KDE's program has both in both places, so somebody may rely on it.
    for path in [FREEDESKTOP, INHIBIT] {
        objects.at(path, Freedesktop(handle.clone())).await?;
        objects.at(path, Inhibit(handle.clone())).await?;
    }
    objects.at(format!("{ACTIONS}/HandleButtonEvents"), Buttons(handle.clone())).await?;
    objects.at(format!("{ACTIONS}/SuspendSession"), Suspend(handle.clone())).await?;
    objects.at(SCREENS, All(handle.clone())).await?;
    Ok(())
}

impl Performance {
    /// The one after the current one, for the key
    pub fn next(&self) -> Option<&String> {
        let now = self.choices.iter().position(|c| *c == self.now)?;
        self.choices.get((now + 1) % self.choices.len())
    }
}

/// What the profile service says about itself
pub fn learn_performance(performance: &mut Performance, changes: &HashMap<String, OwnedValue>) {
    let text = |key: &str| changes.get(key).and_then(|v| <&str>::try_from(v).ok()).map(str::to_owned);
    let list = |key: &str| -> Option<Vec<HashMap<String, OwnedValue>>> { changes.get(key)?.try_clone().ok()?.try_into().ok() };
    let words = |all: HashMap<String, OwnedValue>| -> BTreeMap<String, String> { all.into_iter().filter_map(|(k, v)| Some((k, <&str>::try_from(&v).ok()?.to_owned()))).collect() };
    performance.now = text("ActiveProfile").unwrap_or(take(&mut performance.now));
    performance.inhibited = text("PerformanceInhibited").unwrap_or(take(&mut performance.inhibited));
    performance.degraded = text("PerformanceDegraded").unwrap_or(take(&mut performance.degraded));
    if let Some(all) = list("Profiles") {
        let all: Vec<_> = all.into_iter().map(words).collect();
        // Without anything to adjust, it has a profile that does nothing.
        let real = all.first().is_some_and(|p| p.get("Driver").is_none_or(|d| d != "placeholder"));
        performance.choices = all.iter().filter(|_| real).filter_map(|p| p.get("Profile").cloned()).collect();
    }
    if let Some(all) = list("ActiveProfileHolds") {
        performance.holds = all.into_iter().map(words).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_profile() {
        let choices = |now: &str| Performance { now: now.into(), choices: ["slow", "fast"].map(String::from).into(), ..Performance::default() };
        assert_eq!((choices("slow").next().unwrap(), choices("fast").next().unwrap()), (&"fast".to_owned(), &"slow".to_owned()));
        // Its list may come later than the profile itself.
        assert_eq!((choices("other").next(), Performance::default().next()), (None, None));
    }
}
