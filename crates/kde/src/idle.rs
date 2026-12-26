// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hear when nobody has touched anything for a while.
use anyhow::{Context, Result};
use async_io::Async;
use notify::ext_idle_notification_v1::{self, ExtIdleNotificationV1};
use notify::ext_idle_notifier_v1::ExtIdleNotifierV1;
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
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

#[derive(Default)]
struct News(Option<bool>);

pub struct Idle {
    connection: Connection,
    queue: EventQueue<News>,
    socket: Async<OwnedFd>,
    news: News,
}

fn ask(time: Duration) -> Result<(Connection, EventQueue<News>)> {
    let connection = Connection::connect_to_env().context("no compositor")?;
    let (globals, queue) = registry_queue_init::<News>(&connection)?;
    let handle = queue.handle();
    let (seat, notifier): (WlSeat, ExtIdleNotifierV1) = (globals.bind(&handle, 1..=1, ())?, globals.bind(&handle, 1..=1, ())?);
    notifier.get_idle_notification(time.as_millis().try_into().unwrap_or(u32::MAX), &seat, &handle, ());
    connection.flush()?;
    Ok((connection, queue))
}

impl Idle {
    /// The time counts from now on.
    pub async fn new(time: Duration) -> Result<Self> {
        // The compositor may be busy, and the others in this program aren't.
        let (connection, queue) = blocking::unblock(move || ask(time)).await?;
        let socket = Async::new_nonblocking(connection.backend().poll_fd().try_clone_to_owned()?)?;
        Ok(Self { connection, queue, socket, news: News::default() })
    }

    /// The next time that it changes: true if nobody has touched anything for so long, and false when somebody is back
    pub async fn next(&mut self) -> Result<bool> {
        loop {
            self.queue.dispatch_pending(&mut self.news)?;
            if let Some(is_idle) = self.news.0.take() {
                return Ok(is_idle);
            }
            self.connection.flush()?;
            let Some(read) = self.queue.prepare_read() else { continue };
            self.socket.readable().await?;
            match read.read() {
                Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
                other => _ = other?,
            }
        }
    }
}

/// Until nobody has touched anything for so long. The time counts from now on.
pub async fn wait(time: Duration) -> Result<()> {
    let mut idle = Idle::new(time).await?;
    while !idle.next().await? {}
    Ok(())
}

impl Dispatch<ExtIdleNotificationV1, ()> for News {
    fn event(news: &mut Self, _: &ExtIdleNotificationV1, event: ext_idle_notification_v1::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            ext_idle_notification_v1::Event::Idled => news.0 = Some(true),
            ext_idle_notification_v1::Event::Resumed => news.0 = Some(false),
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for News {
    fn event(_: &mut Self, _: &WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

delegate_noop!(News: ignore WlSeat);
delegate_noop!(News: ExtIdleNotifierV1);
