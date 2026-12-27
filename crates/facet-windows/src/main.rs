// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT AND GPL-3.0-or-later

//! The windows that the compositor opens, in place of KWin's `kwin_killer_helper` and `kwin_dialog_helper`: a program doesn't
//! answer any more, and how to get back a window that covers the screen. It's one program with two names.
mod ask;
mod killer;
mod talk;
mod undo;
mod words;

use anyhow::{Context, Result};
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use killer::Program;
use saphirre_kde::text::{QtTexts, Texts};
use std::path::Path;
use std::process::ExitCode;
use talk::{About, QUESTION, Question, qobject};
use words::Words;

/// Which window it is
enum Kind {
    Killer(Program),
    Undo(&'static undo::Message),
}

fn run() -> Result<ExitCode> {
    let all: Vec<_> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    let (own, rest) = all.split_first().context("no name")?;
    let is_undo = Path::new(own).file_name().is_some_and(|n| n == undo::NAME);
    let (name, options) = if is_undo { (undo::NAME, &undo::OPTIONS[..]) } else { (killer::NAME, &killer::OPTIONS[..]) };
    let texts = Texts::load("kwin");
    let words = match Words::read(rest, options) {
        Ok(words) => words,
        Err(_) if rest.iter().any(|w| matches!(&**w, "-h" | "--help" | "--help-all")) => {
            println!("{name} --{} ...", options.join(" ... --"));
            return Ok(ExitCode::SUCCESS);
        }
        Err(_) if rest.iter().any(|w| matches!(&**w, "-v" | "--version")) => {
            println!("{name} {}", env!("CARGO_PKG_VERSION"));
            return Ok(ExitCode::SUCCESS);
        }
        Err(wrong) => {
            eprintln!("{name}: {wrong}?");
            return Ok(ExitCode::FAILURE);
        }
    };
    let kind = if is_undo { undo::message(&words).map(Kind::Undo) } else { Program::new(&words).map(Kind::Killer) };
    let (Some(kind), Some(window)) = (kind, words.get("wid")) else {
        println!("{}", texts.get("", "This helper utility is not supposed to be called directly."));
        return Ok(ExitCode::FAILURE);
    };
    let time = words.get("timestamp").and_then(|t| t.parse().ok()).unwrap_or(0);

    let mut app = QApplication::new();
    let mut qt = app.as_mut().context("no Qt")?;
    qt.as_mut().set_application_name(&name.into());
    qt.as_mut().set_organization_domain(&"kde.org".into());
    // The rules for windows go by this name.
    QGuiApplication::set_desktop_file_name(&if is_undo { "org.kde.kwin.dialoghelper" } else { "org.kde.kwin.killer" }.into());
    let (ask, about) = match kind {
        Kind::Killer(program) => (killer::ask(&words, &program, &texts), About::Killer(program)),
        Kind::Undo(message) => {
            let ok = QtTexts::load("kwidgetsaddons6_qt").get("KStandardGuiItem", "&OK");
            (undo::ask(message, &texts, ok, |action| qobject::keys_for(&action.into()).to_string()), About::Undo)
        }
    };
    qt.as_mut().set_application_display_name(&QString::from(&ask.name));
    qobject::set_icon(&if is_undo { "kwin" } else { "tools-report-bug" }.into());
    let _ = QUESTION.set(Question { ask, about, window: window.into(), time });
    let mut qml = QQmlApplicationEngine::new();
    let mut engine = qml.as_mut().context("no Qt")?;
    engine.as_mut().on_object_creation_failed(|_, _| {
        eprintln!("the window could not be opened");
        std::process::exit(1);
    }).release();
    engine.load(&QUrl::from("qrc:/qt/qml/Saphirre/FacetWindows/qml/Main.qml"));
    let code = qt.exec();
    talk::finish();
    Ok(ExitCode::from(u8::try_from(code).unwrap_or(1)))
}

fn main() -> ExitCode {
    run().unwrap_or_else(|e| {
        eprintln!("{e:#}");
        ExitCode::FAILURE
    })
}
