// SPDX-FileCopyrightText: 1999-2000 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! Keeps KDE's list of programs and file types fresh, and tells programs about new icons. When a new version of a program
//! has other settings than before, this also changes the user's.
use crate::guests;
use crate::host::Host;
use anyhow::Result;
use async_io::Timer;
use futures_lite::future;
use saphirre_kde::config::{Config, system_folders, user_folder};
use saphirre_kde::mime::data_folders;
use saphirre_kde::{service, watch};
use std::env;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;
use zbus::Connection;

/// These are beside this program.
const PROGRAMS: &str = "program-cache";
const SETTINGS: &str = "settings-update";
/// With this, the first one only does something if there is something new. It misses new files in folders inside
/// `applications`, as KDE's does.
const CHECK: &[&str] = &["--check"];
/// Installing a program changes many files.
const PAUSE: Duration = Duration::from_secs(1);
const LIMIT: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Programs,
    /// Which settings a new version of a program calls differently
    Settings,
    Icons,
    /// Modules from other packages
    Modules,
}

/// If it fails, there will be another time.
async fn renew(program: &str, arguments: &[&str]) {
    let mut command = Command::new(env::current_exe().unwrap_or_default().with_file_name(program));
    command.args(arguments).stdin(Stdio::null());
    match service::wait(command, LIMIT).await {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("{program} ended with {status}"),
        Err(e) => eprintln!("{program}: {e}"),
    }
}

/// Which folders are there, of those that matter. Whatever changes in them is heard from now on.
fn look(watched: &mut watch::Folders<What>) -> Vec<(PathBuf, What)> {
    let data = data_folders();
    let inside = |name: &'static str| data.iter().map(move |d| d.join(name));
    let mut there = Vec::new();
    for folder in inside("applications").chain(inside("mime")).chain(inside("desktop-directories")).chain(std::iter::once(user_folder()).chain(system_folders()).map(|f| f.join("menus"))) {
        if watched.add_all(&folder, What::Programs) {
            there.push((folder, What::Programs));
        }
    }
    let modules = guests::folders().into_iter().map(|f| (f, What::Modules));
    for (folder, what) in inside("kconf_update").map(|f| (f, What::Settings)).chain(inside("icons").map(|f| (f, What::Icons))).chain(modules) {
        if watched.add(&folder, what) {
            there.push((folder, what));
        }
    }
    there
}

pub async fn run(bus: Connection, host: Host) -> Result<()> {
    let wanted = |key| Config::open("kded5rc").get("General", key, true);
    let mut watched = watch::Folders::new()?;
    let mut there = Vec::new();
    if wanted("CheckUpdates") {
        there = look(&mut watched);
    }
    if wanted("CheckSycoca") {
        renew(PROGRAMS, CHECK).await;
    }
    renew(SETTINGS, &[]).await;
    loop {
        watched.wait().await?;
        let mut changed = Vec::new();
        loop {
            changed.extend(watched.read()?);
            let now = look(&mut watched);
            changed.extend(now.iter().filter(|f| !there.contains(f)).chain(there.iter().filter(|f| !now.contains(f))).map(|(_, what)| *what));
            there = now;
            // Until nothing has happened for a while
            if !future::or(async { watched.wait().await.is_ok() }, async { Timer::after(PAUSE).await; false }).await {
                break;
            }
        }
        if changed.contains(&What::Icons) {
            bus.emit_signal(None::<&str>, "/KIconLoader", "org.kde.KIconLoader", "iconChanged", &0_i32).await?;
        }
        if changed.contains(&What::Modules) {
            host.look_for_guests().await;
        }
        for (what, program) in [(What::Programs, PROGRAMS), (What::Settings, SETTINGS)] {
            if changed.contains(&what) {
                renew(program, &[]).await;
            }
        }
    }
}
