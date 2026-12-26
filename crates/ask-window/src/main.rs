// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Asks for a password. Only our services start it, see crates/kde/src/ask.rs.
mod talk;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use rustix::process::{DumpableBehavior, set_dumpable_behavior};

fn main() -> anyhow::Result<()> {
    // Nobody but root may look into this program's memory.
    set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    let mut app = QApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("saphirre-ask-window"));
        // The rules for windows go by this name, and the panel's picture.
        QGuiApplication::set_desktop_file_name(&QString::from("org.kde.plasmashell"));
    }
    talk::listen()?;
    let mut qml = QQmlApplicationEngine::new();
    if let Some(mut qml) = qml.as_mut() {
        qml.as_mut()
            .on_object_creation_failed(|_, _| {
                eprintln!("the window for the password could not be opened");
                std::process::exit(1);
            })
            .release();
        qml.load(&QUrl::from("qrc:/qt/qml/Saphirre/Ask/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
    Ok(())
}
