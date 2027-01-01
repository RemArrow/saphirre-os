// SPDX-FileCopyrightText: 2018 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ends the session in order: first the programs, then their windows, then everything else. Any program can still say no,
//! because somebody has unsaved work. In place of KDE's plasma-shutdown. The bus starts it when somebody asks for it.
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Timer;
use futures_lite::future;
use saphirre_kde::config::{self, Config};
use saphirre_kde::service::{self, Place, ask, tell};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::{Connection, interface};

const NAME: &str = "org.kde.Shutdown";
const PROGRAMS: Place = ["org.kde.ksmserver", "/KSMServer", "org.kde.KSMServerInterface"];
const WINDOWS: Place = ["org.kde.KWin", "/Session", "org.kde.KWin.Session"];
const SYSTEMD: Place = ["org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager"];
const COMPUTER: Place = ["org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager"];
/// Writes down the windows of programs that the session server doesn't know.
const SAVE_WINDOWS: &str = "/usr/lib/saphirre/last-session";
/// While we have our name, the logout screen doesn't open. So somebody who only looks must not keep us here.
const IDLE: Duration = Duration::from_secs(10);
/// As long as systemd waits for a service that has to end. KDE's waited for good.
const FAREWELL: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, PartialEq)]
enum Wish {
    LogOut,
    PowerOff,
    Restart,
    /// Everything is done already.
    End,
}

struct Shutdown {
    wishes: Sender<Wish>,
    /// Only the first one counts.
    busy: AtomicBool,
}

impl Shutdown {
    fn begin(&self, wish: Wish) {
        if self.busy.swap(true, Ordering::Relaxed) || self.wishes.try_send(wish).is_err() {
            eprintln!("The session is ending already.");
        }
    }
}

#[interface(name = "org.kde.Shutdown")]
impl Shutdown {
    #[zbus(name = "logout")]
    fn log_out(&self) { self.begin(Wish::LogOut); }

    #[zbus(name = "logoutAndShutdown")]
    fn power_off(&self) { self.begin(Wish::PowerOff); }

    #[zbus(name = "logoutAndReboot")]
    fn restart(&self) { self.begin(Wish::Restart); }

    /// Remember what is open now, for people who want the same programs after every login.
    #[zbus(name = "saveSession")]
    async fn save(&self, #[zbus(connection)] bus: &Connection) {
        if self.busy.load(Ordering::Relaxed) {
            return;
        }
        if at_login() == "restoreSavedSession" {
            let _ = tell(bus, PROGRAMS, "saveCurrentSession", &()).await;
            execute(Path::new(SAVE_WINDOWS), &["save"]).await;
        } else {
            eprintln!("The settings say that sessions aren't saved by hand.");
        }
        self.begin(Wish::End);
    }
}

/// Which programs start again at the next login.
fn at_login() -> String { Config::open("ksmserverrc").get("General", "loginMode", "restorePreviousLogout".to_owned()) }

/// Nothing goes on until it has ended, or has had its time. Whatever happens to it, the session ends.
async fn execute(program: &Path, arguments: &[&str]) {
    let mut command = Command::new(program);
    command.args(arguments).stdin(Stdio::null());
    match service::wait(command, FAREWELL).await {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("{}: {status}", program.display()),
        Err(e) => eprintln!("Going on without {}: {e}", program.display()),
    }
}

/// Whether everything there is closed now. It may ask people about unsaved work, and that takes as long as it takes.
async fn close(bus: &Connection, [service, path, interface]: Place<'_>, method: &str) -> zbus::Result<bool> {
    bus.call_method(Some(service), path, Some(interface), method, &()).await?.body().deserialize()
}

/// People can put programs into plasma-workspace/shutdown that run at the end of a session.
fn farewells() -> Vec<PathBuf> {
    let mut all = Vec::new();
    for folder in [config::user_folder()].into_iter().chain(config::system_folders()) {
        let Ok(files) = folder.join("plasma-workspace/shutdown").read_dir() else { continue };
        let mut files: Vec<_> = files.flatten().map(|f| (f.file_name().to_string_lossy().into_owned(), f.path())).collect();
        files.retain(|(name, path)| !name.starts_with('.') && !is_backup(name) && path.is_file());
        files.sort_by_cached_key(|(name, _)| (name.to_lowercase().encode_utf16().collect::<Vec<_>>(), name.clone()));
        all.extend(files.into_iter().map(|(_, path)| path));
    }
    all
}

fn is_backup(name: &str) -> bool {
    let between = |c| name.starts_with(c) && name.ends_with(c);
    name.ends_with('~') || name.ends_with(".bak") || between('%') || between('#')
}

/// If systemd started the desktop, it also ends it.
async fn started_by_systemd(bus: &Connection) -> Result<bool> {
    let unit: OwnedObjectPath = ask(bus, SYSTEMD, "GetUnit", &"plasma-workspace.target").await?.body().deserialize()?;
    let place = [SYSTEMD[0], unit.as_str(), "org.freedesktop.DBus.Properties"];
    let state: OwnedValue = ask(bus, place, "Get", &("org.freedesktop.systemd1.Unit", "ActiveState")).await?.body().deserialize()?;
    Ok(<&str>::try_from(&state)? == "active")
}

async fn end_session(bus: &Connection, wish: Wish) -> Result<()> {
    match close(bus, PROGRAMS, "closeSession").await {
        Ok(true) => {}
        Ok(false) => return Ok(()),
        Err(e) => eprintln!("Going on without the session server: {e}"),
    }
    if at_login() == "restorePreviousLogout" {
        execute(Path::new(SAVE_WINDOWS), &["save"]).await;
    }
    let closed = close(bus, WINDOWS, "closeWaylandWindows").await;
    if !matches!(closed, Ok(true)) {
        if let Err(e) = closed {
            eprintln!("The window manager can't close the windows: {e}");
        }
        tell(bus, PROGRAMS, "resetLogout", &()).await?;
        return Ok(());
    }
    for program in farewells() {
        execute(&program, &[]).await;
    }
    if started_by_systemd(bus).await.unwrap_or(false) {
        if let Err(e) = ask(bus, SYSTEMD, "StopUnit", &("graphical-session.target", "fail")).await {
            eprintln!("systemd doesn't end the session: {e}");
        }
    } else {
        // Neither has to be there still.
        let _ = ask(bus, [PROGRAMS[0], "/MainApplication", "org.qtproject.Qt.QCoreApplication"], "quit", &()).await;
        let _ = ask(bus, WINDOWS, "quit", &()).await;
    }
    let method = match wish {
        Wish::PowerOff => "PowerOff",
        Wish::Restart => "Reboot",
        Wish::LogOut | Wish::End => return Ok(()),
    };
    let system = service::system().await?;
    service::drive(&system, ask(&system, COMPUTER, method, &true)).await.with_context(|| format!("the computer doesn't obey {method}"))?;
    // The login screen comes when we are gone. Nobody wants to see it now.
    future::pending().await
}

async fn work(bus: &Connection) -> Result<()> {
    let (wishes, wish) = async_channel::bounded(1);
    bus.object_server().at("/Shutdown", Shutdown { wishes, busy: AtomicBool::new(false) }).await?;
    match bus.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into()).await {
        Ok(RequestNameReply::PrimaryOwner) => {}
        Ok(_) | Err(zbus::Error::NameTaken) => return Ok(()),
        Err(e) => return Err(e.into()),
    }
    let nobody = async {
        Timer::after(IDLE).await;
        Wish::End
    };
    let done = match future::or(async { wish.recv().await.unwrap_or(Wish::End) }, nobody).await {
        Wish::End => Ok(()),
        wish => end_session(bus, wish).await,
    };
    // When this has an answer, everything before it has been sent.
    bus.release_name(NAME).await?;
    done
}

fn main() -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus)).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backups() {
        assert!(["a~", "a.bak", "%a%", "#a#", "%", "#"].iter().all(|n| is_backup(n)));
        assert!(!["a", "a.sh", "%a", "a%", "#a", "~a", "bak", "%a#"].iter().any(|n| is_backup(n)));
    }
}
