// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A program that exists once per session, with the interfaces that KDE's programs expect from each other.
use anyhow::Result;
use futures_lite::future;
use std::collections::HashMap;
use std::process;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::zvariant::OwnedValue;
use zbus::{Connection, connection, interface};

type Options = HashMap<String, OwnedValue>;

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
