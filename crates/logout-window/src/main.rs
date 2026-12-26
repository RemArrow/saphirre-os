// SPDX-FileCopyrightText: 2016 Martin Graesslin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT AND GPL-3.0-or-later

//! Asks before somebody logs out, restarts or turns off the computer. In place of KDE's program with the same name. The bus
//! starts it when it's needed. What it looks like comes from the shell.
mod session;
mod talk;

use anyhow::{Context, Result};
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use saphirre_kde::config::Config;
use saphirre_kde::mime::data_folders;
use session::Kind;
use std::env;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;
use talk::{LINK, Link};
use zbus::blocking::{Connection, connection, fdo::DBusProxy};

const NAME: &str = "org.kde.LogoutPrompt";
/// Everything of a shell that isn't there comes from this one.
const PLASMA: &str = "org.kde.plasma.desktop";
/// Somebody may only have looked whether we are there.
const IDLE: Duration = Duration::from_secs(10);

struct Prompt(Sender<Kind>);

#[zbus::interface(name = "org.kde.LogoutPrompt")]
impl Prompt {
    #[zbus(name = "promptLogout")]
    fn log_out(&self) { let _ = self.0.send(Kind::LogOut); }

    #[zbus(name = "promptShutDown")]
    fn power_off(&self) { let _ = self.0.send(Kind::PowerOff); }

    #[zbus(name = "promptReboot")]
    fn restart(&self) { let _ = self.0.send(Kind::Restart); }

    #[zbus(name = "promptAll")]
    fn all(&self) { let _ = self.0.send(Kind::All); }
}

/// The screens to try, one after the other
fn scripts() -> Vec<PathBuf> {
    let usual = env::var("PLASMA_DEFAULT_SHELL").unwrap_or_else(|_| PLASMA.to_owned());
    let shell = Config::open("plasmashellrc").text("Shell", "ShellPackage").filter(|s| !s.is_empty()).unwrap_or(usual);
    let folders = data_folders();
    let find = |shell: &str| folders.iter().map(|f| f.join("plasma/shells").join(shell).join("contents/logout/Logout.qml")).find(|f| f.exists());
    let mut all: Vec<_> = [&*shell, PLASMA].into_iter().filter_map(find).collect();
    all.dedup();
    all
}

/// Whatever somebody wants, once. The window is closed at the same time.
fn serve(bus: &Connection, wishes: &Receiver<String>) {
    if let Ok(wish) = wishes.recv()
        && let Err(e) = session::fulfil(bus, &wish)
    {
        eprintln!("{e:#}");
    }
}

fn main() -> Result<()> {
    let (prompt, prompts) = channel();
    let bus = connection::Builder::session()?.serve_at("/LogoutPrompt", Prompt(prompt))?.name(NAME)?.build()?;
    // Qt needs a while to start, and so does this.
    let kind = thread::spawn(move || prompts.recv_timeout(IDLE).ok().map(|kind| (kind, session::facts(kind))));
    let mut app = QGuiApplication::new();
    let Some((_, facts)) = kind.join().ok().flatten() else { return Ok(()) };
    // Somebody has decided already.
    if DBusProxy::new(&bus)?.name_has_owner("org.kde.Shutdown".try_into()?)? {
        eprintln!("the session is ending already");
        return Ok(());
    }
    let (wishes, wish) = channel();
    let _ = LINK.set(Link { scripts: scripts(), wishes });
    let mut qml = QQmlApplicationEngine::new();
    if let Some(mut qml) = qml.as_mut() {
        talk::qobject::prepare(qml.as_mut(), &QString::from(&facts.to_string()));
        qml.load(&QUrl::from("qrc:/qt/qml/Saphirre/Logout/qml/Main.qml"));
    }
    let worker = thread::spawn(move || serve(&bus, &wish));
    app.as_mut().context("no Qt")?.exec();
    // Nothing means that somebody has changed their mind.
    if let Some(link) = LINK.get() {
        let _ = link.wishes.send(String::new());
    }
    let _ = worker.join();
    Ok(())
}
