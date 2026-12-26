// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Wait until nobody has touched anything for a while.
use anyhow::{Context, Result};
use async_io::Async;
use notify::ext_idle_notification_v1::{self, ExtIdleNotificationV1};
use notify::ext_idle_notifier_v1::ExtIdleNotifierV1;
use std::io::ErrorKind;
use std::time::Duration;
use wayland_client::backend::WaylandError;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, delegate_noop};

#[allow(clippy::all, clippy::pedantic, dead_code, unused_imports, missing_docs)]
mod notify {
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("/usr/share/wayland-protocols/staging/ext-idle-notify/ext-idle-notify-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("/usr/share/wayland-protocols/staging/ext-idle-notify/ext-idle-notify-v1.xml");
}

struct IsIdle(bool);

fn ask(time: Duration) -> Result<(Connection, EventQueue<IsIdle>)> {
    let connection = Connection::connect_to_env().context("no compositor")?;
    let (globals, queue) = registry_queue_init::<IsIdle>(&connection)?;
    let handle = queue.handle();
    let (seat, notifier): (WlSeat, ExtIdleNotifierV1) = (globals.bind(&handle, 1..=1, ())?, globals.bind(&handle, 1..=1, ())?);
    notifier.get_idle_notification(time.as_millis().try_into().unwrap_or(u32::MAX), &seat, &handle, ());
    connection.flush()?;
    Ok((connection, queue))
}

/// The time counts from now on.
pub async fn wait(time: Duration) -> Result<()> {
    // The compositor may be busy, and the other modules aren't.
    let (connection, mut queue) = blocking::unblock(move || ask(time)).await?;
    let socket = Async::new_nonblocking(connection.backend().poll_fd().try_clone_to_owned()?)?;
    let mut state = IsIdle(false);
    loop {
        queue.dispatch_pending(&mut state)?;
        if state.0 {
            return Ok(());
        }
        let Some(read) = queue.prepare_read() else { continue };
        socket.readable().await?;
        match read.read() {
            Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
            other => _ = other?,
        }
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for IsIdle {
    fn event(state: &mut Self, _: &ExtIdleNotificationV1, event: ext_idle_notification_v1::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        state.0 |= matches!(event, ext_idle_notification_v1::Event::Idled);
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for IsIdle {
    fn event(_: &mut Self, _: &WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

delegate_noop!(IsIdle: ignore WlSeat);
delegate_noop!(IsIdle: ExtIdleNotifierV1);
