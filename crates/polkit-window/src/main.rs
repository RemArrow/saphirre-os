// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shows the window that asks for a password. Only the password agent starts it.
mod talk;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use saphirre_polkit_agent::{KDE, protect};

fn main() -> anyhow::Result<()> {
    protect();
    let mut app = QApplication::new();
    if let Some(mut app) = app.as_mut() {
        // The settings for its sound and the rules for its window go by this name.
        app.as_mut().set_application_name(&QString::from(KDE));
        app.as_mut().set_organization_domain(&QString::from("kde.org"));
        QGuiApplication::set_desktop_file_name(&QString::from(&format!("org.kde.{KDE}")));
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
        qml.load(&QUrl::from("qrc:/qt/qml/Saphirre/Polkit/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
    Ok(())
}
