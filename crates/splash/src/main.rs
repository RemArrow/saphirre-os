// SPDX-FileCopyrightText: 2011 Ivan Cukic <ivan.cukic@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! The splash screen, in place of KDE's program with the same name. The pictures come from the theme.
mod stage;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use saphirre_kde::config::Config;
use saphirre_kde::mime::data_folders;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::OnceLock;

const HELP: &str = "ksplashqml [--test] [THEME]: covers the screens until the desktop is there
  --test   show all stages one after the other; a click ends it";
/// Every other theme can do without its own.
const BREEZE: &str = "org.kde.breeze.desktop";

struct Wish {
    is_test: bool,
    /// The theme's picture, and Breeze's in case the other one is broken
    scripts: Vec<PathBuf>,
}

static WISH: OnceLock<Wish> = OnceLock::new();

/// The theme for this, or else that of the desktop
fn theme() -> String {
    let settings = Config::open("ksplashrc");
    if settings.get("KSplash", "Engine", "KSplashQML".to_owned()) == "KSplashQML"
        && let Some(theme) = settings.text("KSplash", "Theme").filter(|t| !t.is_empty())
    {
        return theme;
    }
    Config::open("kdeglobals").get("KDE", "LookAndFeelPackage", BREEZE.to_owned())
}

fn scripts(theme: &str) -> Vec<PathBuf> {
    let folders = data_folders();
    let find = |theme: &str| folders.iter().map(|f| f.join("plasma/look-and-feel").join(theme).join("contents/splash/Splash.qml")).find(|f| f.exists());
    let mut all: Vec<_> = [theme, BREEZE].into_iter().filter_map(find).collect();
    all.dedup();
    all
}

fn main() -> ExitCode {
    let (mut is_test, mut wanted) = (false, None);
    for arg in std::env::args().skip(1) {
        match &*arg {
            "--test" => is_test = true,
            // KDE's knows these, but they don't do anything.
            "--window" | "--nofork" | "--pid" => {}
            "-h" | "--help" => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            _ if arg.starts_with('-') => {
                eprintln!("what is {arg}?\n{HELP}");
                return ExitCode::FAILURE;
            }
            _ => wanted = Some(arg),
        }
    }
    let theme = wanted.filter(|t| !t.is_empty()).unwrap_or_else(theme);
    let scripts = scripts(&theme);
    if scripts.is_empty() {
        eprintln!("the theme {theme} has no splash screen, and Breeze isn't there");
        return ExitCode::FAILURE;
    }
    let _ = WISH.set(Wish { is_test, scripts });
    let mut app = QGuiApplication::new();
    if let Some(app) = app.as_mut() {
        app.set_application_name(&QString::from("ksplash"));
    }
    let mut qml = QQmlApplicationEngine::new();
    if let Some(mut qml) = qml.as_mut() {
        stage::qobject::translate(qml.as_mut());
        qml.load(&QUrl::from("qrc:/qt/qml/Saphirre/Splash/qml/Main.qml"));
    }
    app.as_mut().map_or(ExitCode::FAILURE, |app| u8::try_from(app.exec()).map_or(ExitCode::FAILURE, ExitCode::from))
}
