// SPDX-FileCopyrightText: 2020-2022 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (GPL-2.0-only OR GPL-3.0-only) AND GPL-3.0-or-later

//! Folders of Windows and Samba computers show it when somebody else changes something in them. Asking for that blocks a
//! whole program, so there is a small one for each folder: KDE's smbnotifier.
use crate::shown::Shown;
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::{Async, Timer};
use futures_lite::future;
use rustix::process::{Pid, PidfdFlags, Signal, kill_process, pidfd_open};
use std::collections::HashMap;
use std::io;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::Duration;
use zbus::Connection;

const PROGRAM: &str = "/usr/lib/kf6/smbnotifier";
/// Each of them needs some memory, and people can have a lot of folders open.
const MOST: usize = 10;
const TRIES: usize = 4;
const PAUSE: Duration = Duration::from_secs(10);
/// How long one may take to end.
const PATIENCE: Duration = Duration::from_secs(1);

/// Whether it's in a share. Lists of computers and of shares can't be watched.
fn is_in_share(folder: &str) -> bool {
    let Some(rest) = folder.strip_prefix("smb:").or(folder.strip_prefix("cifs:")) else { return false };
    let rest = rest.split('#').next().unwrap_or_default();
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let path = place.strip_prefix("//").map_or(place, |p| p.find('/').map_or("", |i| &p[i..]));
    let depth = path.split('/').fold(0_usize, |depth, part| match part {
        "" | "." => depth,
        ".." => depth.saturating_sub(1),
        _ => depth + 1,
    });
    depth > 0 && !query.split('&').any(|q| q == "kio-printer=true")
}

/// Ends together with whoever has it.
struct Helper(Option<Child>);

impl Helper {
    fn new(folder: &str) -> Result<Self> { Ok(Self(Some(Command::new(PROGRAM).arg(folder).stdin(Stdio::null()).spawn().with_context(|| format!("can't run {PROGRAM}"))?))) }

    async fn end(&mut self) -> Result<ExitStatus> {
        let child = self.0.as_mut().context("it has ended")?;
        Async::new(pidfd_open(Pid::from_child(child), PidfdFlags::NONBLOCK)?)?.readable().await?;
        Ok(child.wait()?)
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let Some(mut child) = self.0.take() else { return };
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        let _ = kill_process(Pid::from_child(&child), Signal::TERM);
        thread::spawn(move || -> io::Result<()> {
            thread::sleep(PATIENCE);
            if child.try_wait()?.is_none() {
                child.kill()?;
            }
            child.wait().map(drop)
        });
    }
}

async fn watch(folder: &str) {
    for again in 0..TRIES {
        if again > 0 {
            // The server may want a password that nobody has given yet.
            Timer::after(PAUSE).await;
        }
        let end = async { Helper::new(folder)?.end().await };
        match end.await {
            Ok(status) if status.code().is_some_and(|c| c != 0) => {}
            Ok(_) => return,
            Err(e) => return eprintln!("{folder}: {e:#}"),
        }
    }
}

pub async fn run(bus: Connection) -> Result<()> {
    let mut shown = Shown::new(&bus, is_in_share).await?;
    // What is dropped here ends its program.
    let mut watched: HashMap<String, Sender<()>> = HashMap::new();
    let (end, ends) = async_channel::unbounded();
    loop {
        let ended = async {
            let _ = ends.recv().await;
            Ok(None)
        };
        if let Some(folder) = future::or(shown.next(), ended).await? {
            // Somebody opens it again, so it's worth another try.
            watched.retain(|f, helper| *f != folder || !helper.is_closed());
        }
        // One that has ended makes room for another one, but doesn't start again.
        let has_ended = |folder: &str| watched.get(folder).is_some_and(Sender::is_closed);
        let last: Vec<_> = shown.folders().rev().filter(|f| !has_ended(f)).take(MOST).collect();
        let there: Vec<_> = shown.folders().collect();
        watched.retain(|folder, helper| last.contains(&&**folder) || helper.is_closed() && there.contains(&&**folder));
        for folder in last {
            if watched.contains_key(folder) {
                continue;
            }
            let (sender, dropped) = async_channel::bounded(1);
            let folder = folder.to_owned();
            watched.insert(folder.clone(), sender);
            let tell = end.clone();
            bus.executor().spawn(async move {
                let end = async {
                    let _ = dropped.recv().await;
                };
                future::or(watch(&folder), end).await;
                drop(dropped);
                let _ = tell.try_send(());
            }, "share").detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares() {
        for folder in ["smb://server/share", "smb://sam@server:445/share/a b/", "cifs://server/share", "smb:/share", "smb://server/share?a=b#c"] {
            assert!(is_in_share(folder), "{folder}");
        }
        for folder in ["smb:", "smb:/", "smb:///", "smb://server", "smb://server/", "smb://server//./", "smb://server/a/..", "smb://?kio-workgroup=HOME", "smb://server/laser?kio-printer=true", "file:///share", "sftp://server/share", "smb"] {
            assert!(!is_in_share(folder), "{folder}");
        }
    }
}
