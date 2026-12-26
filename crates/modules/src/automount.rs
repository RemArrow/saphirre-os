// SPDX-FileCopyrightText: 2009 Trever Fischer <wm161@wm161.net>
// SPDX-FileCopyrightText: 2015 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2021 Ismael Asensio <isma.af@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Opens disks by itself when the session starts or somebody plugs one in, for those who have switched that on.
use crate::disks::{drive, icon, is_hidden, is_open, is_volume, open};
use anyhow::Result;
use async_io::Timer;
use futures_lite::future;
use saphirre_kde::bus::Objects;
use saphirre_kde::config::{Config, INSIDE, user_folder};
use saphirre_kde::disks::{Names, Object, blocks, changes, objects};
use saphirre_kde::service;
use saphirre_kde::watch::Watch;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use zbus::Connection;

const FILE: &str = "kded_device_automounterrc";
/// Until everybody has heard what is in an encrypted disk that is open now
const LATE: Duration = Duration::from_secs(2);
/// Before the disks are asked for again, if nobody has answered. Each time, it takes longer.
const SHORT: Duration = Duration::from_secs(1);
const LONG: Duration = Duration::from_mins(1);

fn is_on(settings: &Config) -> bool { settings.get("General", "AutomountEnabled", false) }

fn remember(settings: &mut Config, group: &str, is_open: bool) {
    if is_open {
        settings.set(group, "EverMounted", &true);
    }
    settings.set_unless(group, "LastSeenMounted", &is_open, false);
}

/// `is_new` if somebody has plugged it in, otherwise the session has just started.
fn is_wanted(settings: &Config, group: &str, is_new: bool) -> bool {
    let (this, all) = if is_new { ("ForceAttachAutomount", "AutomountOnPlugin") } else { ("ForceLoginAutomount", "AutomountOnLogin") };
    let yes = |group: &str, key: &str| settings.get(group, key, false);
    yes(group, this) || yes("General", all) && (yes("General", "AutomountUnknownDevices") || yes(group, "EverMounted"))
}

/// What is there: with the file system in it, and whether it's open
fn volumes(all: &Objects) -> BTreeMap<String, (String, bool)> {
    blocks(all).map(|id| (id, Object::new(all, Some(id)))).filter(|(_, b)| is_volume(b)).map(|(id, b)| (id.clone(), (b.text("IdUUID"), is_open(all, &b)))).collect()
}

struct Disks {
    bus: Connection,
    system: Connection,
    names: Names,
    known: BTreeMap<String, (String, bool)>,
    /// Those that are being opened at the moment
    opening: Arc<Mutex<BTreeSet<String>>>,
}

impl Disks {
    fn opening(&self) -> MutexGuard<'_, BTreeSet<String>> { self.opening.lock().unwrap_or_else(PoisonError::into_inner) }

    async fn look(&mut self, is_start: bool) -> Result<()> {
        let all = objects(&self.system).await?;
        let (now, mut settings, mut wanted) = (volumes(&all), Config::open(FILE), Vec::new());
        for (id, (content, is_open)) in &now {
            let before = self.known.get(id);
            let is_new = before.is_none_or(|(c, _)| c != content);
            if !is_new && before.is_some_and(|(_, open)| open == is_open) {
                continue;
            }
            let group = format!("Devices{INSIDE}{id}");
            remember(&mut settings, &group, *is_open);
            if is_new {
                let block = Object::new(&all, Some(id));
                settings.set_unless(&group, "LastNameSeen", &self.names.name(&block, &drive(&all, &block)), String::new());
                settings.set_unless(&group, "Icon", &icon(&all, &block), String::new());
                // What appears because we have just unlocked it is already on its way.
                let is_ours = block.path("CryptoBackingDevice").is_some_and(|b| self.opening().contains(&b));
                if !is_open && !is_ours && !is_hidden(&all, &block) && is_wanted(&settings, &group, !is_start) {
                    wanted.push(id.clone());
                }
            }
        }
        self.known = now;
        if let Err(e) = settings.saved().await {
            eprintln!("which disks there were isn't saved: {e:#}");
        }
        for id in wanted {
            let (bus, system, opening) = (self.bus.clone(), self.system.clone(), self.opening.clone());
            self.opening().insert(id.clone());
            // One can take long, or needs a password.
            self.system.executor().spawn(async move {
                let done = open(&bus, &system, &id).await.inspect_err(|e| eprintln!("{id}: {e:#}"));
                if !done.is_ok_and(|is_open| is_open) {
                    // It can be open, and only what is inside doesn't work. That isn't new when it appears.
                    Timer::after(LATE).await;
                }
                opening.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
            }, "opening a disk").detach();
        }
        Ok(())
    }
}

/// Until somebody switches it off
async fn work(bus: &Connection, settings: &Watch) -> Result<()> {
    let system = service::system().await?;
    let follow = async {
        let mut changes = changes(&system).await?;
        let mut disks = Disks { bus: bus.clone(), system: system.clone(), names: Names::new(), known: BTreeMap::new(), opening: Arc::default() };
        let (mut is_start, mut wait) = (true, SHORT);
        loop {
            let again = match disks.look(is_start).await {
                Ok(()) => {
                    (is_start, wait) = (false, SHORT);
                    Timer::never()
                }
                Err(e) => {
                    if wait == SHORT {
                        eprintln!("nobody knows the disks: {e:#}");
                    }
                    let now = wait;
                    wait = (wait * 2).min(LONG);
                    Timer::after(now)
                }
            };
            future::or(changes.next(), async { _ = again.await }).await;
        }
    };
    let off = async {
        while is_on(&Config::open(FILE)) {
            settings.next().await?;
        }
        Ok(())
    };
    service::drive(&system, future::or(off, follow)).await
}

pub async fn run(bus: Connection) -> Result<()> {
    let settings = Watch::new(&[user_folder().join(FILE)])?;
    loop {
        while !is_on(&Config::open(FILE)) {
            settings.next().await?;
        }
        work(&bus, &settings).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which() {
        let mut settings = Config::at("settings", "/nonexistent".into(), Vec::new(), false);
        assert!(!is_on(&settings));
        settings.set("General", "AutomountOnPlugin", &true);
        settings.set("a", "ForceLoginAutomount", &true);
        assert!(is_wanted(&settings, "a", false) && !is_wanted(&settings, "a", true));
        remember(&mut settings, "b", true);
        remember(&mut settings, "b", false);
        assert!(is_wanted(&settings, "b", true) && !is_wanted(&settings, "b", false));
        assert!(!settings.get("b", "LastSeenMounted", false));
        settings.set("General", "AutomountUnknownDevices", &true);
        assert!(is_wanted(&settings, "c", true) && !is_wanted(&settings, "c", false));
    }
}
