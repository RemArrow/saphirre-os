// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A connection to the compositor.
use anyhow::Result;
use async_io::Async;
use rustix::net::{Shutdown, shutdown};
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use wayland_client::backend::WaylandError;
use wayland_client::{Connection, EventQueue};

/// From the files that belong to our compositor
macro_rules! protocol {
    ($name:ident, $file:tt) => {
        #[allow(clippy::all, clippy::pedantic, dead_code, unused_imports, missing_docs)]
        pub mod $name {
            use wayland_client;
            use wayland_client::protocol::*;
            pub mod __interfaces {
                use wayland_client::protocol::__interfaces::*;
                wayland_scanner::generate_interfaces!($file);
            }
            use self::__interfaces::*;
            wayland_scanner::generate_client_code!($file);
        }
    };
}
protocol!(windows, "/usr/share/plasma-wayland-protocols/plasma-window-management.xml");
protocol!(screencast, "/usr/share/plasma-wayland-protocols/zkde-screencast-unstable-v1.xml");
protocol!(order, "/usr/share/plasma-wayland-protocols/kde-output-order-v1.xml");
protocol!(places, "/usr/share/wayland-protocols/unstable/xdg-output/xdg-output-unstable-v1.xml");

/// Ends a connection at once, whoever still has a part of it. The compositor then ends everything that it does for us.
pub struct End(OwnedFd);

impl Drop for End {
    fn drop(&mut self) { let _ = shutdown(&self.0, Shutdown::Both); }
}

/// What comes from there goes into a `T`.
pub struct Line<T> {
    connection: Connection,
    queue: EventQueue<T>,
    socket: Async<OwnedFd>,
}

impl<T: 'static> Line<T> {
    pub fn new(connection: Connection, queue: EventQueue<T>) -> Result<Self> {
        let socket = Async::new_nonblocking(connection.backend().poll_fd().try_clone_to_owned()?)?;
        Ok(Self { connection, queue, socket })
    }

    pub fn connection(&self) -> &Connection { &self.connection }

    pub fn queue(&self) -> &EventQueue<T> { &self.queue }

    pub fn end(&self) -> Result<End> { Ok(End(self.socket.get_ref().try_clone()?)) }

    /// Waits until something has come.
    pub async fn next(&mut self, all: &mut T) -> Result<()> {
        loop {
            if self.queue.dispatch_pending(all)? > 0 {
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
}
