// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A program that exists once per session, with the interfaces that KDE's programs expect from each other.
use anyhow::Result;
use async_io::Timer;
use futures_lite::future;
use serde::Serialize;
use std::collections::HashMap;
use std::io;
use std::marker::PhantomData;
use std::process::{self, Command, ExitStatus};
use std::time::Duration;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::message::Flags;
use zbus::object_server::Interface;
use zbus::zvariant::{DynamicType, OwnedValue};
use zbus::{Connection, Message, connection, interface};

type Options = HashMap<String, OwnedValue>;
/// Service, path and interface.
pub type Place<'a> = [&'a str; 3];
/// For answers that no person has to think about.
pub const SOON: Duration = Duration::from_secs(25);

struct Application;

#[interface(name = "org.freedesktop.Application")]
impl Application {
    fn activate(&self, _platform_data: Options) {}
    fn open(&self, _uris: Vec<String>, _platform_data: Options) {}
    fn activate_action(&self, _action_name: String, _parameter: Vec<OwnedValue>, _platform_data: Options) {}
}

struct Service;

#[interface(name = "org.kde.KDBusService")]
impl Service {
    /// What a second start of the same program would do.
    fn command_line(&self, _arguments: Vec<String>, _working_dir: String, _platform_data: Options) -> i32 { 0 }
}

struct Program {
    name: String,
}

/// `kquitapp6` ends programs through this.
#[interface(name = "org.qtproject.Qt.QCoreApplication")]
impl Program {
    #[zbus(property, name = "applicationName")]
    fn application_name(&self) -> &str { &self.name }

    #[zbus(name = "quit")]
    fn quit(&self) { process::exit(0) }
}

/// The part of systemd that looks after the session.
pub const SYSTEMD: Place = ["org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager"];

/// Everything happens on the thread that waits for `work`.
pub fn run<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    async_io::block_on(work)
}

/// The session's bus. The connection only works while `drive` runs.
pub async fn session() -> Result<Connection> { Ok(connection::Builder::session()?.internal_executor(false).build().await?) }

pub async fn system() -> Result<Connection> { Ok(connection::Builder::system()?.internal_executor(false).build().await?) }

pub async fn drive<T>(bus: &Connection, work: impl Future<Output = T>) -> T {
    let messages = async {
        loop {
            bus.executor().tick().await;
        }
    };
    future::or(work, messages).await
}

/// A program that hangs must not hold us up for good.
pub async fn ask(bus: &Connection, [service, path, interface]: Place<'_>, method: &str, what: &(impl Serialize + DynamicType)) -> zbus::Result<Message> {
    let late = async {
        Timer::after(SOON).await;
        Err(zbus::Error::Failure(format!("{service} doesn't answer")))
    };
    future::or(bus.call_method(Some(service), path, Some(interface), method, what), late).await
}

/// Without waiting for an answer, or for an error.
pub async fn tell(bus: &Connection, [service, path, interface]: Place<'_>, method: &str, what: &(impl Serialize + DynamicType)) -> zbus::Result<()> {
    let message = Message::method_call(path, method)?.destination(service)?.interface(interface)?.with_flags(Flags::NoReplyExpected)?.build(what)?;
    bus.send(&message).await
}

/// Start a program and wait for its end, but not for good. Everything else goes on meanwhile.
pub async fn wait(mut command: Command, limit: Duration) -> io::Result<ExitStatus> {
    let (sender, over) = async_channel::bounded(1);
    std::thread::spawn(move || sender.try_send(command.status()));
    let late = async {
        Timer::after(limit).await;
        Err(io::Error::new(io::ErrorKind::TimedOut, format!("still running after {} seconds", limit.as_secs())))
    };
    future::or(async { over.recv().await.unwrap_or_else(|e| Err(io::Error::other(e))) }, late).await
}

/// An object on the bus, for as long as somebody has this.
pub struct Offer<T: Interface> {
    bus: Connection,
    path: String,
    name: Option<&'static str>,
    kind: PhantomData<fn() -> T>,
}

impl<T: Interface> Offer<T> {
    pub async fn new(bus: &Connection, path: &str, object: T) -> zbus::Result<Self> {
        bus.object_server().at(path, object).await?;
        Ok(Self { bus: bus.clone(), path: path.into(), name: None, kind: PhantomData })
    }

    /// Others find it under this name. It fails if somebody else has that.
    pub async fn name(&mut self, name: &'static str) -> zbus::Result<()> {
        self.bus.request_name_with_flags(name, RequestNameFlags::DoNotQueue.into()).await?;
        self.keep(name);
        Ok(())
    }

    /// Gives this name back, too. We have it already.
    pub fn keep(&mut self, name: &'static str) { self.name = Some(name); }
}

impl<T: Interface> Drop for Offer<T> {
    fn drop(&mut self) {
        let (bus, path, name) = (self.bus.clone(), std::mem::take(&mut self.path), self.name);
        self.bus.executor().spawn(async move {
            if let Some(name) = name {
                let _ = bus.release_name(name).await;
            }
            let _ = bus.object_server().remove::<T, _>(path).await;
        }, "goodbye").detach();
    }
}

/// Take the name, once everything can be called. False if the program is running already.
pub async fn register(bus: &Connection, name: &str) -> Result<bool> {
    let objects = bus.object_server();
    let path = format!("/{}", name.replace('.', "/").replace('-', "_"));
    objects.at("/MainApplication", Program { name: name.rsplit('.').next().unwrap_or(name).into() }).await?;
    objects.at(&*path, Application).await?;
    objects.at(&*path, Service).await?;
    let reply = bus.request_name_with_flags(name, RequestNameFlags::DoNotQueue.into()).await;
    match reply {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => Ok(true),
        Ok(_) | Err(zbus::Error::NameTaken) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_waits_for_good() {
        let start = std::time::Instant::now();
        let ends = |script: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            async_io::block_on(wait(command, Duration::from_millis(500)))
        };
        assert_eq!(ends("exit 3").unwrap().code(), Some(3));
        assert_eq!(ends("exec sleep 3").unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(async_io::block_on(wait(Command::new("/no/program"), SOON)).is_err() && start.elapsed() < Duration::from_secs(3));
    }
}
