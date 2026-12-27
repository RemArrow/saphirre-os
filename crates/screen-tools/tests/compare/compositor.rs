// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A compositor without pictures. It describes the outputs that a test gives it, and writes down whatever somebody wants
//! to have changed, in the order in which it comes. Nothing really changes.
use anyhow::Result;
use saphirre_kde::base64;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use wayland_server::backend::protocol::{Argument, Message};
use wayland_server::backend::{ClientData, ClientId, DisconnectReason, GlobalId, smallvec::smallvec};
use wayland_server::protocol::{wl_compositor::WlCompositor, wl_output, wl_output::WlOutput, wl_seat, wl_seat::WlSeat, wl_shm, wl_shm::WlShm};
use wayland_server::{Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New, Resource};

macro_rules! protocol {
    ($name:ident $file:literal $($from:ident)*) => {
        #[allow(clippy::all, clippy::pedantic, dead_code, unused_imports, missing_docs)]
        mod $name {
            use wayland_server;
            use wayland_server::protocol::*;
            $(use super::$from::*;)*
            pub mod __interfaces {
                use wayland_server::protocol::__interfaces::*;
                $(use super::super::$from::__interfaces::*;)*
                wayland_scanner::generate_interfaces!($file);
            }
            use self::__interfaces::*;
            wayland_scanner::generate_server_code!($file);
        }
    };
}
protocol!(shell "/usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml");
protocol!(dpms "/usr/share/plasma-wayland-protocols/dpms.xml");
protocol!(device "/usr/share/plasma-wayland-protocols/kde-output-device-v2.xml");
protocol!(management "/usr/share/plasma-wayland-protocols/kde-output-management-v2.xml" device);

use device::kde_output_device_mode_v2::{self, KdeOutputDeviceModeV2};
use device::kde_output_device_registry_v2::KdeOutputDeviceRegistryV2;
use device::kde_output_device_v2::{self, Capability, KdeOutputDeviceV2};
use dpms::org_kde_kwin_dpms::{self, OrgKdeKwinDpms};
use dpms::org_kde_kwin_dpms_manager::{self, OrgKdeKwinDpmsManager};
use management::kde_mode_list_v2::{self, KdeModeListV2};
use management::kde_output_configuration_v2::{self, KdeOutputConfigurationV2};
use management::kde_output_management_v2::{self, KdeOutputManagementV2};
use shell::xdg_wm_base::XdgWmBase;

#[derive(Clone, Debug)]
pub struct Mode {
    pub size: (i32, i32),
    /// In thousandths
    pub refresh: i32,
    pub is_preferred: bool,
    pub flags: u32,
    pub signal: Option<[u32; 12]>,
}

/// As it goes over the wire
#[derive(Clone, Debug)]
pub struct Screen {
    pub name: String,
    pub uuid: String,
    pub label: Vec<u8>,
    pub can: u32,
    pub enabled: bool,
    pub place: [i32; 4],
    pub transform: i32,
    /// In 256ths
    pub scale: i32,
    pub modes: Vec<Mode>,
    pub mode: Option<usize>,
    pub priority: u32,
    pub source: String,
    pub overscan: u32,
    pub vrr: u32,
    pub range: u32,
    pub hdr: u32,
    pub sdr_brightness: u32,
    pub wide: u32,
    pub rotates: u32,
    pub profiles: [String; 2],
    pub sources: [u32; 2],
    pub limits: [u32; 3],
    pub overrides: [i32; 3],
    pub gamut: u32,
    pub brightness: u32,
    pub dimming: u32,
    pub sharpness: u32,
    pub accuracy: u32,
    pub ddc: u32,
    pub bits: [u32; 4],
    pub edr: u32,
    pub auto_brightness: u32,
    pub saving: u32,
}

/// How the compositor behaves
#[derive(Clone, Debug, Default)]
pub struct Manner {
    /// Which versions it has. 0 is none at all.
    pub registry: u32,
    pub management: u32,
    pub refuses: Option<Option<String>>,
    /// It hears everything, but says nothing about changes.
    pub is_silent: bool,
    /// It ends instead of an answer.
    pub dies: bool,
    /// Lets everybody in and never says a word.
    pub is_mute: bool,
    /// Knows about dark screens.
    pub has_lamps: bool,
    pub dark: Vec<u32>,
}

#[derive(Default)]
pub struct State {
    screens: Vec<Screen>,
    manner: Manner,
    pub log: Vec<String>,
    devices: Vec<(String, KdeOutputDeviceV2)>,
    globals: Vec<(String, GlobalId)>,
    power: Vec<(usize, OrgKdeKwinDpms)>,
}

type Job = Box<dyn FnOnce(&mut State, &DisplayHandle) + Send>;

/// It ends with this.
pub struct Compositor(Sender<Job>);

struct Nobody;

impl ClientData for Nobody {
    fn initialized(&self, _client: ClientId) {}
    fn disconnected(&self, _client: ClientId, _reason: DisconnectReason) {}
}

/// The library only knows how to say values that have a name, one at a time.
fn word(handle: &DisplayHandle, object: &impl Resource, opcode: u16, value: u32) { _ = handle.backend_handle().send_event(Message { sender_id: object.id(), opcode, args: smallvec![Argument::Uint(value)] }); }

impl State {
    fn introduce(&mut self, registry: &KdeOutputDeviceRegistryV2, s: &Screen, handle: &DisplayHandle) {
        let (Some(client), v) = (registry.client(), registry.version()) else { return };
        let Ok(d) = client.create_resource::<KdeOutputDeviceV2, _, Self>(handle, v, s.name.clone()) else { return };
        registry.output(&d);
        d.geometry(s.place[0], s.place[1], s.place[2], s.place[3], 0, "Maker".into(), "Model".into(), s.transform);
        let mut modes = Vec::new();
        for (n, m) in s.modes.iter().enumerate() {
            let Ok(mode) = client.create_resource::<KdeOutputDeviceModeV2, _, Self>(handle, v, n) else { return };
            d.mode(&mode);
            mode.size(m.size.0, m.size.1);
            mode.refresh(m.refresh);
            if m.is_preferred {
                mode.preferred();
            }
            word(handle, &mode, kde_output_device_mode_v2::EVT_FLAGS_OPCODE, m.flags);
            if let Some([a, b, c, d, e, f, g, h, i, j, k, l]) = m.signal.filter(|_| v >= 24) {
                mode.cvt(a, b, c, d, e, f, g, h, i, j, k, l);
            }
            modes.push(mode);
        }
        if let Some(mode) = s.mode {
            d.current_mode(&modes[mode]);
        }
        d.scale(f64::from(s.scale) / 256.);
        d.edid(base64::encode(&s.label));
        d.enabled(s.enabled.into());
        d.uuid(s.uuid.clone());
        d.serial_number("serial".into());
        d.eisa_id("eisa".into());
        d.name(s.name.clone());
        d.capabilities(Capability::from_bits_retain(s.can));
        d.overscan(s.overscan);
        word(handle, &d, kde_output_device_v2::EVT_VRR_POLICY_OPCODE, s.vrr);
        word(handle, &d, kde_output_device_v2::EVT_RGB_RANGE_OPCODE, s.range);
        d.high_dynamic_range(s.hdr);
        d.sdr_brightness(s.sdr_brightness);
        d.wide_color_gamut(s.wide);
        word(handle, &d, kde_output_device_v2::EVT_AUTO_ROTATE_POLICY_OPCODE, s.rotates);
        d.icc_profile_path(s.profiles[0].clone());
        d.brightness_metadata(s.limits[0], s.limits[1], s.limits[2]);
        d.brightness_overrides(s.overrides[0], s.overrides[1], s.overrides[2]);
        d.sdr_gamut_wideness(s.gamut);
        word(handle, &d, kde_output_device_v2::EVT_COLOR_PROFILE_SOURCE_OPCODE, s.sources[0]);
        d.brightness(s.brightness);
        word(handle, &d, kde_output_device_v2::EVT_COLOR_POWER_TRADEOFF_OPCODE, s.accuracy);
        d.dimming(s.dimming);
        d.replication_source(s.source.clone());
        d.ddc_ci_allowed(s.ddc);
        d.max_bits_per_color(s.bits[0]);
        d.max_bits_per_color_range(s.bits[1], s.bits[2]);
        d.automatic_max_bits_per_color_limit(s.bits[3]);
        word(handle, &d, kde_output_device_v2::EVT_EDR_POLICY_OPCODE, s.edr);
        d.sharpness(s.sharpness);
        d.priority(s.priority);
        if v >= 22 {
            d.hdr_icc_profile_path(s.profiles[1].clone());
            word(handle, &d, kde_output_device_v2::EVT_HDR_COLOR_PROFILE_SOURCE_OPCODE, s.sources[1]);
        }
        if v >= 23 {
            d.abm_level(s.saving);
        }
        d.auto_brightness(s.auto_brightness);
        d.done();
        self.devices.push((s.name.clone(), d));
    }
}

impl Compositor {
    pub fn open(socket: &Path, screens: Vec<Screen>, manner: Manner) -> Result<Self> {
        let (jobs, inbox): (Sender<Job>, Receiver<Job>) = mpsc::channel();
        let mut display: Display<State> = Display::new()?;
        let socket = ListeningSocket::bind_absolute(socket.into())?;
        let mut handle = display.handle();
        thread::spawn(move || {
            // Qt doesn't start without a way to open windows.
            handle.create_global::<State, WlCompositor, _>(5, ());
            handle.create_global::<State, WlShm, _>(1, ());
            handle.create_global::<State, XdgWmBase, _>(1, ());
            handle.create_global::<State, WlSeat, _>(7, ());
            let mut state = State { screens, manner, ..State::default() };
            if state.manner.has_lamps {
                handle.create_global::<State, OrgKdeKwinDpmsManager, _>(1, ());
            }
            if state.manner.registry > 0 {
                handle.create_global::<State, KdeOutputDeviceRegistryV2, _>(state.manner.registry, ());
            }
            if state.manner.management > 0 {
                handle.create_global::<State, KdeOutputManagementV2, _>(state.manner.management, ());
            }
            for (n, screen) in state.screens.iter().enumerate().filter(|(_, s)| s.enabled) {
                state.globals.push((screen.name.clone(), handle.create_global::<State, WlOutput, _>(4, (n, screen.clone()))));
            }
            loop {
                while let Ok(Some(client)) = socket.accept() {
                    _ = handle.insert_client(client, Arc::new(Nobody));
                }
                loop {
                    match inbox.try_recv() {
                        Ok(job) => job(&mut state, &handle),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => return,
                    }
                }
                if state.manner.is_mute {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                if display.dispatch_clients(&mut state).is_err() || display.flush_clients().is_err() || state.manner.dies && state.log.iter().any(|l| l == "apply") {
                    return;
                }
                thread::sleep(Duration::from_micros(200));
            }
        });
        Ok(Self(jobs))
    }

    /// Does this between two messages.
    pub fn with<T: Send + 'static>(&self, work: impl FnOnce(&mut State, &DisplayHandle) -> T + Send + 'static) -> Option<T> {
        let (sender, answer) = mpsc::channel();
        self.0.send(Box::new(move |state, handle| _ = sender.send(work(state, handle)))).ok()?;
        answer.recv().ok()
    }

    /// Something is different about one of them, or nothing at all. It stands on its head, not on its side: KDE's console
    /// doesn't see then that width and height change places.
    pub fn change(&self, n: usize, brightness: u32, place: (i32, i32)) {
        self.with(move |state, _| {
            let name = state.screens[n].name.clone();
            for (_, d) in state.devices.iter().filter(|(n, d)| *n == name && d.is_alive()) {
                d.brightness(brightness);
                d.geometry(place.0, place.1, 300, 200, 0, "Maker".into(), "Model".into(), 2);
                d.done();
            }
        });
    }

    /// Everything that somebody wanted since the last time
    pub fn heard(&self) -> Vec<String> { self.with(|state, _| std::mem::take(&mut state.log)).unwrap_or_default() }

    /// Somebody pulls the plug.
    pub fn remover(&self) -> impl Fn(&str) + Send + Sync + use<> {
        let jobs = Mutex::new(self.0.clone());
        move |name| {
            let name = name.to_owned();
            let (sender, answer) = mpsc::channel();
            let work = move |state: &mut State, handle: &DisplayHandle| {
                state.screens.retain(|s| s.name != name);
                state.devices.extract_if(.., |(n, _)| *n == name).for_each(|(_, d)| d.removed());
                state.globals.extract_if(.., |(n, _)| *n == name).for_each(|(_, g)| handle.disable_global::<State>(g));
                _ = sender.send(());
            };
            _ = jobs.lock().unwrap().send(Box::new(work));
            _ = answer.recv();
        }
    }
}

/// Those that have no requests, or none that matter here
macro_rules! silent {
    ($($kind:ty: $data:ty),*) => { $(
        impl Dispatch<$kind, $data> for State {
            fn request(_: &mut Self, _: &Client, _: &$kind, _: <$kind as Resource>::Request, _: &$data, _: &DisplayHandle, _: &mut DataInit<'_, Self>) {}
        }
    )* };
}
silent!(XdgWmBase: (), KdeOutputDeviceModeV2: usize, WlOutput: (usize, Screen), KdeOutputDeviceRegistryV2: (), KdeOutputDeviceV2: String, WlSeat: ());

macro_rules! global {
    ($kind:ty: $data:ty, |$state:ident, $handle:ident, $object:ident, $what:ident| $work:expr) => {
        impl GlobalDispatch<$kind, $data> for State {
            fn bind($state: &mut Self, $handle: &DisplayHandle, _: &Client, new: New<$kind>, $what: &$data, init: &mut DataInit<'_, Self>) {
                let $object = init.init(new, $what.clone());
                let () = $work;
            }
        }
    };
}
global!(WlCompositor: (), |_state, _handle, _object, data| ());
global!(XdgWmBase: (), |_state, _handle, _object, data| ());
global!(WlShm: (), |_state, _handle, object, data| object.format(wl_shm::Format::Argb8888));
global!(WlSeat: (), |_state, _handle, object, data| { object.capabilities(wl_seat::Capability::empty()); object.name("seat0".into()) });
global!(OrgKdeKwinDpmsManager: (), |_state, _handle, _object, data| ());
global!(KdeOutputManagementV2: (), |_state, _handle, _object, data| ());
global!(WlOutput: (usize, Screen), |_state, _handle, object, data| {
    let (_, screen) = data;
    object.geometry(screen.place[0], screen.place[1], 300, 200, wl_output::Subpixel::Unknown, "Maker".into(), "Model".into(), wl_output::Transform::Normal);
    object.mode(wl_output::Mode::Current, 1920, 1080, 60_000);
    object.scale(1);
    if object.version() >= 4 {
        object.name(screen.name.clone());
        object.description(screen.name.clone());
    }
    object.done();
});
global!(KdeOutputDeviceRegistryV2: (), |state, handle, object, data| {
    for screen in state.screens.clone() {
        state.introduce(&object, &screen, handle);
    }
});

impl Dispatch<WlCompositor, ()> for State {
    fn request(_: &mut Self, _: &Client, _: &WlCompositor, _: <WlCompositor as Resource>::Request, (): &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) { unreachable!("nobody opens a window") }
}
impl Dispatch<WlShm, ()> for State {
    fn request(_: &mut Self, _: &Client, _: &WlShm, _: <WlShm as Resource>::Request, (): &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) { unreachable!("nobody draws") }
}

impl Dispatch<OrgKdeKwinDpmsManager, ()> for State {
    fn request(state: &mut Self, _: &Client, _: &OrgKdeKwinDpmsManager, request: org_kde_kwin_dpms_manager::Request, (): &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        let org_kde_kwin_dpms_manager::Request::Get { id, output } = request;
        let n = output.data::<(usize, Screen)>().map_or(0, |(n, _)| *n);
        let object = init.init(id, n);
        object.supported(1);
        object.mode(state.manner.dark.get(n).copied().unwrap_or_default());
        object.done();
        state.power.push((n, object));
    }
}
impl Dispatch<OrgKdeKwinDpms, usize> for State {
    fn request(state: &mut Self, _: &Client, _: &OrgKdeKwinDpms, request: org_kde_kwin_dpms::Request, n: &usize, _: &DisplayHandle, _: &mut DataInit<'_, Self>) {
        if let org_kde_kwin_dpms::Request::Set { mode } = request {
            state.log.push(format!("{} becomes {mode}", state.screens[*n].name));
            for (_, object) in state.power.iter().filter(|(p, o)| p == n && o.is_alive()) {
                object.mode(mode);
                object.done();
            }
        }
    }
}

impl Dispatch<KdeOutputManagementV2, ()> for State {
    fn request(_: &mut Self, _: &Client, _: &KdeOutputManagementV2, request: kde_output_management_v2::Request, (): &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        match request {
            kde_output_management_v2::Request::CreateConfiguration { id } => _ = init.init(id, ()),
            kde_output_management_v2::Request::CreateModeList { id } => _ = init.init(id, Mutex::default()),
        }
    }
}
impl Dispatch<KdeModeListV2, Mutex<Vec<String>>> for State {
    fn request(_: &mut Self, _: &Client, _: &KdeModeListV2, request: kde_mode_list_v2::Request, list: &Mutex<Vec<String>>, _: &DisplayHandle, _: &mut DataInit<'_, Self>) {
        // No object is in there.
        list.lock().unwrap().push(format!("{request:?}"));
    }
}
impl Dispatch<KdeOutputConfigurationV2, ()> for State {
    fn request(state: &mut Self, _: &Client, object: &KdeOutputConfigurationV2, request: kde_output_configuration_v2::Request, (): &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) {
        use kde_output_configuration_v2::Request as R;
        let mut note = |device: KdeOutputDeviceV2, text: String| state.log.push(format!("{}: {text}", device.data::<String>().map_or("?", |n| n)));
        match request {
            R::Enable { outputdevice: d, enable } => note(d, format!("enable {enable}")),
            R::Mode { outputdevice: d, mode } => note(d, format!("mode {:?}", mode.data::<usize>())),
            R::Transform { outputdevice: d, transform } => note(d, format!("transform {transform}")),
            R::Position { outputdevice: d, x, y } => note(d, format!("position {x} {y}")),
            R::Scale { outputdevice: d, scale } => note(d, format!("scale {}", scale * 256.)),
            R::Overscan { outputdevice: d, overscan } => note(d, format!("overscan {overscan}")),
            R::SetVrrPolicy { outputdevice: d, policy } => note(d, format!("vrr {policy:?}")),
            R::SetRgbRange { outputdevice: d, rgb_range } => note(d, format!("range {rgb_range:?}")),
            R::SetPrimaryOutput { output: d } => note(d, "primary".into()),
            R::SetPriority { outputdevice: d, priority } => note(d, format!("priority {priority}")),
            R::SetHighDynamicRange { outputdevice: d, enable_hdr } => note(d, format!("hdr {enable_hdr}")),
            R::SetSdrBrightness { outputdevice: d, sdr_brightness } => note(d, format!("sdr brightness {sdr_brightness}")),
            R::SetWideColorGamut { outputdevice: d, enable_wcg } => note(d, format!("wide {enable_wcg}")),
            R::SetAutoRotatePolicy { outputdevice: d, policy } => note(d, format!("rotates {policy:?}")),
            R::SetIccProfilePath { outputdevice: d, profile_path } => note(d, format!("profile {profile_path:?}")),
            R::SetBrightnessOverrides { outputdevice: d, max_peak_brightness: a, max_frame_average_brightness: b, min_brightness: c } => note(d, format!("overrides {a} {b} {c}")),
            R::SetSdrGamutWideness { outputdevice: d, gamut_wideness } => note(d, format!("gamut {gamut_wideness}")),
            R::SetColorProfileSource { outputdevice: d, color_profile_source } => note(d, format!("source {color_profile_source:?}")),
            R::SetBrightness { outputdevice: d, brightness } => note(d, format!("brightness {brightness}")),
            R::SetColorPowerTradeoff { outputdevice: d, preference } => note(d, format!("tradeoff {preference:?}")),
            R::SetDimming { outputdevice: d, multiplier } => note(d, format!("dimming {multiplier}")),
            R::SetReplicationSource { outputdevice: d, source } => note(d, format!("shows {source:?}")),
            R::SetDdcCiAllowed { outputdevice: d, allowed } => note(d, format!("ddc {allowed}")),
            R::SetMaxBitsPerColor { outputdevice: d, max_bpc } => note(d, format!("bits {max_bpc}")),
            R::SetEdrPolicy { outputdevice: d, policy } => note(d, format!("edr {policy:?}")),
            R::SetSharpness { outputdevice: d, sharpness } => note(d, format!("sharpness {sharpness}")),
            R::SetCustomModes { outputdevice: d, modes } => note(d, format!("modes {:?}", modes.data::<Mutex<Vec<String>>>().map(|m| m.lock().unwrap().clone()))),
            R::SetAutoBrightness { outputdevice: d, enabled } => note(d, format!("auto brightness {enabled}")),
            R::SetHdrIccProfilePath { outputdevice: d, profile_path } => note(d, format!("hdr profile {profile_path:?}")),
            R::SetHdrColorProfileSource { outputdevice: d, color_profile_source } => note(d, format!("hdr source {color_profile_source:?}")),
            R::SetAbmLevel { outputdevice: d, level } => note(d, format!("saving {level}")),
            R::Apply => {
                state.log.push("apply".into());
                match &state.manner.refuses {
                    _ if state.manner.is_silent || state.manner.dies => {}
                    None => object.applied(),
                    Some(reason) => {
                        if let Some(reason) = reason.clone().filter(|_| object.version() >= 12) {
                            object.failure_reason(reason);
                        }
                        object.failed();
                    }
                }
            }
            R::Destroy => {}
        }
    }
}
