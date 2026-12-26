// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Small things that the desktop needs in the background. Each file is one module of KDE's kded6, which leaves it to us:
//! packages/saphirre-services/system.kdeglobals says which.
mod accent;
mod automount;
mod bluetooth;
mod buttons;
mod desktop;
mod disks;
mod donation;
mod folders;
mod fresh;
mod geo;
mod gtk;
mod host;
mod idle;
mod ipp;
mod looks;
mod media;
mod memory;
mod menus;
mod modems;
mod names;
mod networks;
mod passwords;
mod phones;
mod places;
mod plugs;
mod printers;
mod proxy;
mod radio;
mod reader;
mod received;
mod screens;
mod search;
mod secrets;
mod session;
mod shares;
mod shown;
mod space;
mod thunderbolt;
mod tray;
mod unlock;
mod usb;
mod volume;
mod vpn;
mod zone;

use anyhow::{Context, Result, bail, ensure};
use async_signal::{Signal, Signals};
use futures_lite::{StreamExt, future};
use host::{Host, Module};
use saphirre_kde::service;
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use zbus::Connection;
use zbus::fdo::DBusProxy;

/// KDE's daemon. We can be there in its place.
const DAEMON: &str = "org.kde.kded6";

/// With `ready`, others call something in it.
macro_rules! module {
    ($name:literal, $run:path) => { Module { name: $name, run: |bus, _| Box::pin($run(bus)), autoload: true, on_demand: true } };
    ($name:literal, $run:path, ready) => { Module { name: $name, run: |bus, ready| Box::pin($run(bus, ready)), autoload: true, on_demand: true } };
}

const MODULES: &[Module] = &[
    module!("appmenu", menus::run, ready).strict(),
    module!("audioshortcutsservice", volume::run, ready),
    module!("baloosearchmodule", search::run).strict(),
    module!("bluedevil", bluetooth::run, ready).strict(),
    module!("desktopnotifier", desktop::run, ready).waiting(),
    module!("device_automounter", automount::run).strict(),
    module!("devicenotifications", plugs::run, ready),
    module!("donationmessage", donation::run),
    module!("filenamesearchmodule", names::run).waiting(),
    module!("freespacenotifier", space::run),
    module!("geotimezoned", geo::run, ready).waiting(),
    module!("gtkconfig", gtk::run, ready).strict(),
    module!("kded_bolt", thunderbolt::run).strict(),
    module!("ktimezoned", zone::run),
    module!("lookandfeelautoswitcher", looks::run),
    module!("mprisservice", media::run),
    module!("networkmanagement", networks::run, ready),
    module!("oom_notifier", memory::run),
    module!("plasma_accentcolor_service", accent::run, ready),
    module!("plasma_session_shortcuts", session::run).strict(),
    module!("printmanager", printers::run),
    module!("remotenotifier", folders::network),
    module!("screenreader", reader::run, ready),
    module!("smbwatcher", shares::run),
    module!("soliduiserver", unlock::run, ready).waiting(),
    module!("trashdirnotify", folders::trash),
    module!("wpad_detector", proxy::run),
    // Programs that start with the session wait for its name.
    module!("statusnotifierwatcher", tray::run, ready).strict(),
];

fn locked<T>(it: &Mutex<T>) -> MutexGuard<'_, T> { it.lock().unwrap_or_else(PoisonError::into_inner) }

/// Something that goes on beside everything else. If it fails, only that is over.
fn begin(bus: &Connection, name: &'static str, work: impl Future<Output = Result<()>> + Send + 'static) {
    bus.executor().spawn(async move {
        if let Err(e) = work.await {
            eprintln!("{name} doesn't work: {e:#}");
        }
    }, name).detach();
}

/// Starts a program for the user. With the token from a click, its window may come to the front.
fn start(program: &str, args: &[&str], token: Option<String>) -> Result<()> {
    let mut child = Command::new(program).args(args).stdin(Stdio::null()).envs(token.map(|t| ("XDG_ACTIVATION_TOKEN", t))).spawn().with_context(|| format!("can't run {program}"))?;
    thread::spawn(move || child.wait());
    Ok(())
}

async fn work(bus: Connection, is_alone: bool) -> Result<()> {
    let mut lost = DBusProxy::new(&bus).await?.receive_name_lost().await?;
    let host = Host::new(bus.clone(), MODULES, is_alone);
    if is_alone {
        for path in ["/kded", "/kbuildsycoca"] {
            bus.object_server().at(path, host.clone()).await?;
        }
        begin(&bus, "the list of programs", fresh::run(bus.clone()));
    }
    // Some remember something at the end.
    let mut signals = Signals::new([Signal::Term, Signal::Int, Signal::Hup])?;
    host.look().await;
    if is_alone {
        ensure!(service::register(&bus, DAEMON).await?, "KDE's daemon is running");
    }
    let lost = async {
        while let Some(name) = lost.next().await {
            if name.args().is_ok_and(|a| a.name() == DAEMON) {
                bail!("somebody else looks after the modules now");
            }
        }
        bail!("the bus is gone")
    };
    let over = async {
        signals.next().await;
        Ok(())
    };
    let result = future::or(lost, over).await;
    host.end_all().await;
    result
}

/// With `--alone` in place of KDE's kded6. Without it, only what that leaves out runs.
fn main() -> Result<()> {
    let is_alone = std::env::args().any(|a| a == "--alone");
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(bus.clone(), is_alone)).await
    })
}
