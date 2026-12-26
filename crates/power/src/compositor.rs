// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2022 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2024 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the compositor knows and does: whether the user is there, which screens there are, how bright they are, and turning them off.
use crate::edid;
use anyhow::{Context, Result};
use async_io::Async;
use saphirre_kde::base64;
use std::collections::{BTreeMap, HashMap};
use std::io::ErrorKind;
use std::mem::take;
use std::os::fd::OwnedFd;
use std::time::Duration;
use wayland_client::backend::{ObjectId, WaylandError};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output::WlOutput, wl_registry, wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop, event_created_child};

/// From the files that belong to our compositor: the published crate is years behind, and wouldn't see a single screen.
macro_rules! protocol {
    ($name:ident $file:literal $($from:ident)*) => {
        #[allow(clippy::all, clippy::pedantic, dead_code, unused_imports, missing_docs)]
        mod $name {
            use wayland_client;
            use wayland_client::protocol::*;
            $(use super::$from::*;)*
            pub mod __interfaces {
                use wayland_client::protocol::__interfaces::*;
                $(use super::super::$from::__interfaces::*;)*
                wayland_scanner::generate_interfaces!($file);
            }
            use self::__interfaces::*;
            wayland_scanner::generate_client_code!($file);
        }
    };
}
protocol!(idle "/usr/share/wayland-protocols/staging/ext-idle-notify/ext-idle-notify-v1.xml");
protocol!(dpms "/usr/share/plasma-wayland-protocols/dpms.xml");
protocol!(device "/usr/share/plasma-wayland-protocols/kde-output-device-v2.xml");
protocol!(management "/usr/share/plasma-wayland-protocols/kde-output-management-v2.xml" device);
protocol!(lamp "/usr/share/plasma-wayland-protocols/kde-external-brightness-v1.xml");

use device::kde_output_device_mode_v2::{self, KdeOutputDeviceModeV2};
use device::kde_output_device_registry_v2::{self, KdeOutputDeviceRegistryV2};
use device::kde_output_device_v2::{self, KdeOutputDeviceV2};
use dpms::org_kde_kwin_dpms::{self, OrgKdeKwinDpms};
use dpms::org_kde_kwin_dpms_manager::OrgKdeKwinDpmsManager;
use idle::ext_idle_notification_v1::{self, ExtIdleNotificationV1};
use idle::ext_idle_notifier_v1::ExtIdleNotifierV1;
use lamp::kde_external_brightness_device_v1::{self, KdeExternalBrightnessDeviceV1};
use lamp::kde_external_brightness_v1::KdeExternalBrightnessV1;
use management::kde_output_configuration_v2::{self, KdeOutputConfigurationV2};
use management::kde_output_management_v2::KdeOutputManagementV2;

/// Brightness and dimming go up to this.
pub const FULL: u32 = 10_000;
const CAN_ADJUST: u32 = 0x80;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Nobody has touched anything for this long.
    Away(Duration),
    Back,
    /// A screen has come, gone or changed.
    Screens,
    /// The change of brightness is done, or it's not possible.
    Adjusted,
    /// The compositor wants this lamp to be this bright.
    Lamp(String, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    On,
    Off,
    Toggle,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    /// Of the socket, such as `eDP-1`
    pub name: String,
    pub maker: Option<String>,
    pub model: Option<String>,
    pub enabled: bool,
    pub adjustable: bool,
    pub brightness: u32,
    pub dimming: u32,
    /// The first is the main one.
    pub priority: u32,
}

impl Screen {
    pub fn built_in(&self) -> bool { ["lvds", "idp", "edp", "lcd", "dsi"].iter().any(|k| self.name.get(..k.len()).is_some_and(|n| n.eq_ignore_ascii_case(k))) }

    /// One that stands next to the computer. Virtual ones don't count.
    pub fn external(&self) -> bool { !self.built_in() && (self.name.starts_with("DP") || ["VGA", "DVI", "HDMI", "TV", "DisplayPort"].iter().any(|k| self.name.contains(k))) }
}

/// The light behind a screen, which this program can adjust and the compositor can't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lamp {
    pub id: String,
    pub built_in: bool,
    pub edid: Option<Vec<u8>>,
    pub max: i32,
    pub now: i32,
    /// Over the cable to the screen
    pub ddc: bool,
}

struct Power {
    output: WlOutput,
    dpms: OrgKdeKwinDpms,
    supported: bool,
    on: bool,
}

struct State {
    events: Vec<Event>,
    dpms: Option<OrgKdeKwinDpmsManager>,
    /// By the number that the compositor gave them
    power: BTreeMap<u32, Power>,
    /// What's announced, and what has been said until the last `done`
    screens: HashMap<ObjectId, (KdeOutputDeviceV2, Screen, Option<Screen>)>,
    /// Exists while the user is away.
    back: Option<ExtIdleNotificationV1>,
}

impl State {
    fn add_output(&mut self, registry: &WlRegistry, name: u32, queue: &QueueHandle<Self>) {
        if let Some(manager) = &self.dpms {
            let output = registry.bind(name, 1, queue, ());
            let dpms = manager.get(&output, queue, name);
            self.power.insert(name, Power { output, dpms, supported: false, on: true });
        }
    }
}

pub struct Compositor {
    connection: Connection,
    socket: Async<OwnedFd>,
    queue: EventQueue<State>,
    state: State,
    seat: WlSeat,
    idle: ExtIdleNotifierV1,
    times: BTreeMap<Duration, ExtIdleNotificationV1>,
    management: Option<KdeOutputManagementV2>,
    lamps: Option<KdeExternalBrightnessV1>,
    lamp: BTreeMap<String, (Lamp, KdeExternalBrightnessDeviceV1)>,
}

impl Compositor {
    pub fn connect() -> Result<Self> {
        let connection = Connection::connect_to_env().context("no compositor")?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let handle = queue.handle();
        let seat = globals.bind(&handle, 1..=1, ())?;
        let idle = globals.bind(&handle, 1..=1, ())?;
        let mut state = State { events: Vec::new(), dpms: globals.bind(&handle, 1..=1, ()).ok(), power: BTreeMap::new(), screens: HashMap::new(), back: None };
        globals.contents().with_list(|all| {
            for global in all.iter().filter(|g| g.interface == WlOutput::interface().name) {
                state.add_output(globals.registry(), global.name, &handle);
            }
        });
        let _: Option<KdeOutputDeviceRegistryV2> = globals.bind(&handle, 21..=26, ()).ok();
        let (management, lamps) = (globals.bind(&handle, 11..=12, ()).ok(), globals.bind(&handle, 1..=3, ()).ok());
        // The screens come with the first answer, and what they're like with the second.
        for _ in 0..2 {
            queue.roundtrip(&mut state)?;
        }
        state.events.clear();
        let socket = Async::new_nonblocking(connection.backend().poll_fd().try_clone_to_owned()?)?;
        Ok(Self { connection, socket, queue, state, seat, idle, times: BTreeMap::new(), management, lamps, lamp: BTreeMap::new() })
    }

    /// Waits for something to happen.
    pub async fn next(&mut self) -> Result<Vec<Event>> {
        loop {
            self.queue.dispatch_pending(&mut self.state)?;
            if !self.state.events.is_empty() {
                return Ok(take(&mut self.state.events));
            }
            self.flush()?;
            let Some(read) = self.queue.prepare_read() else { continue };
            self.socket.readable().await?;
            match read.read() {
                Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
                other => _ = other?,
            }
        }
    }

    /// Everything else here only takes effect with this.
    pub fn flush(&self) -> Result<()> {
        match self.connection.flush() {
            Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => Ok(()),
            other => Ok(other?),
        }
    }

    /// Says when the user has been away for each of these times. Those that were there already go on counting.
    pub fn watch(&mut self, times: impl IntoIterator<Item = Duration>) {
        let mut old = take(&mut self.times);
        for time in times {
            let new = || self.idle.get_idle_notification(time.as_millis().try_into().unwrap_or(u32::MAX), &self.seat, &self.queue.handle(), Some(time));
            let watch = old.remove(&time).unwrap_or_else(new);
            self.times.entry(time).or_insert(watch);
        }
        old.values().for_each(ExtIdleNotificationV1::destroy);
    }

    /// Says when the user does something again, even if nobody watches the time any more.
    pub fn await_back(&mut self) {
        if self.state.back.is_none() {
            self.state.back = Some(self.idle.get_idle_notification(0, &self.seat, &self.queue.handle(), None));
        }
    }

    /// Enabled or not, the main one first
    pub fn screens(&self) -> Vec<&Screen> {
        let mut all: Vec<_> = self.state.screens.values().filter_map(|(.., s)| s.as_ref()).collect();
        all.sort_by_key(|s| s.priority);
        all
    }

    pub fn can_turn_off(&self) -> bool { self.state.dpms.is_some() }

    pub fn turn(&self, turn: Turn) {
        use org_kde_kwin_dpms::Mode;
        for power in self.state.power.values() {
            let mode = match turn {
                Turn::Toggle if !power.supported => continue,
                Turn::Toggle if power.on => Mode::Off,
                Turn::Toggle | Turn::On => Mode::On,
                Turn::Off => Mode::Off,
            };
            power.dpms.set(mode.into());
        }
    }

    /// Name, brightness and dimming. `Adjusted` comes when it's done. Without a screen, nothing happens and nothing comes.
    pub fn adjust(&self, screens: &[(String, u32, u32)]) -> bool {
        let Some(management) = &self.management else { return false };
        let find = |name: &str| self.state.screens.values().find(|(.., s)| s.as_ref().is_some_and(|s| s.name == name)).map(|(d, ..)| d);
        let known: Vec<_> = screens.iter().filter_map(|(name, brightness, dimming)| Some((find(name)?, *brightness, *dimming))).collect();
        if known.is_empty() {
            return false;
        }
        let change = management.create_configuration(&self.queue.handle(), ());
        for (device, brightness, dimming) in known {
            change.set_brightness(device, brightness.min(FULL));
            change.set_dimming(device, dimming.min(FULL));
        }
        change.apply();
        true
    }

    /// The compositor adjusts these through this program.
    pub fn set_lamps(&mut self, lamps: Vec<Lamp>) {
        let Some(manager) = &self.lamps else { return };
        let mut old = take(&mut self.lamp);
        for lamp in lamps {
            // Another screen on the same socket is another lamp.
            let same = old.remove(&lamp.id).filter(|(o, d)| {
                let same = (o.built_in, &o.edid, o.ddc) == (lamp.built_in, &lamp.edid, lamp.ddc);
                if !same {
                    d.destroy();
                }
                same
            });
            let (before, device) = same.map_or_else(|| (None, manager.create_brightness_control(&self.queue.handle(), lamp.id.clone())), |(o, d)| (Some(o), d));
            if before.as_ref() != Some(&lamp) {
                if before.is_none() {
                    device.set_internal(lamp.built_in.into());
                    if let Some(data) = &lamp.edid {
                        device.set_edid(base64::encode(data));
                    }
                }
                device.set_max_brightness(lamp.max.max(0) as u32);
                if device.version() >= 2 {
                    device.set_observed_brightness(lamp.now.max(0) as u32);
                }
                if before.is_none() && device.version() >= 3 {
                    device.set_uses_ddc_ci(lamp.ddc.into());
                }
                device.commit();
            }
            self.lamp.insert(lamp.id.clone(), (lamp, device));
        }
        old.values().for_each(|(_, d)| d.destroy());
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(state: &mut Self, registry: &WlRegistry, event: wl_registry::Event, _: &GlobalListContents, _: &Connection, queue: &QueueHandle<Self>) {
        match event {
            wl_registry::Event::Global { name, interface, .. } if interface == WlOutput::interface().name => state.add_output(registry, name, queue),
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(power) = state.power.remove(&name) {
                    power.dpms.release();
                    drop(power.output);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<OrgKdeKwinDpms, u32> for State {
    fn event(state: &mut Self, _: &OrgKdeKwinDpms, event: org_kde_kwin_dpms::Event, name: &u32, _: &Connection, _: &QueueHandle<Self>) {
        let Some(power) = state.power.get_mut(name) else { return };
        match event {
            org_kde_kwin_dpms::Event::Supported { supported } => power.supported = supported != 0,
            org_kde_kwin_dpms::Event::Mode { mode } => power.on = mode == u32::from(org_kde_kwin_dpms::Mode::On),
            _ => {}
        }
    }
}

/// The one without a time only waits for the user to come back.
impl Dispatch<ExtIdleNotificationV1, Option<Duration>> for State {
    fn event(state: &mut Self, watch: &ExtIdleNotificationV1, event: ext_idle_notification_v1::Event, time: &Option<Duration>, _: &Connection, _: &QueueHandle<Self>) {
        match (event, time) {
            (ext_idle_notification_v1::Event::Idled, Some(time)) => state.events.push(Event::Away(*time)),
            (ext_idle_notification_v1::Event::Resumed, None) => {
                watch.destroy();
                state.back = None;
                state.events.push(Event::Back);
            }
            _ => {}
        }
    }
}

impl Dispatch<KdeOutputDeviceRegistryV2, ()> for State {
    fn event(state: &mut Self, _: &KdeOutputDeviceRegistryV2, event: kde_output_device_registry_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        if let kde_output_device_registry_v2::Event::Output { output } = event {
            state.screens.insert(output.id(), (output, Screen { dimming: FULL, ..Screen::default() }, None));
        }
    }

    event_created_child!(State, KdeOutputDeviceRegistryV2, [kde_output_device_registry_v2::EVT_OUTPUT_OPCODE => (KdeOutputDeviceV2, ())]);
}

impl Dispatch<KdeOutputDeviceV2, ()> for State {
    fn event(state: &mut Self, device: &KdeOutputDeviceV2, event: kde_output_device_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        use kde_output_device_v2::Event as E;
        let Some((_, next, now)) = state.screens.get_mut(&device.id()) else { return };
        match event {
            E::Name { name } => next.name = name,
            E::Edid { raw } => [next.maker, next.model] = edid::read(&base64::decode(&raw)),
            E::Enabled { enabled } => next.enabled = enabled != 0,
            E::Capabilities { flags } => next.adjustable = u32::from(flags) & CAN_ADJUST != 0,
            E::Brightness { brightness } => next.brightness = brightness,
            E::Dimming { multiplier } => next.dimming = multiplier,
            E::Priority { priority } => next.priority = priority,
            E::Done => {
                if now.as_ref() != Some(next) {
                    *now = Some(next.clone());
                    state.events.push(Event::Screens);
                }
            }
            E::Removed => {
                device.release();
                state.screens.remove(&device.id());
                state.events.push(Event::Screens);
            }
            _ => {}
        }
    }

    event_created_child!(State, KdeOutputDeviceV2, [kde_output_device_v2::EVT_MODE_OPCODE => (KdeOutputDeviceModeV2, ())]);
}

impl Dispatch<KdeOutputConfigurationV2, ()> for State {
    fn event(state: &mut Self, change: &KdeOutputConfigurationV2, event: kde_output_configuration_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        use kde_output_configuration_v2::Event as E;
        match event {
            E::FailureReason { reason } => eprintln!("The compositor doesn't change the brightness: {reason}"),
            E::Applied | E::Failed => {
                change.destroy();
                state.events.push(Event::Adjusted);
            }
        }
    }
}

impl Dispatch<KdeExternalBrightnessDeviceV1, String> for State {
    fn event(state: &mut Self, _: &KdeExternalBrightnessDeviceV1, event: kde_external_brightness_device_v1::Event, id: &String, _: &Connection, _: &QueueHandle<Self>) {
        let kde_external_brightness_device_v1::Event::RequestedBrightness { value } = event;
        state.events.push(Event::Lamp(id.clone(), value.try_into().unwrap_or(i32::MAX)));
    }
}

impl Dispatch<KdeOutputDeviceModeV2, ()> for State {
    fn event(_: &mut Self, mode: &KdeOutputDeviceModeV2, event: kde_output_device_mode_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        if matches!(event, kde_output_device_mode_v2::Event::Removed) && mode.version() >= kde_output_device_mode_v2::REQ_RELEASE_SINCE {
            mode.release();
        }
    }
}

delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore WlOutput);
delegate_noop!(State: ExtIdleNotifierV1);
delegate_noop!(State: OrgKdeKwinDpmsManager);
delegate_noop!(State: KdeOutputManagementV2);
delegate_noop!(State: KdeExternalBrightnessV1);
