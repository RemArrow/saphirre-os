// SPDX-FileCopyrightText: 2025 Oliver Beard <olib141@outlook.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window of the login screen and its wallpaper, in place of `plasma-login-greeter` and `plasma-login-wallpaper`.
//! `saphirre-login` looks at the passwords and opens the session.
mod facts;
mod talk;

use anyhow::{Context, Result};
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};
use std::env;
use std::os::unix::net::UnixStream;
use std::sync::Mutex;
use std::thread;
use talk::{LINK, Link};

fn main() -> Result<()> {
    let socket = env::var_os("SDDM_SOCKET").context("only saphirre-login starts this")?;
    let stream = UnixStream::connect(&socket).with_context(|| socket.display().to_string())?;
    // Qt needs a while to start, and so does this.
    let found = thread::spawn(facts::facts);
    let mut app = QGuiApplication::new();
    let facts = found.join().ok().context("nobody can log in")?.to_string();
    let _ = LINK.set(Link { stream, facts, attempt: Mutex::default() });
    let mut qml = QQmlApplicationEngine::new();
    if let Some(mut qml) = qml.as_mut() {
        talk::qobject::prepare(qml.as_mut());
        qml.load(&QUrl::from("qrc:/qt/qml/Saphirre/Login/qml/Main.qml"));
    }
    app.as_mut().context("no Qt")?.exec();
    Ok(())
}
