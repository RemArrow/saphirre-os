// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls for a module that isn't there yet don't get further than this: somebody can start it first. In KDE's daemon, Qt
//! shows it every message. Here, whoever reads the messages from the bus leaves some out.
use crate::locked;
use anyhow::{Result, bail};
use async_channel::{Receiver, Sender};
use async_io::Async;
use std::collections::BTreeSet;
use std::io;
use std::os::fd::OwnedFd;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::sync::{Arc, Mutex};
use zbus::address::transport::{Transport, UnixSocket};
use zbus::connection::socket::{BoxedSplit, ReadHalf, Split};
use zbus::conn::AuthMechanism;
use zbus::fdo::ConnectionCredentials;
use zbus::message::{Message, Type};
use zbus::{Address, Connection, connection};

/// Modules that others can call
#[derive(Clone, Debug, Default)]
pub struct Open(Arc<Mutex<BTreeSet<&'static str>>>);

impl Open {
    pub fn set(&self, module: &'static str, is_open: bool) {
        let mut all = locked(&self.0);
        if is_open { all.insert(module); } else { all.remove(module); }
    }

    fn has(&self, module: &str) -> bool { locked(&self.0).contains(module) }
}

/// The module that somebody calls with this
pub fn module(path: &str) -> Option<&str> { path.strip_prefix("/modules/")?.split('/').next().filter(|n| !n.is_empty()) }

#[derive(Debug)]
struct Gate {
    bus: Box<dyn ReadHalf>,
    open: Open,
    others: Sender<Message>,
}

impl Gate {
    fn lets_in(&self, message: &Message) -> bool {
        message.message_type() != Type::MethodCall || message.header().path().and_then(|p| module(p)).is_none_or(|m| self.open.has(m))
    }
}

#[async_trait::async_trait]
impl ReadHalf for Gate {
    async fn receive_message(&mut self, number: u64, bytes: &mut Vec<u8>, files: &mut Vec<OwnedFd>) -> zbus::Result<Message> {
        loop {
            let message = self.bus.receive_message(number, bytes, files).await?;
            if self.lets_in(&message) {
                return Ok(message);
            }
            let _ = self.others.try_send(message);
        }
    }

    async fn recvmsg(&mut self, to: &mut [u8]) -> io::Result<(usize, Vec<OwnedFd>)> { self.bus.recvmsg(to).await }

    fn can_pass_unix_fd(&self) -> bool { self.bus.can_pass_unix_fd() }

    async fn peer_credentials(&mut self) -> io::Result<ConnectionCredentials> { self.bus.peer_credentials().await }

    fn auth_mechanism(&self) -> AuthMechanism { self.bus.auth_mechanism() }
}

/// The session's bus, like `service::session`. Also calls for modules that aren't `Open`.
pub async fn session() -> Result<(Connection, Open, Receiver<Message>)> {
    let address = Address::session()?;
    let Transport::Unix(place) = address.transport() else { bail!("the session's bus isn't on this computer") };
    let stream = match place.path() {
        UnixSocket::File(path) => UnixStream::connect(path)?,
        UnixSocket::Abstract(name) => UnixStream::connect_addr(&SocketAddr::from_abstract_name(name.as_bytes())?)?,
        _ => bail!("there is no session's bus yet"),
    };
    let (open, (others, calls)) = (Open::default(), async_channel::unbounded());
    let (read, write) = BoxedSplit::from(Async::new(stream)?).take();
    let gate: Box<dyn ReadHalf> = Box::new(Gate { bus: read, open: open.clone(), others });
    let bus = connection::Builder::socket(Split::new(gate, write)).internal_executor(false).build().await?;
    Ok((bus, open, calls))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_called() {
        assert_eq!(["/modules/a", "/modules/a/b/c", "/modules/", "/modules", "/kded", "/x/modules/a"].map(module), [Some("a"), Some("a"), None, None, None, None]);
    }
}
