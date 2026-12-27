// SPDX-FileCopyrightText: 2012 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! The search field that Alt+Space opens, in place of KDE's `krunner`. What it finds comes from KDE's runners, and the list
//! with that from Milou. The bus starts it when somebody needs it for the first time, and then it stays.
mod bus;
mod talk;
mod words;

use anyhow::{Context, Result};
use cxx_qt_lib::{QCoreApplication, QGuiApplication, QList, QString};
use cxx_qt_lib_extras::QApplication;
use saphirre_kde::config::{Config, written};
use saphirre_kde::text::Texts;
use std::env;
use std::process::ExitCode;
use talk::{LINK, Link, qobject};
use words::Words;

fn list(texts: &Texts) {
    let _app = QCoreApplication::new();
    let title = texts.get("Header for command line output", "Available KRunner plugins, pluginId");
    println!("{title}\n{}", "-".repeat(title.encode_utf16().count()));
    for runner in QList::<QString>::from(&qobject::runners()).iter() {
        println!("{runner}");
    }
}

fn run() -> Result<u8> {
    let command: Vec<_> = env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    let words = Words::read(command.get(1..).unwrap_or_default());
    let texts = Texts::load("krunner");
    if let Some(wrong) = &words.wrong {
        eprintln!("{wrong}");
        return Ok(1);
    } else if words.is_version {
        println!("krunner {}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    } else if words.is_help {
        print!("{}", words::help(&texts));
        return Ok(0);
    } else if words.is_list {
        list(&texts);
        return Ok(0);
    }
    if !Config::open("krunnerrc").get("KDE Action Restrictions", "run_command", true) {
        return Ok(255);
    }
    // When the compositor ends, so do we. Qt can bring back windows, but not one at the edge of the screen.
    // SAFETY: There are no other threads yet.
    unsafe {
        env::remove_var("QT_WAYLAND_RECONNECT");
        env::set_var("QT_WAYLAND_DISABLE_FIXED_POSITIONS", "");
    }
    let (ask, asks) = async_channel::unbounded();
    ask.try_send(words.wish().into())?;
    let bus = zbus::blocking::Connection::session()?;
    if let Some(code) = async_io::block_on(bus::claim(bus.inner(), &command, &words, ask))? {
        return Ok(code);
    }
    let _ = LINK.set(Link { bus: bus.inner().clone(), asks });

    qobject::set_up();
    let mut app = QApplication::new();
    let mut qt = app.as_mut().context("no Qt")?;
    // The runners look for their settings by this name.
    qt.as_mut().set_application_name(&"krunner".into());
    qt.as_mut().set_application_display_name(&(&texts.get("", "KRunner")).into());
    qt.as_mut().set_application_version(&env!("CARGO_PKG_VERSION").into());
    qt.as_mut().set_organization_domain(&"kde.org".into());
    QGuiApplication::set_desktop_file_name(&"org.kde.krunner".into());
    // SAFETY: Since version 2.41 of the C library, others can read the variables meanwhile. Programs that somebody starts
    // from here do come back with a new compositor.
    unsafe {
        env::remove_var("QT_WAYLAND_DISABLE_FIXED_POSITIONS");
        env::set_var("QT_WAYLAND_RECONNECT", "1");
    }
    let stage = qobject::build();
    // Without a window, the next one who asks may have more luck with a new program.
    anyhow::ensure!(!stage.is_null(), "there is no window");
    let code = qt.exec();
    // KRunner's library remembers now what was used how often.
    drop(stage);
    async_io::block_on(written());
    Ok(u8::try_from(code).unwrap_or(1))
}

fn main() -> ExitCode {
    run().map_or_else(|e| {
        eprintln!("{e:#}");
        ExitCode::FAILURE
    }, ExitCode::from)
}
