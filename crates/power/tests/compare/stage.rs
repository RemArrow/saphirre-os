// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A compositor without pictures. The user comes and goes, screens appear and vanish, all when a test says so.
use anyhow::Result;
use saphirre_kde::base64;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use wayland_server::backend::{ClientData, ClientId, DisconnectReason, GlobalId};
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
protocol!(idle "/usr/share/wayland-protocols/staging/ext-idle-notify/ext-idle-notify-v1.xml");
protocol!(shell "/usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml");
protocol!(dpms "/usr/share/plasma-wayland-protocols/dpms.xml");
protocol!(device "/usr/share/plasma-wayland-protocols/kde-output-device-v2.xml");
protocol!(management "/usr/share/plasma-wayland-protocols/kde-output-management-v2.xml" device);
protocol!(lamp "/usr/share/plasma-wayland-protocols/kde-external-brightness-v1.xml");

use device::kde_output_device_mode_v2::KdeOutputDeviceModeV2;
use device::kde_output_device_registry_v2::KdeOutputDeviceRegistryV2;
use device::kde_output_device_v2::{Capability, KdeOutputDeviceV2};
use dpms::org_kde_kwin_dpms::{self, OrgKdeKwinDpms};
use dpms::org_kde_kwin_dpms_manager::{self, OrgKdeKwinDpmsManager};
use idle::ext_idle_notification_v1::{self, ExtIdleNotificationV1};
use idle::ext_idle_notifier_v1::{self, ExtIdleNotifierV1};
use lamp::kde_external_brightness_device_v1::{self, KdeExternalBrightnessDeviceV1};
use lamp::kde_external_brightness_v1::{self, KdeExternalBrightnessV1};
use management::kde_output_configuration_v2::{self, KdeOutputConfigurationV2};
use management::kde_output_management_v2::{self, KdeOutputManagementV2};
use shell::xdg_wm_base::XdgWmBase;

pub const FULL: u32 = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub name: String,
    /// Three letters for the maker, and the model
    pub label: Option<([u8; 3], String)>,
    pub enabled: bool,
    pub adjustable: bool,
    pub brightness: u32,
    pub dimming: u32,
    pub priority: u32,
}

impl Screen {
    pub fn new(name: &str, priority: u32, brightness: u32) -> Self { Self { name: name.into(), label: None, enabled: true, adjustable: true, brightness, dimming: FULL, priority } }

    fn edid(&self) -> String {
        let Some((maker, model)) = &self.label else { return String::new() };
        let mut data = vec![0u8; 128];
        data[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        let letters = maker.iter().fold(0u16, |all, l| all << 5 | u16::from(l - b'A' + 1));
        data[8..10].copy_from_slice(&letters.to_be_bytes());
        (data[18], data[19]) = (1, 4);
        data[54..59].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
        data[59..72].fill(b' ');
        data[59..59 + model.len()].copy_from_slice(model.as_bytes());
        data[59 + model.len()] = b'\n';
        data[127] = data.iter().fold(0u8, |s, b| s.wrapping_sub(*b));
        base64::encode(&data)
    }
}

/// One change of the screens, until it's applied
type Changes = Arc<Mutex<Vec<(String, bool, u32)>>>;

#[derive(Default)]
pub struct State {
    pub log: Vec<String>,
    pub screens: Vec<Screen>,
    /// The next changes don't work.
    pub refuses: bool,
    globals: BTreeMap<String, GlobalId>,
    registries: Vec<KdeOutputDeviceRegistryV2>,
    devices: Vec<(String, KdeOutputDeviceV2)>,
    /// How long, and whether it has happened
    idle: Vec<(u32, ExtIdleNotificationV1, bool)>,
    power: Vec<(String, OrgKdeKwinDpms)>,
    pub modes: BTreeMap<String, u32>,
    lamps: Vec<(KdeExternalBrightnessDeviceV1, String)>,
}

type Job = Box<dyn FnOnce(&mut State, &DisplayHandle) + Send>;

pub struct Stage(Sender<Job>);

struct Nobody;

impl ClientData for Nobody {
    fn initialized(&self, _client: ClientId) {}
    fn disconnected(&self, _client: ClientId, _reason: DisconnectReason) {}
}

impl State {
    fn describe(&self, device: &KdeOutputDeviceV2, screen: &Screen) {
        device.enabled(screen.enabled.into());
        device.capabilities(if screen.adjustable { Capability::Brightness } else { Capability::empty() });
        device.edid(screen.edid());
        device.brightness(screen.brightness);
        device.dimming(screen.dimming);
        device.priority(screen.priority);
        device.done();
    }

    fn introduce(&mut self, registry: &KdeOutputDeviceRegistryV2, screen: &Screen, handle: &DisplayHandle) {
        let Some(client) = registry.client() else { return };
        let Ok(device) = client.create_resource::<KdeOutputDeviceV2, _, Self>(handle, registry.version(), screen.name.clone()) else { return };
        registry.output(&device);
        device.geometry(0, 0, 300, 200, 0, "Maker".into(), "Model".into(), 0);
        if let Ok(mode) = client.create_resource::<KdeOutputDeviceModeV2, _, Self>(handle, registry.version(), ()) {
            device.mode(&mode);
            mode.size(1920, 1080);
            mode.refresh(60_000);
            mode.preferred();
            device.current_mode(&mode);
        }
        device.scale(1.);
        device.uuid(screen.name.clone());
        device.serial_number(String::new());
        device.eisa_id(String::new());
        device.name(screen.name.clone());
        self.describe(&device, screen);
        self.devices.push((screen.name.clone(), device));
    }

    fn add(&mut self, screen: Screen, handle: &DisplayHandle) {
        self.globals.insert(screen.name.clone(), handle.create_global::<Self, WlOutput, _>(4, screen.name.clone()));
        for registry in self.registries.clone() {
            self.introduce(&registry, &screen, handle);
        }
        self.screens.push(screen);
    }

    fn change(&mut self, name: &str, change: impl FnOnce(&mut Screen)) {
        let Some(screen) = self.screens.iter_mut().find(|s| s.name == name) else { return };
        let before = screen.clone();
        change(screen);
        let now = screen.clone();
        if now != before {
            self.devices.iter().filter(|(n, d)| n == name && d.is_alive()).for_each(|(_, d)| self.describe(d, &now));
        }
    }
}

impl Stage {
    pub fn open(socket: &Path, screens: Vec<Screen>) -> Result<Self> {
        let (jobs, inbox): (Sender<Job>, Receiver<Job>) = mpsc::channel();
        let mut display: Display<State> = Display::new()?;
        let socket = ListeningSocket::bind_absolute(socket.into())?;
        let mut handle = display.handle();
        thread::spawn(move || {
            let mut state = State::default();
            handle.create_global::<State, WlCompositor, _>(5, ());
            handle.create_global::<State, WlShm, _>(1, ());
            // Qt doesn't start without a way to open windows.
            handle.create_global::<State, XdgWmBase, _>(1, ());
            handle.create_global::<State, WlSeat, _>(7, ());
            handle.create_global::<State, ExtIdleNotifierV1, _>(2, ());
            handle.create_global::<State, OrgKdeKwinDpmsManager, _>(1, ());
            handle.create_global::<State, KdeOutputDeviceRegistryV2, _>(26, ());
            handle.create_global::<State, KdeOutputManagementV2, _>(22, ());
            handle.create_global::<State, KdeExternalBrightnessV1, _>(3, ());
            for screen in screens {
                state.add(screen, &handle);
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
                if display.dispatch_clients(&mut state).is_err() || display.flush_clients().is_err() {
                    return;
                }
                thread::sleep(Duration::from_millis(1));
            }
        });
        Ok(Self(jobs))
    }

    /// Does this between two messages.
    pub fn with<T: Send + 'static>(&self, work: impl FnOnce(&mut State, &DisplayHandle) -> T + Send + 'static) -> T {
        let (sender, answer) = mpsc::channel();
        self.0.send(Box::new(move |state, handle| _ = sender.send(work(state, handle)))).expect("the compositor has ended");
        answer.recv().expect("the compositor has ended")
    }

    /// The user has done nothing for this long.
    pub fn away(&self, time: u32) {
        self.with(move |state, _| {
            let mut due: Vec<_> = state.idle.iter_mut().filter(|(t, o, happened)| *t <= time && !happened && o.is_alive()).collect();
            due.sort_by_key(|(t, ..)| *t);
            for (_, object, happened) in due {
                *happened = true;
                object.idled();
            }
        });
    }

    pub fn back(&self) {
        self.with(|state, _| {
            for (_, object, happened) in state.idle.iter_mut().filter(|(_, o, happened)| *happened && o.is_alive()) {
                *happened = false;
                object.resumed();
            }
        });
    }

    /// In milliseconds
    pub fn waits(&self) -> BTreeSet<u32> { self.with(|state, _| state.idle.iter().filter(|(t, o, _)| *t > 0 && o.is_alive()).map(|(t, ..)| *t).collect()) }

    pub fn screens(&self) -> Vec<(String, u32, u32)> { self.with(|state, _| state.screens.iter().map(|s| (s.name.clone(), s.brightness, s.dimming)).collect()) }

    pub fn add(&self, screen: Screen) { self.with(|state, handle| state.add(screen, handle)); }

    pub fn change(&self, name: &str, change: impl FnOnce(&mut Screen) + Send + 'static) {
        let name = name.to_owned();
        self.with(move |state, _| state.change(&name, change));
    }

    pub fn remove(&self, name: &str) {
        let name = name.to_owned();
        self.with(move |state, handle| {
            state.screens.retain(|s| s.name != name);
            for (_, device) in state.devices.extract_if(.., |(n, _)| *n == name) {
                device.removed();
            }
            if let Some(global) = state.globals.remove(&name) {
                handle.disable_global::<State>(global);
            }
            state.power.retain(|(n, _)| *n != name);
            state.modes.remove(&name);
        });
    }

    /// The compositor wants the lamps to be this bright.
    pub fn ask_lamps(&self, value: u32) { self.with(move |state, _| state.lamps.iter().filter(|(l, _)| l.is_alive()).for_each(|(l, _)| l.requested_brightness(value))); }

}

/// Those that have no requests, or none that matter here
macro_rules! silent {
    ($($kind:ty: $data:ty),*) => { $(
        impl Dispatch<$kind, $data> for State {
            fn request(_: &mut Self, _: &Client, _: &$kind, _: <$kind as Resource>::Request, _: &$data, _: &DisplayHandle, _: &mut DataInit<'_, Self>) {}
        }
    )* };
}
silent!(XdgWmBase: (), KdeOutputDeviceModeV2: (), WlOutput: String, KdeOutputDeviceRegistryV2: (), KdeOutputDeviceV2: String);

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
global!(ExtIdleNotifierV1: (), |_state, _handle, _object, data| ());
global!(OrgKdeKwinDpmsManager: (), |_state, _handle, _object, data| ());
global!(KdeOutputManagementV2: (), |_state, _handle, _object, data| ());
global!(KdeExternalBrightnessV1: (), |_state, _handle, _object, data| ());
global!(WlOutput: String, |_state, _handle, object, name| {
    object.geometry(0, 0, 300, 200, wl_output::Subpixel::Unknown, "Maker".into(), "Model".into(), wl_output::Transform::Normal);
    object.mode(wl_output::Mode::Current, 1920, 1080, 60_000);
    if object.version() >= 2 {
        object.scale(1);
    }
    if object.version() >= 4 {
        object.name(name.clone());
        object.description(name.clone());
    }
    if object.version() >= 2 {
        object.done();
    }
});
global!(KdeOutputDeviceRegistryV2: (), |state, handle, object, data| {
    for screen in state.screens.clone() {
        state.introduce(&object, &screen, handle);
    }
    state.registries.push(object);
});

impl Dispatch<WlCompositor, ()> for State {
    fn request(_: &mut Self, _: &Client, _: &WlCompositor, _: <WlCompositor as Resource>::Request, (): &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) { unreachable!("nobody opens a window") }
}
impl Dispatch<WlShm, ()> for State {
    fn request(_: &mut Self, _: &Client, _: &WlShm, _: <WlShm as Resource>::Request, (): &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) { unreachable!("nobody draws") }
}
impl Dispatch<WlSeat, ()> for State {
    fn request(_: &mut Self, _: &Client, _: &WlSeat, request: wl_seat::Request, (): &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) {
        assert!(matches!(request, wl_seat::Request::Release), "there's no keyboard");
    }
}

impl Dispatch<ExtIdleNotifierV1, ()> for State {
    fn request(state: &mut Self, _: &Client, _: &ExtIdleNotifierV1, request: ext_idle_notifier_v1::Request, (): &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        use ext_idle_notifier_v1::Request::{Destroy, GetIdleNotification, GetInputIdleNotification};
        let (id, timeout) = match request {
            GetIdleNotification { id, timeout, .. } => (id, timeout),
            // This one would go off during a film.
            GetInputIdleNotification { id, timeout, .. } => {
                state.log.push(format!("ignores films for {timeout}"));
                (id, timeout)
            }
            Destroy => return,
        };
        let object = init.init(id, ());
        if timeout == 0 {
            object.idled();
        }
        state.idle.push((timeout, object, timeout == 0));
    }
}
impl Dispatch<ExtIdleNotificationV1, ()> for State {
    fn request(state: &mut Self, _: &Client, object: &ExtIdleNotificationV1, _: ext_idle_notification_v1::Request, (): &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) { state.idle.retain(|(_, o, _)| o != object); }
}

impl Dispatch<OrgKdeKwinDpmsManager, ()> for State {
    fn request(state: &mut Self, _: &Client, _: &OrgKdeKwinDpmsManager, request: org_kde_kwin_dpms_manager::Request, (): &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        let org_kde_kwin_dpms_manager::Request::Get { id, output } = request;
        let name = output.data::<String>().cloned().unwrap_or_default();
        let object = init.init(id, name.clone());
        object.supported(1);
        object.mode(state.modes.get(&name).copied().unwrap_or_default());
        object.done();
        state.power.push((name, object));
    }
}
impl Dispatch<OrgKdeKwinDpms, String> for State {
    fn request(state: &mut Self, _: &Client, object: &OrgKdeKwinDpms, request: org_kde_kwin_dpms::Request, name: &String, _: &DisplayHandle, _: &mut DataInit<'_, Self>) {
        match request {
            org_kde_kwin_dpms::Request::Set { mode } => {
                state.log.push(format!("turns {name} to {mode}"));
                state.modes.insert(name.clone(), mode);
                for (_, object) in state.power.iter().filter(|(n, o)| n == name && o.is_alive()) {
                    object.mode(mode);
                    object.done();
                }
            }
            org_kde_kwin_dpms::Request::Release => state.power.retain(|(_, o)| o != object),
        }
    }
}

impl Dispatch<KdeOutputManagementV2, ()> for State {
    fn request(_: &mut Self, _: &Client, _: &KdeOutputManagementV2, request: kde_output_management_v2::Request, (): &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        if let kde_output_management_v2::Request::CreateConfiguration { id } = request {
            init.init(id, Changes::default());
        }
    }
}
impl Dispatch<KdeOutputConfigurationV2, Changes> for State {
    fn request(state: &mut Self, _: &Client, object: &KdeOutputConfigurationV2, request: kde_output_configuration_v2::Request, changes: &Changes, _: &DisplayHandle, _: &mut DataInit<'_, Self>) {
        use kde_output_configuration_v2::Request::{Apply, SetBrightness, SetDimming};
        let name = |device: &KdeOutputDeviceV2| device.data::<String>().cloned().unwrap_or_default();
        let mut changes = changes.lock().unwrap();
        match request {
            SetBrightness { outputdevice, brightness } => changes.push((name(&outputdevice), true, brightness)),
            SetDimming { outputdevice, multiplier } => changes.push((name(&outputdevice), false, multiplier)),
            Apply if state.refuses => object.failed(),
            Apply => {
                for (name, is_brightness, value) in changes.drain(..) {
                    state.change(&name, |s| *(if is_brightness { &mut s.brightness } else { &mut s.dimming }) = value);
                }
                object.applied();
            }
            _ => {}
        }
    }
}

impl Dispatch<KdeExternalBrightnessV1, ()> for State {
    fn request(state: &mut Self, _: &Client, _: &KdeExternalBrightnessV1, request: kde_external_brightness_v1::Request, (): &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        if let kde_external_brightness_v1::Request::CreateBrightnessControl { id } = request {
            state.lamps.push((init.init(id, ()), String::new()));
        }
    }
}
impl Dispatch<KdeExternalBrightnessDeviceV1, ()> for State {
    fn request(state: &mut Self, _: &Client, object: &KdeExternalBrightnessDeviceV1, request: kde_external_brightness_device_v1::Request, (): &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) {
        use kde_external_brightness_device_v1::Request::{Commit, Destroy, SetEdid, SetInternal, SetMaxBrightness, SetObservedBrightness, SetUsesDdcCi};
        let Some((_, words)) = state.lamps.iter_mut().find(|(l, _)| l == object) else { return };
        match request {
            SetInternal { internal } => words.push_str(&format!(" internal {internal}")),
            SetEdid { string } => words.push_str(&format!(" edid {string}")),
            SetMaxBrightness { value } => words.push_str(&format!(" max {value}")),
            SetObservedBrightness { value } => words.push_str(&format!(" now {value}")),
            SetUsesDdcCi { value } => words.push_str(&format!(" ddc {value}")),
            Commit => {
                let words = std::mem::take(words);
                state.log.push(format!("lamp:{words}"));
            }
            Destroy => state.lamps.retain(|(l, _)| l != object),
        }
    }
}
