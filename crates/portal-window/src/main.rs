// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Asks a person what a program may have. Only the portal starts it, see crates/portal/src/questions.rs.
mod talk;
mod trigger;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use saphirre_portal::What;

/// The rules for windows go by this name. Its `.desktop` file says that we take pictures of the screen.
const NAME: &str = "org.freedesktop.impl.portal.desktop.saphirre.window";

fn main() -> anyhow::Result<()> {
    let mut app = QApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("saphirre-portal-window"));
        QGuiApplication::set_desktop_file_name(&QString::from(NAME));
    }
    let ask = talk::listen()?;
    if let What::Mail(letter) = &ask.what {
        talk::qobject::show_letter(&QString::from(&serde_json::to_string(letter)?));
        let is_shown = app.as_mut().is_some_and(|app| app.exec() == 0);
        talk::say(is_shown);
    }
    let mut qml = QQmlApplicationEngine::new();
    if let Some(mut qml) = qml.as_mut() {
        qml.as_mut()
            .on_object_creation_failed(|_, _| {
                eprintln!("the window for a question could not be opened");
                std::process::exit(1);
            })
            .release();
        qml.load(&QUrl::from("qrc:/qt/qml/Saphirre/Portal/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
    Ok(())
}
