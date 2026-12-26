// SPDX-FileCopyrightText: 2002-2004 George Staikos <staikos@kde.org>
// SPDX-FileCopyrightText: 2008 Michael Leupold <lemma@confuego.org>
// SPDX-FileCopyrightText: 2014 Alex Fiestas <afiestas@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Keeps the passwords of all programs in encrypted files, in place of KDE's ksecretd and kwalletd6. The files are the
//! same, so that those two can still open them.
//!
//! The login starts this with the key for the user's wallet, or the bus does when somebody needs it.
mod file;
mod house;
mod kwallet;
mod login;
mod names;
mod notes;
mod portal;
mod safe;
mod secrets;
mod session;

use anyhow::{Result, bail, ensure};
use async_io::Timer;
use async_signal::{Signal, Signals};
use file::Secret;
use futures_lite::{StreamExt, future};
use house::{Home, House};
use portal::Portal;
use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use saphirre_kde::{config, service};
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use zbus::fdo::{DBusProxy, RequestNameFlags};
use zbus::{Connection, interface};

/// Only one program has this one.
const NAME: &str = "org.kde.ksecretd";
/// Programs find us with these. Somebody else could have some of them.
const OTHERS: [&str; 4] = ["org.kde.secretservicecompat", "org.freedesktop.impl.portal.desktop.kwallet", "org.kde.kwalletd5", "org.kde.kwalletd6"];
/// The user can want another program for this one.
const FREE: &str = "org.freedesktop.secrets";
/// For whatever has to be written at the end
const PATIENCE: Duration = Duration::from_secs(5);

struct Old(Home);

/// For KDE's own kwalletd6
#[interface(name = "org.kde.kwalletcompat")]
impl Old {
    #[zbus(name = "changePassword")]
    fn change_password(&self, wallet: String, _window: i64, _app: &str) { kwallet::change_password(&self.0, wallet); }
}

async fn take(bus: &Connection, name: &str, is_login: bool) -> bool {
    let mut how = RequestNameFlags::DoNotQueue | RequestNameFlags::AllowReplacement;
    if is_login {
        // Something in the desktop was faster than the desktop itself. That one doesn't have the key.
        how |= RequestNameFlags::ReplaceExisting;
    }
    bus.request_name_with_flags(name, how).await.inspect_err(|e| eprintln!("somebody else is {name}: {e}")).is_ok()
}

async fn work(bus: &Connection, key: Option<Secret>) -> Result<()> {
    let mut lost = service::flow(bus, DBusProxy::new(bus).await?.receive_name_lost().await?);
    let mut signals = Signals::new([Signal::Term, Signal::Int, Signal::Hup])?;
    let home = Arc::new(House::new(bus));
    let is_login = key.is_some();
    secrets::offer(&home).await?;
    kwallet::offer(&home).await?;
    bus.object_server().at(portal::PATH, Portal(home.clone())).await?;
    bus.object_server().at("/ksecretd", Old(home.clone())).await?;
    // Nobody should be asked for a password that we are about to have.
    if let Some(key) = key && let Err(e) = home.login(key).await {
        eprintln!("the login doesn't open the wallet: {e:#}");
    }
    ensure!(take(bus, NAME, is_login).await, "there is one already");
    let is_wanted = house::settings().get(FREE, "apiEnabled", true);
    for name in OTHERS.into_iter().chain(is_wanted.then_some(FREE)) {
        take(bus, name, is_login).await;
    }
    let lost = async {
        while let Some(name) = lost.next().await {
            match name.args() {
                Ok(name) if name.name() == NAME => return Ok(()),
                Ok(name) => eprintln!("somebody else is {} now", name.name()),
                Err(_) => {}
            }
        }
        bail!("the bus is gone")
    };
    let over = async {
        signals.next().await;
        Ok(())
    };
    let logout = async {
        if is_login && let Err(e) = login::over().await {
            eprintln!("nobody says when the user logs out: {e:#}");
            future::pending::<()>().await;
        }
        if is_login { Ok(()) } else { future::pending().await }
    };
    let watch = async {
        if let Err(e) = home.watch().await {
            eprintln!("nobody sees other wallets: {e:#}");
        }
        future::pending().await
    };
    // It could be writing when we have to end, and nobody may stop it then.
    let tending = home.clone();
    bus.executor().spawn(async move { tending.tend().await }, "writing").detach();
    let result = future::or(future::or(lost, over), future::or(logout, watch)).await;
    let written = async {
        home.finish().await;
        config::written().await;
    };
    future::or(written, async { _ = Timer::after(PATIENCE).await }).await;
    result
}

fn main() -> Result<()> {
    // Nothing of this in a file about a crash, or for other programs of the user
    set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    let key = login::key()?;
    if !house::is_ours() {
        // Another program keeps the passwords. KDE's own programs still need somebody who talks to that one.
        ensure!(key.is_none(), "the user wants another program");
        return Err(Command::new("kwalletd6").exec().into());
    }
    ensure!(house::is_on(), "the user doesn't want any wallets");
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus, key)).await
    })
}
