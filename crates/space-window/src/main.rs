// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When to warn about a full disk. The warning itself, from crates/modules, has a button that opens this.
mod settings;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;

fn main() {
    let mut app = QApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("freespacenotifier"));
        app.as_mut().set_organization_domain(&QString::from("kde.org"));
        // That's where the window's icon comes from.
        QGuiApplication::set_desktop_file_name(&QString::from("org.kde.plasmashell"));
    }
    let mut qml = QQmlApplicationEngine::new();
    if let Some(mut qml) = qml.as_mut() {
        qml.as_mut()
            .on_object_creation_failed(|_, _| {
                eprintln!("the window could not be opened");
                std::process::exit(1);
            })
            .release();
        qml.load(&QUrl::from("qrc:/qt/qml/Saphirre/Space/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
