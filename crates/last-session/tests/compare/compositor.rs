// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A compositor that only talks about the windows that a test gives it.
use anyhow::Result;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Sender, TryRecvError, channel};
use std::thread;
use std::time::Duration;
use wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use wayland_server::protocol::{wl_compositor::WlCompositor, wl_output, wl_output::WlOutput, wl_seat, wl_seat::WlSeat, wl_shm, wl_shm::WlShm};
use wayland_server::{Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New, Resource};

macro_rules! protocol {
    ($name:ident $file:literal) => {
        #[allow(clippy::all, clippy::pedantic, dead_code, unused_imports, missing_docs)]
        mod $name {
            use wayland_server;
            use wayland_server::protocol::*;
            pub mod __interfaces {
                use wayland_server::protocol::__interfaces::*;
                wayland_scanner::generate_interfaces!($file);
            }
            use self::__interfaces::*;
            wayland_scanner::generate_server_code!($file);
        }
    };
}
protocol!(shell "/usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml");
protocol!(windows "/usr/share/plasma-wayland-protocols/plasma-window-management.xml");
use shell::xdg_wm_base::XdgWmBase;
use windows::org_kde_plasma_stacking_order::OrgKdePlasmaStackingOrder;
use windows::org_kde_plasma_window::{self, OrgKdePlasmaWindow};
use windows::org_kde_plasma_window_management::{self, OrgKdePlasmaWindowManagement};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fate {
    #[default]
    Stays,
    /// It is known by another name first.
    Changes,
    /// It goes while somebody asks for it, before or after everything about it is known.
    Goes,
    GoesLater,
    /// Not everything about it comes.
    IsUnknown,
}

#[derive(Clone, Debug, Default)]
pub struct Window {
    pub program: String,
    pub class: String,
    pub process: u32,
    pub fate: Fate,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub windows: Vec<Window>,
    /// Of what it says about windows. It says nothing with 0.
    pub version: u32,
    /// Lets everybody in, and never says a word.
    pub is_mute: bool,
    /// Lists that have to end. That takes the object away, so it can't be done where it is made.
    pub lists: Vec<OrgKdePlasmaStackingOrder>,
}

/// It ends with this.
pub struct Compositor(#[allow(dead_code)] Sender<()>);

struct Nobody;

impl ClientData for Nobody {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

impl Compositor {
    pub fn open(socket: &Path, mut state: State) -> Result<Self> {
        let (end, ended) = channel();
        let mut display: Display<State> = Display::new()?;
        let socket = ListeningSocket::bind_absolute(socket.into())?;
        let mut handle = display.handle();
        thread::spawn(move || {
            // Qt doesn't start without a way to open windows.
            handle.create_global::<State, WlCompositor, _>(5, ());
            handle.create_global::<State, WlShm, _>(1, ());
            handle.create_global::<State, XdgWmBase, _>(1, ());
            handle.create_global::<State, WlSeat, _>(7, ());
            handle.create_global::<State, WlOutput, _>(4, ());
            if state.version > 0 {
                handle.create_global::<State, OrgKdePlasmaWindowManagement, _>(state.version, ());
            }
            while ended.try_recv() == Err(TryRecvError::Empty) {
                while let Ok(Some(client)) = socket.accept() {
                    _ = handle.insert_client(client, Arc::new(Nobody));
                }
                if !state.is_mute {
                    let heard = display.dispatch_clients(&mut state);
                    state.lists.drain(..).for_each(|l| l.done());
                    if heard.is_err() || display.flush_clients().is_err() {
                        return;
                    }
                }
                thread::sleep(Duration::from_micros(200));
            }
        });
        Ok(Self(end))
    }
}

/// Those that have no requests, or none that matter here
macro_rules! silent {
    ($($kind:ty),*) => { $(
        impl Dispatch<$kind, ()> for State {
            fn request(_: &mut Self, _: &Client, _: &$kind, _: <$kind as Resource>::Request, (): &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) {}
        }
    )* };
}
silent!(XdgWmBase, WlOutput, WlSeat, WlShm, WlCompositor, OrgKdePlasmaWindow, OrgKdePlasmaStackingOrder);

macro_rules! global {
    ($kind:ty, |$state:ident, $object:ident| $work:expr) => {
        impl GlobalDispatch<$kind, ()> for State {
            fn bind($state: &mut Self, _: &DisplayHandle, _: &Client, new: New<$kind>, (): &(), init: &mut DataInit<'_, Self>) {
                let $object = init.init(new, ());
                let () = $work;
            }
        }
    };
}
global!(WlCompositor, |_state, _object| ());
global!(XdgWmBase, |_state, _object| ());
global!(WlShm, |_state, object| object.format(wl_shm::Format::Argb8888));
global!(WlSeat, |_state, object| object.capabilities(wl_seat::Capability::empty()));
global!(WlOutput, |_state, object| {
    object.geometry(0, 0, 300, 200, wl_output::Subpixel::Unknown, "Maker".into(), "Model".into(), wl_output::Transform::Normal);
    object.mode(wl_output::Mode::Current, 1920, 1080, 60_000);
    object.scale(1);
    if object.version() >= 4 {
        object.name("one".into());
    }
    object.done();
});
global!(OrgKdePlasmaWindowManagement, |state, object| {
    for n in 0..state.windows.len() {
        object.window(n as u32 + 1);
        if object.version() >= 13 {
            object.window_with_uuid(n as u32 + 1, n.to_string());
        }
    }
});

impl Dispatch<OrgKdePlasmaWindowManagement, ()> for State {
    fn request(state: &mut Self, _: &Client, _: &OrgKdePlasmaWindowManagement, request: org_kde_plasma_window_management::Request, (): &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        use org_kde_plasma_window_management::Request;
        match request {
            Request::GetWindowByUuid { id, internal_window_uuid: name } => {
                let object = init.init(id, ());
                match name.parse().ok().and_then(|n: usize| state.windows.get(n)) {
                    Some(window) => tell(&object, window),
                    None => object.unmapped(),
                }
            }
            Request::GetStackingOrder { stacking_order } => {
                let object = init.init(stacking_order, ());
                (0..state.windows.len()).for_each(|n| object.window(n.to_string()));
                state.lists.push(object);
            }
            Request::GetWindow { id, .. } => _ = init.init(id, ()),
            _ => {}
        }
    }
}

fn tell(object: &OrgKdePlasmaWindow, window: &Window) {
    if window.fate == Fate::Goes {
        return object.unmapped();
    }
    object.title_changed("A window".into());
    object.app_id_changed(if window.fate == Fate::Changes { "before".into() } else { window.program.clone() });
    object.state_changed(1);
    object.pid_changed(window.process);
    if object.version() >= org_kde_plasma_window::EVT_RESOURCE_NAME_CHANGED_SINCE {
        object.resource_name_changed(window.class.clone());
    }
    if window.fate != Fate::IsUnknown {
        object.initial_state();
    }
    match window.fate {
        Fate::Changes => object.app_id_changed(window.program.clone()),
        Fate::GoesLater => object.unmapped(),
        _ => {}
    }
}
