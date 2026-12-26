// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Small things that the desktop needs in the background, in place of KDE's kded6. Most files are one of its modules.
mod accent;
mod automount;
mod bluetooth;
mod buttons;
mod desktop;
mod disks;
mod donation;
mod folders;
mod fresh;
mod gate;
mod geo;
mod gtk;
mod guests;
mod host;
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
use async_channel::Receiver;
use async_io::Timer;
use async_signal::{Signal, Signals};
use futures_lite::{StreamExt, future};
use gate::Open;
use guests::Guests;
use host::{Host, Module};
use saphirre_kde::{config, service};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;
use zbus::{Connection, Message};
use zbus::fdo::DBusProxy;

/// For settings that still have to be written at the end
const PATIENCE: Duration = Duration::from_secs(5);
/// KDE's daemon. We are there in its place.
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

async fn work(bus: Connection, open: Open, calls: Receiver<Message>) -> Result<()> {
    let mut lost = service::flow(&bus, DBusProxy::new(&bus).await?.receive_name_lost().await?);
    let (guests, crashes) = Guests::new(bus.clone(), MODULES.iter().map(|m| m.name).collect());
    let host = Host::new(bus.clone(), MODULES, open, guests);
    for path in ["/kded", "/kbuildsycoca"] {
        bus.object_server().at(path, host.clone()).await?;
    }
    begin(&bus, "the list of programs", fresh::run(bus.clone(), host.clone()));
    let answers = host.clone().answer(calls);
    begin(&bus, "calls for modules", async { answers.await; Ok(()) });
    let quit = service::on_quit();
    // Some remember something at the end.
    let mut signals = Signals::new([Signal::Term, Signal::Int, Signal::Hup])?;
    host.look().await;
    ensure!(service::register(&bus, DAEMON).await?, "KDE's daemon is running");
    let other = host.clone();
    begin(&bus, "modules from other packages", async move {
        other.look_for_guests().await;
        while crashes.recv().await.is_ok() {
            other.look_for_guests().await;
        }
        Ok(())
    });
    let lost = async {
        while let Some(name) = lost.next().await {
            if name.args().is_ok_and(|a| a.name() == DAEMON) {
                bail!("somebody else looks after the modules now");
            }
        }
        bail!("the bus is gone")
    };
    let over = async {
        future::or(async { _ = signals.next().await }, async { _ = quit.recv().await }).await;
        Ok(())
    };
    let result = future::or(lost, over).await;
    host.end_all().await;
    future::or(config::written(), async { _ = Timer::after(PATIENCE).await }).await;
    result
}

fn main() -> Result<()> {
    service::run(async {
        let (bus, open, calls) = gate::session().await?;
        service::drive(&bus, work(bus.clone(), open, calls)).await
    })
}
