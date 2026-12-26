// SPDX-FileCopyrightText: 2015 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What KDE's programs need together for files in the network. The bus starts this when somebody needs it, in place of
//! KDE's kiod6. That one still looks after phones (crates/guests).
mod address;
mod cache;
mod passwords;
mod rules;
mod uploads;
mod words;

use anyhow::{Result, bail, ensure};
use async_io::Timer;
use async_signal::{Signal, Signals};
use futures_lite::{StreamExt, future};
use passwords::Passwords;
use rules::Rules;
use saphirre_kde::{config, service};
use std::time::Duration;
use uploads::Uploads;
use zbus::Connection;
use zbus::fdo::DBusProxy;

/// For settings that still have to be written at the end
const PATIENCE: Duration = Duration::from_secs(5);

async fn work(bus: &Connection) -> Result<()> {
    let mut lost = service::flow(bus, DBusProxy::new(bus).await?.receive_name_lost().await?);
    let mut signals = Signals::new([Signal::Term, Signal::Int, Signal::Hup])?;
    let uploads = Uploads::new(bus);
    let all = bus.object_server();
    all.at(passwords::PATH, Passwords::new(bus)).await?;
    all.at(rules::PATH, Rules).await?;
    all.at(uploads::PATH, uploads.clone()).await?;
    for name in [passwords::NAME, rules::NAME, uploads::NAME] {
        ensure!(service::register(bus, name).await?, "somebody else is {name}");
    }
    bus.executor().spawn(async {
        if let Err(e) = rules::tidy().await {
            eprintln!("old exceptions for certificates: {e:#}");
        }
    }, "old exceptions for certificates").detach();
    let lost = async {
        while let Some(name) = lost.next().await {
            if let Ok(name) = name.args() {
                bail!("somebody else is {} now", name.name());
            }
        }
        bail!("the bus is gone")
    };
    let over = async {
        signals.next().await;
        Ok(())
    };
    let result = future::or(lost, over).await;
    uploads.end();
    future::or(config::written(), async { _ = Timer::after(PATIENCE).await }).await;
    result
}

fn main() -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus)).await
    })
}
