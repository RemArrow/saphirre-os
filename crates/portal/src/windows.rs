// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the compositor knows: which programs have windows, and how many screens there are.
use anyhow::Result;
use async_io::Async;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use wayland_client::backend::{ObjectId, WaylandError};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_registry::WlRegistry};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};

/// From the files that belong to our compositor
#[allow(clippy::all, clippy::pedantic, dead_code, unused_imports, missing_docs)]
mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("/usr/share/plasma-wayland-protocols/plasma-window-management.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("/usr/share/plasma-wayland-protocols/plasma-window-management.xml");
}
use protocol::org_kde_plasma_window::{self, OrgKdePlasmaWindow};
use protocol::org_kde_plasma_window_management::{self, OrgKdePlasmaWindowManagement, State};

/// Windows have a name of their own since this one. Before, they had numbers.
const NAMES: u32 = 13;

#[derive(Default)]
struct Window {
    program: String,
    process: u32,
    is_active: bool,
    /// Everything about it has come.
    is_known: bool,
}

#[derive(Default)]
struct All(HashMap<ObjectId, (OrgKdePlasmaWindow, Window)>);

impl Dispatch<WlRegistry, GlobalListContents> for All {
    fn event(_: &mut Self, _: &WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<OrgKdePlasmaWindowManagement, ()> for All {
    fn event(all: &mut Self, manager: &OrgKdePlasmaWindowManagement, event: org_kde_plasma_window_management::Event, _: &(), _: &Connection, queue: &QueueHandle<Self>) {
        if let org_kde_plasma_window_management::Event::WindowWithUuid { uuid, .. } = event {
            let window = manager.get_window_by_uuid(uuid, queue, ());
            all.0.insert(window.id(), (window, Window::default()));
        }
    }
}

impl Dispatch<OrgKdePlasmaWindow, ()> for All {
    fn event(all: &mut Self, object: &OrgKdePlasmaWindow, event: org_kde_plasma_window::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use org_kde_plasma_window::Event;
        let Some((_, window)) = all.0.get_mut(&object.id()) else { return };
        match event {
            Event::AppIdChanged { app_id } => window.program = app_id,
            Event::PidChanged { pid } => window.process = pid,
            Event::StateChanged { flags } => window.is_active = flags & u32::from(State::Active) != 0,
            Event::InitialState => window.is_known = true,
            Event::Unmapped => {
                object.destroy();
                all.0.remove(&object.id());
            }
            _ => {}
        }
    }
}

/// The name of a program that runs in a sandbox
fn name(info: &str) -> Option<String> {
    let inside = info.lines().skip_while(|l| l.trim() != "[Application]").skip(1).take_while(|l| !l.trim_start().starts_with('['));
    inside.filter_map(|l| l.split_once('=')).find(|(key, _)| key.trim() == "name").map(|(_, name)| name.trim().to_owned())
}

fn sandboxed(process: u32) -> Option<String> { name(&fs::read_to_string(format!("/proc/{process}/root/.flatpak-info")).ok()?) }

/// How many screens there are. Without a compositor that answers, there is one that nobody sees.
pub fn screens() -> u32 {
    let count = || {
        let (globals, _) = registry_queue_init::<All>(&Connection::connect_to_env().ok()?).ok()?;
        Some(globals.contents().with_list(|all| all.iter().filter(|g| g.interface == "wl_output").count() as u32))
    };
    count().unwrap_or_default().max(1)
}

pub struct Windows {
    connection: Connection,
    queue: EventQueue<All>,
    socket: Async<OwnedFd>,
    all: All,
}

impl Windows {
    /// All that there are. This waits for the compositor.
    pub fn new() -> Result<Self> {
        let connection = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<All>(&connection)?;
        let _: OrgKdePlasmaWindowManagement = globals.bind(&queue.handle(), NAMES..=NAMES, ())?;
        let mut all = All::default();
        // First come their names, then what they are.
        queue.roundtrip(&mut all)?;
        queue.roundtrip(&mut all)?;
        let socket = Async::new_nonblocking(connection.backend().poll_fd().try_clone_to_owned()?)?;
        Ok(Self { connection, queue, socket, all })
    }

    /// Waits until something about them is new.
    pub async fn next(&mut self) -> Result<()> {
        loop {
            if self.queue.dispatch_pending(&mut self.all)? > 0 {
                return Ok(self.connection.flush()?);
            }
            self.connection.flush()?;
            if let Some(guard) = self.queue.prepare_read() {
                self.socket.readable().await?;
                match guard.read() {
                    Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
                    other => _ = other?,
                }
            }
        }
    }

    /// Programs with windows, and whether one of these is the active one. In a sandbox, programs have the name of the sandbox.
    pub fn programs(&self) -> BTreeMap<String, bool> {
        let mut all = BTreeMap::new();
        for (_, window) in self.all.0.values().filter(|(_, w)| w.is_known) {
            *all.entry(sandboxed(window.process).unwrap_or_else(|| window.program.clone())).or_default() |= window.is_active;
        }
        all
    }

    /// Programs in a sandbox that have windows
    pub fn sandboxed(&self) -> Vec<String> {
        let mut all: Vec<_> = self.all.0.values().filter(|(_, w)| w.is_known).filter_map(|(_, w)| sandboxed(w.process)).collect();
        all.sort();
        all.dedup();
        all
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn who_is_inside() {
        assert_eq!(super::name("[Application]\nname=org.a.B\nruntime=x\n\n[Instance]\nname=c\n").as_deref(), Some("org.a.B"));
        assert_eq!(super::name("[Instance]\nname=c\n"), None);
        assert_eq!(super::name("[Application]\nruntime=x\n[Instance]\nname=c\n"), None);
    }
}
