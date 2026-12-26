// SPDX-FileCopyrightText: 2019 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Starts the login screen and waits until it has to go, in place of KDE's `startplasma-login-wayland`. It's a small desktop
//! of its own: systemd starts a compositor, the window for the password, and the wallpaper.
use crate::desktop::{add_keyboard, begin, give, systemd};
use crate::environment::{Environment, Places};
use crate::defaults;
use anyhow::{Context, Result, bail};
use async_channel::Receiver;
use async_io::Timer;
use futures_lite::{FutureExt, StreamExt};
use saphirre_kde::bus::{Properties, text};
use saphirre_kde::service::{self, SYSTEMD};
use std::fs;
use std::time::Duration;
use zbus::message::Type;
use zbus::zvariant::OwnedObjectPath;
use zbus::{Connection, MatchRule};

const SCREEN: &str = "plasma-login-wayland.target";
const COMPOSITOR: &str = "plasma-login-kwin_wayland.service";
/// The next compositor can only have the screen when this one is gone. After this time, we're killed.
const PATIENCE: Duration = Duration::from_secs(4);

/// Fails when the screen is gone and nobody has asked for that. Then another one has to come.
async fn show(bus: &Connection) -> Result<()> {
    // One that has crashed a few times has another chance.
    systemd(bus, "ResetFailed", &()).await;
    let started = begin(bus, SCREEN).await?;
    let late = async {
        // systemd gives the compositor 90 seconds.
        Timer::after(Duration::from_secs(100)).await;
        bail!("{SCREEN} doesn't start")
    };
    started.or(late).await?;
    let unit: OwnedObjectPath = service::ask(bus, SYSTEMD, "GetUnit", &SCREEN).await?.body().deserialize()?;
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(SYSTEMD[0])?.path(&unit)?.interface("org.freedesktop.DBus.Properties")?.member("PropertiesChanged")?.build();
    let mut changes = service::listen(bus, rule).await?;
    let place = [SYSTEMD[0], unit.as_str(), "org.freedesktop.DBus.Properties"];
    loop {
        let state: Properties = service::ask(bus, place, "GetAll", &"org.freedesktop.systemd1.Unit").await?.body().deserialize()?;
        if matches!(&*text(&state, "ActiveState"), "inactive" | "failed" | "") {
            bail!("the login screen has ended");
        }
        changes.next().await.context("no bus")??;
    }
}

async fn hide(bus: &Connection) -> Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(SYSTEMD[0])?.interface(SYSTEMD[2])?.member("JobRemoved")?.build();
    let mut done = service::listen(bus, rule).await?;
    systemd(bus, "StopUnit", &(SCREEN, "fail")).await;
    let Some(job) = systemd(bus, "StopUnit", &(COMPOSITOR, "fail")).await else { return Ok(()) };
    let job: OwnedObjectPath = job.body().deserialize()?;
    while done.next().await.context("no bus")??.body().deserialize::<(u32, OwnedObjectPath, String, String)>()?.1 != job {}
    Ok(())
}

pub fn run(quit: &Receiver<()>) -> Result<()> {
    service::run(async {
        let bus = service::own_session().await?;
        service::drive(&bus, async {
            let mut all = Environment::now();
            fs::create_dir_all(Places::new(&all).config)?;
            add_keyboard(&mut all).await;
            all.add_login_screen();
            defaults::prepare(&Places::new(&all)).unwrap_or_else(|e| eprintln!("saphirre-session: the theme isn't complete: {e:#}"));
            all.add_language().unwrap_or_else(|e| eprintln!("saphirre-session: the language isn't saved: {e:#}"));
            give(&bus, &all).await?;
            let asked = async {
                let _ = quit.recv().await;
                Ok(())
            };
            let result = asked.or(show(&bus)).await;
            let late = async {
                Timer::after(PATIENCE).await;
                bail!("the compositor of the login screen doesn't end")
            };
            hide(&bus).or(late).await.unwrap_or_else(|e| eprintln!("saphirre-session: {e:#}"));
            result
        }).await
    })
}
