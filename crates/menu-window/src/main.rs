// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shows the menus of a program next to the button in its title bar. crates/modules starts it and says which, on standard
//! input: `show X Y ACTION SERVICE PATH` and `hide`. It answers with `shown SERVICE PATH` and `hidden SERVICE PATH`.
mod menu;
mod program;
mod talk;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;

fn main() {
    let mut app = QApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("menu-window"));
        QGuiApplication::set_desktop_file_name(&QString::from("org.kde.plasmashell"));
    }
    talk::qobject::stay();
    let mut qml = QQmlApplicationEngine::new();
    if let Some(mut qml) = qml.as_mut() {
        qml.as_mut()
            .on_object_creation_failed(|_, _| {
                eprintln!("the menu could not be made");
                std::process::exit(1);
            })
            .release();
        qml.load(&QUrl::from("qrc:/qt/qml/Saphirre/Menus/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
