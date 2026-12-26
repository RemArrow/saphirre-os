// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Small things that the desktop needs in the background. Each file is one module of KDE's kded6, which leaves it to us:
//! packages/saphirre-services/system.kdeglobals says which.
mod accent;
mod donation;
mod folders;
mod idle;
mod looks;
mod media;
mod memory;
mod menus;
mod session;
mod space;
mod tray;
mod zone;

use anyhow::{Context, Result};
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

fn main() -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        begin(&bus, "zone", zone::run(bus.clone()));
        begin(&bus, "memory", memory::run(bus.clone()));
        begin(&bus, "media", media::run(bus.clone()));
        begin(&bus, "menus", menus::run(bus.clone()));
        begin(&bus, "accent", accent::run(bus.clone()));
        begin(&bus, "donation", donation::run(bus.clone()));
        begin(&bus, "folders", folders::run(bus.clone()));
        begin(&bus, "looks", looks::run(bus.clone()));
        begin(&bus, "session", session::run(bus.clone()));
        begin(&bus, "space", space::run(bus.clone()));
        // Others wait for its name.
        service::drive(&bus, tray::run(&bus)).await
    })
}
