// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which screens are plugged in. The compositor also tells about those that are switched off.
use anyhow::{Context, Result};
use async_io::{Async, Timer};
use futures_lite::future::{self, FutureExt};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use std::time::Duration;
use wayland_client::backend::{ObjectId, WaylandError};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_registry::WlRegistry};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child};

#[allow(clippy::all, clippy::pedantic, dead_code, unused_imports, missing_docs)]
mod device {
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("/usr/share/plasma-wayland-protocols/kde-output-device-v2.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("/usr/share/plasma-wayland-protocols/kde-output-device-v2.xml");
}
use device::kde_output_device_mode_v2::{self, KdeOutputDeviceModeV2};
use device::kde_output_device_registry_v2::{self, KdeOutputDeviceRegistryV2};
use device::kde_output_device_v2::{self, KdeOutputDeviceV2};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    pub id: String,
    /// Of the socket, such as `eDP-1`
    name: String,
    is_known: bool,
}

impl Screen {
    /// One that people plug in and out
    pub fn is_external(&self) -> bool { !["eDP-", "LVDS-", "DSI-", "Virtual-"].iter().any(|kind| self.name.starts_with(kind)) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Come(Screen),
    Gone(Screen),
}

#[derive(Default)]
struct State {
    screens: HashMap<ObjectId, Screen>,
    news: Vec<News>,
}

pub struct Screens {
    connection: Connection,
    socket: Async<OwnedFd>,
    queue: EventQueue<State>,
    state: State,
}

impl Screens {
    fn open() -> Result<Self> {
        let connection = Connection::connect_to_env().context("no compositor")?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let _: KdeOutputDeviceRegistryV2 = globals.bind(&queue.handle(), 21..=26, ())?;
        let mut state = State::default();
        // The screens come with the first answer, and what they're like with the second.
        for _ in 0..2 {
            queue.roundtrip(&mut state)?;
        }
        state.news.clear();
        let socket = Async::new_nonblocking(connection.backend().poll_fd().try_clone_to_owned()?)?;
        Ok(Self { connection, socket, queue, state })
    }

    /// The compositor may be busy, and the other modules aren't.
    pub async fn new() -> Result<Self> { blocking::unblock(Self::open).await }

    pub fn count(&self) -> usize { self.state.screens.len() }

    /// Several can happen at once. It can be given up at any time.
    pub async fn next(&mut self) -> Result<Vec<News>> {
        loop {
            self.queue.dispatch_pending(&mut self.state)?;
            self.connection.flush()?;
            if !self.state.news.is_empty() {
                return Ok(std::mem::take(&mut self.state.news));
            }
            let Some(read) = self.queue.prepare_read() else { continue };
            self.socket.readable().await?;
            match read.read() {
                Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
                other => _ = other?,
            }
        }
    }
}

/// Looks for a compositor again when there is none any more.
pub struct Monitor {
    screens: Option<Screens>,
    opening: Option<future::Boxed<Result<Screens>>>,
    wait: Duration,
}

const SHORT: Duration = Duration::from_secs(1);
const LONG: Duration = Duration::from_mins(1);

impl Monitor {
    pub fn new() -> Self { Self { screens: None, opening: None, wait: Duration::ZERO } }

    pub fn count(&self) -> usize { self.screens.as_ref().map_or(0, Screens::count) }

    /// Without any news, everything can be different now. It can be given up at any time.
    pub async fn next(&mut self) -> Vec<News> {
        loop {
            if let Some(screens) = &mut self.screens {
                match screens.next().await {
                    Ok(news) => return news,
                    Err(e) => eprintln!("the compositor is gone: {e:#}"),
                }
                (self.screens, self.wait) = (None, SHORT);
                return Vec::new();
            }
            let wait = self.wait;
            let opening = self.opening.get_or_insert_with(|| async move {
                Timer::after(wait).await;
                Screens::new().await
            }.boxed());
            let new = opening.await;
            self.opening = None;
            match new {
                Ok(screens) => {
                    self.screens = Some(screens);
                    return Vec::new();
                }
                Err(e) => {
                    if wait.is_zero() {
                        eprintln!("nobody says which screens there are: {e:#}");
                    }
                    self.wait = (wait * 2).clamp(SHORT, LONG);
                }
            }
        }
    }
}

impl Dispatch<KdeOutputDeviceRegistryV2, ()> for State {
    fn event(state: &mut Self, _: &KdeOutputDeviceRegistryV2, event: kde_output_device_registry_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        if let kde_output_device_registry_v2::Event::Output { output } = event {
            state.screens.insert(output.id(), Screen::default());
        }
    }

    event_created_child!(State, KdeOutputDeviceRegistryV2, [kde_output_device_registry_v2::EVT_OUTPUT_OPCODE => (KdeOutputDeviceV2, ())]);
}

impl Dispatch<KdeOutputDeviceV2, ()> for State {
    fn event(state: &mut Self, device: &KdeOutputDeviceV2, event: kde_output_device_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        use kde_output_device_v2::Event as E;
        let Some(screen) = state.screens.get_mut(&device.id()) else { return };
        match event {
            E::Uuid { uuid } => screen.id = uuid,
            E::Name { name } => screen.name = name,
            E::Done if !screen.is_known => {
                screen.is_known = true;
                state.news.push(News::Come(screen.clone()));
            }
            E::Removed => {
                device.release();
                let screen = state.screens.remove(&device.id());
                state.news.extend(screen.filter(|s| s.is_known).map(News::Gone));
            }
            _ => {}
        }
    }

    event_created_child!(State, KdeOutputDeviceV2, [kde_output_device_v2::EVT_MODE_OPCODE => (KdeOutputDeviceModeV2, ())]);
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<KdeOutputDeviceModeV2, ()> for State {
    fn event(_: &mut Self, mode: &KdeOutputDeviceModeV2, event: kde_output_device_mode_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        if matches!(event, kde_output_device_mode_v2::Event::Removed) && mode.version() >= kde_output_device_mode_v2::REQ_RELEASE_SINCE {
            mode.release();
        }
    }
}
