// SPDX-FileCopyrightText: 2014 Sebastian Kügler <sebas@kde.org>
// SPDX-FileCopyrightText: 2021 Méven Car <meven.car@enioka.com>
// SPDX-FileCopyrightText: 2022 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the compositor says about the screens, and what it's asked to change. After libkscreen's `backends/kwayland`.
use crate::screens::{CUSTOM, Config, Mode, Output, REDUCED, Timing, around, can};
use anyhow::{Context, Result, anyhow, bail};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::time::Timespec;
use saphirre_kde::base64;
use std::env;
use std::io::ErrorKind;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use wayland_client::backend::WaylandError;
use wayland_client::protocol::{wl_callback, wl_callback::WlCallback, wl_output, wl_output::WlOutput, wl_registry, wl_registry::WlRegistry};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop, event_created_child};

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
protocol!(device "/usr/share/plasma-wayland-protocols/kde-output-device-v2.xml");
protocol!(management "/usr/share/plasma-wayland-protocols/kde-output-management-v2.xml" device);
protocol!(dpms "/usr/share/plasma-wayland-protocols/dpms.xml");
use device::kde_output_device_mode_v2::{self, KdeOutputDeviceModeV2};
use device::kde_output_device_registry_v2::{self, KdeOutputDeviceRegistryV2};
use device::kde_output_device_v2::{self, KdeOutputDeviceV2};
use dpms::org_kde_kwin_dpms::{self, OrgKdeKwinDpms};
use dpms::org_kde_kwin_dpms_manager::OrgKdeKwinDpmsManager;
use management::kde_mode_list_v2::KdeModeListV2;
use management::kde_output_configuration_v2::{self, KdeOutputConfigurationV2};
use management::kde_output_management_v2::KdeOutputManagementV2;

/// As long as programs wait for each other on the bus. KDE's waits for good.
const PATIENCE: Duration = Duration::from_secs(25);
const GONE: &str = "The compositor has gone";

struct Known {
    device: KdeOutputDeviceV2,
    output: Output,
    /// The uuid of the output that this one shows, too
    source: String,
    /// Everything about it has come at least once.
    is_whole: bool,
}

/// A screen for programs, which can be dark
struct Lamp {
    output: WlOutput,
    name: String,
    mode: u32,
}

#[derive(Default)]
struct State {
    globals: Vec<(u32, String, u32)>,
    outputs: Vec<Known>,
    /// How many there ever were
    count: i32,
    /// All that there ever were. The first one has the number 1.
    modes: Vec<KdeOutputDeviceModeV2>,
    size: Option<(i32, i32)>,
    is_followed: bool,
    /// How everything was after each change
    news: Vec<Config>,
    lamps: Vec<Lamp>,
    /// Names and modes, in the order in which they came
    lit: Vec<(String, u32)>,
    /// How many of our questions have an answer
    answers: u32,
    reason: String,
    is_applied: Option<bool>,
}

pub struct Compositor {
    connection: Connection,
    queue: EventQueue<State>,
    registry: WlRegistry,
    state: State,
    questions: u32,
}

/// What became of a change
#[derive(Debug, PartialEq)]
pub enum Answer {
    Done,
    /// There was nothing to do, or nobody who could.
    Nothing,
    Refused(String),
    /// The output with this id isn't there any more. The others stay as they were.
    Gone(i32),
}

fn connect() -> Result<Connection> {
    if env::var_os("WAYLAND_SOCKET").is_some() {
        return Ok(Connection::connect_to_env()?);
    }
    // The usual name helps those who come over the network.
    let name = PathBuf::from(env::var_os("WAYLAND_DISPLAY").filter(|n| !n.is_empty()).unwrap_or_else(|| "wayland-0".into()));
    let path = if name.is_absolute() { name } else { PathBuf::from(env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR isn't set")?).join(name) };
    let socket = UnixStream::connect(&path).with_context(|| path.display().to_string())?;
    Ok(Connection::from_socket(socket)?)
}

impl Compositor {
    pub fn open() -> Result<Self> {
        let connection = connect().map_err(|e| anyhow!("There is no Wayland compositor ({e:#})."))?;
        let queue = connection.new_event_queue();
        let registry = connection.display().get_registry(&queue.handle(), ());
        let mut new = Self { connection, queue, registry, state: State::default(), questions: 0 };
        new.ask()?;
        Ok(new)
    }

    /// Until this is true, or for too long
    fn wait(&mut self, is_done: impl Fn(&State) -> bool) -> Result<()> { self.wait_for(Some(PATIENCE), is_done) }

    fn wait_for(&mut self, patience: Option<Duration>, is_done: impl Fn(&State) -> bool) -> Result<()> {
        let end = patience.map(|p| Instant::now() + p);
        loop {
            self.queue.dispatch_pending(&mut self.state).context(GONE)?;
            if is_done(&self.state) {
                return Ok(());
            }
            self.connection.flush().context(GONE)?;
            let Some(read) = self.queue.prepare_read() else { continue };
            let rest = end.map(|e| Timespec::try_from(e.saturating_duration_since(Instant::now()))).transpose()?;
            let fd = read.connection_fd();
            match poll(&mut [PollFd::new(&fd, PollFlags::IN)], rest.as_ref()) {
                Ok(0) => bail!("The compositor doesn't answer."),
                Ok(_) => match read.read() {
                    Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
                    other => _ = other.context(GONE)?,
                },
                Err(rustix::io::Errno::INTR) => {}
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Until everything that was said before has happened
    fn ask(&mut self) -> Result<()> {
        self.connection.display().sync(&self.queue.handle(), ());
        self.questions += 1;
        let all = self.questions;
        self.wait(|s| s.answers == all)
    }

    fn bind<I: Proxy + 'static>(&self, newest: u32) -> Option<I>
    where
        State: Dispatch<I, ()>,
    {
        let (name, _, version) = self.state.globals.iter().find(|(_, interface, _)| *interface == I::interface().name)?;
        Some(self.registry.bind(*name, newest.min(*version), &self.queue.handle(), ()))
    }

    /// Everything about all outputs, with their numbers in the order in which the compositor names them
    pub fn config(&mut self) -> Result<Config> {
        let _: Option<KdeOutputDeviceRegistryV2> = self.bind(26);
        // The outputs come with the first answer, and what they're like with the second at the latest.
        self.ask()?;
        self.ask()?;
        Ok(self.state.config())
    }

    /// Everything about them again whenever something changes, for as long as there is a compositor and somebody who listens
    pub fn follow(&mut self, mut tell: impl FnMut(&Config) -> Result<()>) -> Result<()> {
        self.state.is_followed = true;
        loop {
            self.wait_for(None, |s| !s.news.is_empty())?;
            std::mem::take(&mut self.state.news).iter().try_for_each(&mut tell)?;
        }
    }

    /// Asks for everything that isn't as in `old`, all at once. The requests are in KDE's order.
    pub fn change(&mut self, old: &Config, new: &Config) -> Result<Answer> {
        let Some(management) = self.bind::<KdeOutputManagementV2>(22) else { return Ok(Answer::Nothing) };
        // Somebody may have pulled a plug since then, and half of it would be worse than nothing.
        self.ask()?;
        for (old, new) in old.outputs.iter().zip(&new.outputs) {
            let Some(known) = self.state.outputs.iter().find(|k| k.output.id == new.id) else { return Ok(Answer::Gone(new.id)) };
            if old.mode != new.mode && known.output.modes.iter().all(|m| m.number != new.mode) {
                bail!("Output {} has lost this mode.", new.id);
            }
        }
        let handle = self.queue.handle();
        let all = management.create_configuration(&handle, ());
        let version = all.version();
        let mut changes = 0;
        for (old, new) in old.outputs.iter().zip(&new.outputs) {
            let Some(Known { device, .. }) = self.state.outputs.iter().find(|k| k.output.id == new.id) else { continue };
            let mut set = |is_new: bool, request: &dyn Fn()| {
                if is_new {
                    request();
                    changes += 1;
                }
            };
            set(new.can(can::BE_OFF) && old.enabled != new.enabled, &|| all.enable(device, new.enabled.into()));
            set(old.position != new.position, &|| all.position(device, new.position.0, new.position.1));
            // The library cuts off what doesn't fit, and KDE's rounds it.
            set((old.scale - new.scale).abs() * 1e12 > old.scale.abs().min(new.scale.abs()), &|| all.scale(device, (new.scale * 256.).round() / 256.));
            set(old.turn != new.turn, &|| all.transform(device, new.turn.cast_signed()));
            let mode = self.state.modes.get(new.mode.wrapping_sub(1) as usize);
            set(old.mode != new.mode, &|| _ = mode.map(|m| all.mode(device, m)));
            set(new.can(can::OVERSCAN) && old.overscan != new.overscan, &|| all.overscan(device, new.overscan));
            set(new.can(can::VRR) && old.vrr != new.vrr, &|| _ = new.vrr.try_into().map(|p| all.set_vrr_policy(device, p)));
            set(new.can(can::RANGE) && old.range != new.range, &|| _ = new.range.try_into().map(|r| all.set_rgb_range(device, r)));
            // The compositor hears the numbers of all outputs, and which ones show the same.
            if version >= 3 {
                all.set_priority(device, new.priority);
            }
            set(old.priority != new.priority, &|| {});
            set(new.can(can::HDR) && old.hdr != new.hdr, &|| all.set_high_dynamic_range(device, new.hdr.into()));
            set(new.can(can::HDR) && old.sdr_brightness != new.sdr_brightness, &|| all.set_sdr_brightness(device, new.sdr_brightness));
            set(new.can(can::WIDE_COLORS) && old.wide_colors != new.wide_colors, &|| all.set_wide_color_gamut(device, new.wide_colors.into()));
            set(new.can(can::ROTATE_ITSELF) && old.rotates != new.rotates, &|| _ = new.rotates.try_into().map(|p| all.set_auto_rotate_policy(device, p)));
            set(new.can(can::PROFILE) && old.profile != new.profile, &|| all.set_icc_profile_path(device, new.profile.clone()));
            set(version >= 7 && old.gamut != new.gamut, &|| all.set_sdr_gamut_wideness(device, new.gamut.min(10_000)));
            let nits = new.overrides.map(|n| n.map_or(-1, |n| i32::try_from(n).unwrap_or(i32::MAX)));
            set(version >= 7 && old.overrides != new.overrides, &|| all.set_brightness_overrides(device, nits[0], nits[1], nits[2]));
            set(version >= 8 && old.profile_source != new.profile_source, &|| _ = new.profile_source.try_into().map(|s| all.set_color_profile_source(device, s)));
            set(version >= 9 && old.brightness != new.brightness, &|| all.set_brightness(device, new.brightness));
            set(version >= 10 && old.accuracy != new.accuracy, &|| _ = new.accuracy.try_into().map(|a| all.set_color_power_tradeoff(device, a)));
            set(version >= 11 && old.dimming != new.dimming, &|| all.set_dimming(device, new.dimming));
            let source = || self.state.outputs.iter().find(|k| k.output.id == new.source).map(|k| k.output.uuid.clone()).unwrap_or_default();
            set(version >= 13, &|| all.set_replication_source(device, source()));
            set(version >= 14 && old.ddc != new.ddc, &|| all.set_ddc_ci_allowed(device, new.ddc.into()));
            set(version >= 15 && old.bits != new.bits, &|| all.set_max_bits_per_color(device, new.bits));
            set(version >= 16 && old.edr != new.edr, &|| _ = new.edr.try_into().map(|p| all.set_edr_policy(device, p)));
            set(version >= 17 && old.sharpness != new.sharpness, &|| all.set_sharpness(device, new.sharpness));
            set(version >= 18 && old.custom != new.custom, &|| {
                let list = management.create_mode_list(&handle, ());
                new.custom.iter().for_each(|t| add_mode(&list, t));
                all.set_custom_modes(device, &list);
                list.destroy();
            });
            set(version >= 19 && old.auto_brightness != new.auto_brightness, &|| all.set_auto_brightness(device, new.auto_brightness.into()));
            set(version >= 20 && old.hdr_profile != new.hdr_profile, &|| all.set_hdr_icc_profile_path(device, new.hdr_profile.clone()));
            set(version >= 20 && old.hdr_profile_source != new.hdr_profile_source, &|| _ = new.hdr_profile_source.try_into().map(|s| all.set_hdr_color_profile_source(device, s)));
            set(version >= 21 && old.backlight_saving != new.backlight_saving, &|| all.set_abm_level(device, new.backlight_saving));
        }
        if changes == 0 {
            all.destroy();
            return Ok(Answer::Nothing);
        }
        all.apply();
        self.wait(|s| s.is_applied.is_some())?;
        all.destroy();
        self.connection.flush()?;
        Ok(if self.state.is_applied == Some(true) { Answer::Done } else { Answer::Refused(self.state.reason.clone()) })
    }

    /// Which screens are lit, by their names. None if the compositor doesn't know about that.
    pub fn light(&mut self, new: Option<bool>) -> Result<Option<Vec<(String, u32)>>> {
        let Some(manager) = self.bind::<OrgKdeKwinDpmsManager>(1) else { return Ok(None) };
        let handle = self.queue.handle();
        for (name, _, version) in self.state.globals.iter().filter(|(_, interface, _)| interface == WlOutput::interface().name) {
            self.state.lamps.push(Lamp { output: self.registry.bind(*name, 4.min(*version), &handle, ()), name: String::new(), mode: 0 });
        }
        // Their names
        self.ask()?;
        for (n, lamp) in self.state.lamps.iter().enumerate() {
            let object = manager.get(&lamp.output, &handle, n);
            if let Some(is_lit) = new {
                object.set(if is_lit { org_kde_kwin_dpms::Mode::On } else { org_kde_kwin_dpms::Mode::Off }.into());
            }
        }
        self.ask()?;
        Ok(Some(std::mem::take(&mut self.state.lit)))
    }
}

fn add_mode(list: &KdeModeListV2, timing: &Timing) {
    if let Some([clock, a, b, c, d, e, f, g, h, i, j, flags]) = timing.signal.filter(|_| list.version() >= 22) {
        list.add_cvt(clock, a, b, c, d, e, f, g, h, i, j, flags);
        return;
    }
    list.set_resolution(timing.size.0.cast_unsigned(), timing.size.1.cast_unsigned());
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it was a whole number")]
    list.set_refresh_rate((timing.refresh * 1000.).round() as u32);
    list.set_reduced_blanking(u32::from(timing.flags & REDUCED != 0));
    list.add_mode();
}

impl State {
    fn config(&self) -> Config {
        let whole = || self.outputs.iter().filter(|k| k.is_whole);
        let one = |k: &Known| {
            let custom = k.output.modes.iter().filter(|m| m.timing.flags & CUSTOM != 0).map(|m| m.timing.clone()).collect();
            Output { source: whole().find(|o| o.output.uuid == k.source).map_or(0, |o| o.output.id), custom, ..k.output.clone() }
        };
        Config { outputs: whole().map(one).collect(), size: self.size.unwrap_or((-1, -1)) }
    }

    fn measure(&mut self) { self.size = Some(around(self.outputs.iter().filter(|k| k.is_whole).map(|k| &k.output))); }

    fn remember(&mut self) {
        if self.is_followed {
            self.news.push(self.config());
        }
    }

    fn number(&self, mode: &KdeOutputDeviceModeV2) -> u32 { self.modes.iter().position(|m| m == mode).map_or(0, |n| n as u32 + 1) }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(state: &mut Self, _: &WlRegistry, event: wl_registry::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_registry::Event::Global { name, interface, version } => state.globals.push((name, interface, version)),
            wl_registry::Event::GlobalRemove { name } => state.globals.retain(|(n, ..)| *n != name),
            _ => {}
        }
    }
}

impl Dispatch<WlCallback, ()> for State {
    fn event(state: &mut Self, _: &WlCallback, _: wl_callback::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) { state.answers += 1; }
}

impl Dispatch<KdeOutputDeviceRegistryV2, ()> for State {
    fn event(state: &mut Self, _: &KdeOutputDeviceRegistryV2, event: kde_output_device_registry_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        if let kde_output_device_registry_v2::Event::Output { output } = event {
            state.count += 1;
            state.outputs.push(Known { device: output, output: Output::new(state.count), source: String::new(), is_whole: false });
        }
    }

    event_created_child!(State, KdeOutputDeviceRegistryV2, [kde_output_device_registry_v2::EVT_OUTPUT_OPCODE => (KdeOutputDeviceV2, ())]);
}

impl Dispatch<KdeOutputDeviceV2, ()> for State {
    #[allow(clippy::too_many_lines, reason = "one line for each property")]
    fn event(state: &mut Self, device: &KdeOutputDeviceV2, event: kde_output_device_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        use kde_output_device_v2::Event as E;
        let number = match &event {
            E::Mode { mode } => {
                state.modes.push(mode.clone());
                state.modes.len() as u32
            }
            E::CurrentMode { mode } => state.number(mode),
            _ => 0,
        };
        let Some(at) = state.outputs.iter().position(|k| k.device == *device) else { return };
        let Known { output: o, source, is_whole, .. } = &mut state.outputs[at];
        let nits = |n: i32| u32::try_from(n).ok();
        match event {
            E::Geometry { x, y, physical_width, physical_height, transform, .. } => (o.position, o.size, o.turn) = ((x, y), (physical_width, physical_height), transform.cast_unsigned() & 7),
            // The last one counts, until it says something else.
            E::Mode { .. } => {
                o.modes.push(Mode { number, timing: Timing { refresh: 60., ..Timing::default() }, is_preferred: false });
                o.mode = number;
            }
            E::CurrentMode { .. } => o.mode = number,
            // Programs only know scales of this kind, and the number on the way isn't exact.
            E::Scale { factor } => o.scale = (factor * 120.).round() / 120.,
            E::Enabled { enabled } => o.enabled = enabled != 0,
            E::Edid { raw } => o.label = base64::decode(&raw),
            E::Uuid { uuid } => o.uuid = uuid,
            E::Name { name } => o.name = name,
            E::Capabilities { flags } => o.can = flags.into(),
            E::Overscan { overscan } => o.overscan = overscan,
            E::VrrPolicy { vrr_policy } => o.vrr = vrr_policy.into(),
            E::RgbRange { rgb_range } => o.range = rgb_range.into(),
            E::HighDynamicRange { hdr_enabled } => o.hdr = hdr_enabled == 1,
            E::SdrBrightness { sdr_brightness } => o.sdr_brightness = sdr_brightness,
            E::WideColorGamut { wcg_enabled } => o.wide_colors = wcg_enabled == 1,
            E::AutoRotatePolicy { policy } => o.rotates = policy.into(),
            E::IccProfilePath { profile_path } => o.profile = profile_path,
            E::BrightnessMetadata { max_peak_brightness, max_frame_average_brightness, min_brightness } => o.limits = [max_peak_brightness, max_frame_average_brightness, min_brightness],
            E::BrightnessOverrides { max_peak_brightness, max_average_brightness, min_brightness } => o.overrides = [max_peak_brightness, max_average_brightness, min_brightness].map(nits),
            E::SdrGamutWideness { gamut_wideness } => o.gamut = gamut_wideness,
            E::ColorProfileSource { source } => o.profile_source = source.into(),
            E::Brightness { brightness } => o.brightness = brightness,
            E::ColorPowerTradeoff { preference } => o.accuracy = preference.into(),
            E::Dimming { multiplier } => o.dimming = multiplier,
            E::ReplicationSource { source: uuid } => *source = uuid,
            E::DdcCiAllowed { allowed } => o.ddc = allowed == 1,
            E::MaxBitsPerColor { max_bpc } => o.bits = max_bpc,
            E::MaxBitsPerColorRange { min_value, max_value } => o.bits_range = (min_value, max_value),
            E::AutomaticMaxBitsPerColorLimit { max_bpc_limit } => o.bits_limit = max_bpc_limit,
            E::EdrPolicy { policy } => o.edr = policy.into(),
            E::Sharpness { sharpness } => o.sharpness = sharpness,
            E::Priority { priority } => o.priority = priority,
            E::AutoBrightness { enabled } => o.auto_brightness = enabled != 0,
            E::HdrIccProfilePath { profile_path } => o.hdr_profile = profile_path,
            E::HdrColorProfileSource { source } => o.hdr_profile_source = source.into(),
            E::AbmLevel { level } => o.backlight_saving = level,
            E::Done => {
                if !std::mem::replace(is_whole, true) {
                    state.measure();
                }
                state.remember();
            }
            E::Removed => {
                state.outputs.remove(at);
                device.release();
                state.measure();
                state.remember();
            }
            _ => {}
        }
    }

    event_created_child!(State, KdeOutputDeviceV2, [kde_output_device_v2::EVT_MODE_OPCODE => (KdeOutputDeviceModeV2, ())]);
}

impl Dispatch<KdeOutputDeviceModeV2, ()> for State {
    fn event(state: &mut Self, object: &KdeOutputDeviceModeV2, event: kde_output_device_mode_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        use kde_output_device_mode_v2::Event as E;
        let number = state.number(object);
        let Some(output) = state.outputs.iter_mut().map(|k| &mut k.output).find(|o| o.modes.iter().any(|m| m.number == number)) else { return };
        if let E::Removed = event {
            output.modes.retain(|m| m.number != number);
            if output.mode == number {
                output.mode = output.modes.first().map_or(0, |m| m.number);
            }
            return;
        }
        let Some(mode) = output.modes.iter_mut().find(|m| m.number == number) else { return };
        let short = |n: u32| n & 0xffff;
        match event {
            E::Size { width, height } => mode.timing.size = (width, height),
            #[allow(clippy::cast_possible_truncation, reason = "KDE's calculates with these")]
            E::Refresh { refresh } => mode.timing.refresh = (f64::from(refresh) / 1000.) as f32,
            E::Preferred => mode.is_preferred = true,
            E::Flags { flags } => mode.timing.flags |= u32::from(flags) & (CUSTOM | REDUCED),
            E::Cvt { dot_clock, hdisplay, hsync_start, hsync_end, htotal, hskew, vdisplay, vsync_start, vsync_end, vtotal, vscan, flags } => {
                let [a, b, c, d, e, f, g, h, i, j] = [hdisplay, hsync_start, hsync_end, htotal, hskew, vdisplay, vsync_start, vsync_end, vtotal, vscan].map(short);
                mode.timing.signal = Some([dot_clock, a, b, c, d, e, f, g, h, i, j, flags]);
            }
            _ => {}
        }
    }
}

impl Dispatch<KdeOutputConfigurationV2, ()> for State {
    fn event(state: &mut Self, _: &KdeOutputConfigurationV2, event: kde_output_configuration_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        use kde_output_configuration_v2::Event as E;
        match event {
            E::Applied => state.is_applied = Some(true),
            E::Failed => state.is_applied = Some(false),
            // It comes before.
            E::FailureReason { reason } => state.reason = reason,
        }
    }
}

impl Dispatch<WlOutput, ()> for State {
    fn event(state: &mut Self, output: &WlOutput, event: wl_output::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        if let (wl_output::Event::Name { name }, Some(lamp)) = (event, state.lamps.iter_mut().find(|l| l.output == *output)) {
            lamp.name = name;
        }
    }
}

impl Dispatch<OrgKdeKwinDpms, usize> for State {
    fn event(state: &mut Self, _: &OrgKdeKwinDpms, event: org_kde_kwin_dpms::Event, lamp: &usize, _: &Connection, _: &QueueHandle<Self>) {
        let lamp = &mut state.lamps[*lamp];
        match event {
            org_kde_kwin_dpms::Event::Mode { mode } => lamp.mode = mode,
            org_kde_kwin_dpms::Event::Done => state.lit.push((lamp.name.clone(), lamp.mode)),
            org_kde_kwin_dpms::Event::Supported { .. } => {}
        }
    }
}

delegate_noop!(State: KdeOutputManagementV2);
delegate_noop!(State: KdeModeListV2);
delegate_noop!(State: OrgKdeKwinDpmsManager);
