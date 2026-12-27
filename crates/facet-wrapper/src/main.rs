// SPDX-FileCopyrightText: 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Starts the compositor and keeps it alive, in place of KWin's `kwin_wayland_wrapper`. The sockets that programs connect to
//! are ours, so those that know how to do that wait for the next compositor if this one crashes. All of our arguments are
//! for the compositor.
// Its words are those of the compositor.
#[allow(clippy::enum_variant_names)]
mod files;
mod keeper;
mod sockets;

use anyhow::{Context, Result};
use async_io::Timer;
use futures_lite::future;
use keeper::{Keeper, PATIENCE, Wishes};
use rustix::fd::AsRawFd;
use saphirre_kde::service::{self, Place, SOON, SYSTEMD};
use sockets::{Wayland, X, secret};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Display;
use std::io::Write;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;
use zbus::Connection;

const PROGRAM: &str = "kwin_wayland";
const NAME: &str = "org.kde.KWinWrapper";
const BUS: Place = ["org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus"];
/// Starts the desktop if somebody doesn't want systemd to (`systemdBoot=false`)
const KDE: Place = ["org.kde.Startup", "/Startup", "org.kde.Startup"];

/// If nobody listens any more, that's no reason to end.
fn say(what: impl Display) { let _ = writeln!(std::io::stderr(), "kwin_wayland_wrapper: {what}"); }

/// Everybody who starts programs hears where the compositor is. Whatever one of them says, the others have to hear it.
async fn tell(bus: &Connection, all: &BTreeMap<&str, String>) {
    let kde = async {
        for one in all {
            // Usually, it isn't there.
            let _ = service::ask(bus, KDE, "updateLaunchEnv", &one).await;
        }
    };
    let others = async {
        if let Err(e) = service::ask(bus, BUS, "UpdateActivationEnvironment", &all).await {
            say(format_args!("the bus doesn't know about the compositor: {e}"));
        }
        // It refuses the whole list because of one odd character.
        let lines: Vec<_> = all.iter().filter(|(_, v)| !v.chars().any(|c| c.is_ascii_control() && c != '\n' && c != '\t')).map(|(k, v)| format!("{k}={v}")).collect();
        if let Err(e) = service::ask(bus, SYSTEMD, "SetEnvironment", &lines).await {
            say(format_args!("systemd doesn't know about the compositor: {e}"));
        }
    };
    let late = async { _ = Timer::after(SOON).await };
    future::or(async { _ = future::zip(kde, others).await }, late).await;
}

/// With our name on the bus, the desktop goes on. It goes away with us.
fn announce(all: &BTreeMap<&str, String>) -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, async {
            tell(&bus, all).await;
            // Nobody can ask us for anything, but everybody gets an answer.
            bus.object_server();
            bus.request_name(NAME).await?;
            std::future::pending().await
        }).await
    })
}

/// systemd wants the next compositor within half of the time after which it gives up on one that hangs.
fn patience(watchdog: Option<&str>) -> Duration {
    watchdog.and_then(|w| w.parse::<i32>().ok()).and_then(|w| u64::try_from(w).ok()).map_or(PATIENCE, |w| Duration::from_micros(w / 4))
}

fn main() -> Result<()> {
    let wishes = Wishes::new()?;
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let folder = std::env::var_os("XDG_RUNTIME_DIR").filter(|f| !f.is_empty()).map(PathBuf::from).context("there is no folder for sockets")?;
    let wayland = Wayland::new(&folder)?;
    let mut all = BTreeMap::from([("WAYLAND_DISPLAY", wayland.name.clone())]);
    let mut to_program: Vec<OsString> = Vec::new();
    let mut add = |name: &str, value: OsString| to_program.extend([name.into(), value]);
    add("--wayland-fd", wayland.socket.as_raw_fd().to_string().into());
    add("--socket", wayland.name.clone().into());
    // The second one is only for programs that prepare the first one.
    let servers = arguments.iter().any(|a| a == "--xwayland").then(|| Ok([X::new()?, X::new()?]));
    let servers = servers.transpose().unwrap_or_else(|e: anyhow::Error| {
        say(format_args!("programs for X don't work: {e:#}"));
        None
    });
    // X without its secret would let every program of this computer connect. Then there is no X at all, unless somebody
    // asked for X without one.
    let open = std::env::var_os("KWIN_WAYLAND_NO_XAUTHORITY").is_some();
    let mut secrets = None;
    let servers = servers.filter(|both| {
        open || secret(&folder, both).inspect_err(|e| say(format_args!("programs for X don't work, their secret can't be kept: {e:#}"))).map(|s| secrets = Some(s)).is_ok()
    });
    if let Some([x, first]) = &servers {
        x.sockets.iter().for_each(|s| add("--xwayland-fd", s.as_raw_fd().to_string().into()));
        add("--xwayland-display", x.name().into());
        add("--xwayland-initfd", first.sockets[1].as_raw_fd().to_string().into());
        add("--xwayland-init-display", first.name().into());
        all.insert("DISPLAY", x.name());
    }
    if let Some(path) = secrets.iter().flat_map(|s| &s.0).next() {
        add("--xwayland-xauthority", path.into());
        all.insert("XAUTHORITY", path.to_string_lossy().into());
    }
    to_program.extend(arguments);

    let news = thread::Builder::new().spawn(move || {
        if let Err(e) = announce(&all) {
            say(format_args!("nobody knows about the compositor: {e:#}"));
        }
    });
    news.context("nobody would know about the compositor")?;
    let mut keeper = Keeper::new(PROGRAM, to_program, wishes, patience(std::env::var("WATCHDOG_USEC").ok().as_deref()));
    if let Some(last) = keeper.keep()? {
        // Programs would wait for the next one.
        drop(wayland);
        last.end(PATIENCE);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_systemd_waits() {
        assert_eq!(patience(Some("20000000")), Duration::from_secs(5));
        for odd in [None, Some(""), Some("soon"), Some("-1"), Some("99999999999")] {
            assert_eq!(patience(odd), PATIENCE, "{odd:?}");
        }
        assert_eq!(patience(Some("0")), Duration::ZERO);
    }
}
