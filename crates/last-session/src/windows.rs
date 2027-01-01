// SPDX-FileCopyrightText: 2023 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later AND GPL-3.0-or-later

//! Asks the compositor which windows there are.
use anyhow::{Context, Result};
use wayland_client::backend::ObjectId;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_registry::WlRegistry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};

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
use protocol::org_kde_plasma_window_management::{self, OrgKdePlasmaWindowManagement};

/// Since this one, windows say what they are called in X11. What came later is about other things.
const VERSION: u32 = 16;

#[derive(Default)]
pub struct Window {
    /// What the program calls itself. It should be the name of its entry in the menu.
    pub program: String,
    /// The same as X11 knows it
    pub class: String,
    pub process: u32,
    /// When everything about it had come. Before that, there is no window for KDE's either.
    place: Option<usize>,
}

#[derive(Default)]
struct All {
    windows: Vec<(ObjectId, Window)>,
    count: usize,
}

impl Dispatch<WlRegistry, GlobalListContents> for All {
    fn event(_: &mut Self, _: &WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<OrgKdePlasmaWindowManagement, ()> for All {
    fn event(all: &mut Self, manager: &OrgKdePlasmaWindowManagement, event: org_kde_plasma_window_management::Event, (): &(), _: &Connection, queue: &QueueHandle<Self>) {
        if let org_kde_plasma_window_management::Event::WindowWithUuid { uuid, .. } = event {
            all.windows.push((manager.get_window_by_uuid(uuid, queue, ()).id(), Window::default()));
        }
    }
}

impl Dispatch<OrgKdePlasmaWindow, ()> for All {
    fn event(all: &mut Self, object: &OrgKdePlasmaWindow, event: org_kde_plasma_window::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        use org_kde_plasma_window::Event;
        let Some(n) = all.windows.iter().position(|(id, _)| *id == object.id()) else { return };
        let window = &mut all.windows[n].1;
        match event {
            Event::AppIdChanged { app_id } => window.program = app_id,
            Event::ResourceNameChanged { resource_name } => window.class = resource_name,
            Event::PidChanged { pid } => window.process = pid,
            Event::InitialState if window.place.is_none() => {
                window.place = Some(all.count);
                all.count += 1;
            }
            Event::Unmapped => _ = all.windows.remove(n),
            _ => {}
        }
    }
}

/// All windows, in the order in which they came
pub fn all() -> Result<Vec<Window>> {
    let connection = Connection::connect_to_env().context("no compositor")?;
    let (globals, mut queue) = registry_queue_init::<All>(&connection)?;
    let mut all = All::default();
    match globals.bind::<OrgKdePlasmaWindowManagement, _, _>(&queue.handle(), 1..=VERSION, ()) {
        Ok(_) => {}
        // Then KDE's takes it that there are none.
        Err(e) => eprintln!("The compositor doesn't tell which windows there are: {e}"),
    }
    // First come their names, then what they are.
    queue.roundtrip(&mut all)?;
    queue.roundtrip(&mut all)?;
    let mut all: Vec<_> = all.windows.into_iter().map(|(_, w)| w).filter(|w| w.place.is_some()).collect();
    all.sort_by_key(|w| w.place);
    Ok(all)
}
