// SPDX-FileCopyrightText: 2016 Sebastian Kügler <sebas@kde.org>
// SPDX-FileCopyrightText: 2022 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Asks which screens to use, after somebody has pressed the key for that. In place of KScreen's `kscreen_osd_service`. The
//! bus starts it when it's needed.
mod displays;
mod talk;

use anyhow::{Context, Result};
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use talk::{CALLS, Call};
use zbus::blocking::connection;

/// Somebody may only have looked whether we are there.
const IDLE: Duration = Duration::from_secs(10);

struct Service(Sender<Call>);

#[zbus::interface(name = "org.kde.kscreen.osdService")]
impl Service {
    #[zbus(name = "showActionSelector")]
    fn show(&self) { let _ = self.0.send(Call::Show); }

    #[zbus(name = "hideOsd")]
    fn hide(&self) { let _ = self.0.send(Call::Hide); }
}

fn main() -> Result<()> {
    let (call, calls) = channel();
    let _bus = connection::Builder::session()?.serve_at("/org/kde/kscreen/osdService", Service(call))?.name("org.kde.kscreen.osdService")?.build()?;
    if calls.recv_timeout(IDLE) != Ok(Call::Show) {
        return Ok(());
    }
    let _ = CALLS.set(Mutex::new(calls));
    let mut app = QGuiApplication::new();
    let mut qml = QQmlApplicationEngine::new();
    if let Some(mut qml) = qml.as_mut() {
        talk::qobject::prepare(qml.as_mut());
        qml.load(&QUrl::from("qrc:/qt/qml/Saphirre/Screens/qml/Main.qml"));
    }
    app.as_mut().context("no Qt")?.exec();
    Ok(())
}
