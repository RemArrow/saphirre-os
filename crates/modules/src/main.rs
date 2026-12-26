// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Small things that the desktop needs in the background. Each file is one module of KDE's kded6, which leaves it to us:
//! packages/saphirre-services/system.kdeglobals says which.
mod accent;
mod buttons;
mod donation;
mod folders;
mod gtk;
mod idle;
mod looks;
mod media;
mod memory;
mod menus;
mod proxy;
mod search;
mod session;
mod shares;
mod shown;
mod space;
mod thunderbolt;
mod tray;
mod zone;

use anyhow::{Context, Result};
use futures_lite::future;
use saphirre_kde::config::Config;
use saphirre_kde::service;
use std::process::{Command, Stdio};
use std::thread;
use zbus::Connection;

/// One that fails must not take the others with it.
fn begin(bus: &Connection, name: &'static str, module: impl Future<Output = Result<()>> + Send + 'static) {
    bus.executor().spawn(async move {
        if let Err(e) = module.await {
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

/// KDE's program and ours read the same settings: what it leaves out is for us.
fn is_ours(settings: &Config, name: &str) -> bool { !settings.get(&format!("Module-{name}"), "autoload", true) }

fn main() -> Result<()> {
    // kded6 still calls its file so.
    let settings = Config::open("kded5rc");
    service::run(async {
        let bus = service::session().await?;
        macro_rules! begin {
            ($($name:literal $module:ident,)*) => { $(if is_ours(&settings, $name) {
                begin(&bus, $name, $module::run(bus.clone()));
            })* };
        }
        begin! {
            "ktimezoned" zone,
            "oom_notifier" memory,
            "mprisservice" media,
            "appmenu" menus,
            "plasma_accentcolor_service" accent,
            "donationmessage" donation,
            "remotenotifier" folders,
            "lookandfeelautoswitcher" looks,
            "plasma_session_shortcuts" session,
            "freespacenotifier" space,
            "gtkconfig" gtk,
            "baloosearchmodule" search,
            "smbwatcher" shares,
            "wpad_detector" proxy,
            "kded_bolt" thunderbolt,
        }
        let tray = async {
            if is_ours(&settings, "statusnotifierwatcher") { tray::run(&bus).await } else { future::pending().await }
        };
        // Others wait for its name.
        service::drive(&bus, tray).await
    })
}
