// SPDX-FileCopyrightText: 2010 Ivan Cukic <ivan.cukic@kde.org>
// SPDX-FileCopyrightText: 2013 Martin Klapetek <mklapetek@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! How far the desktop is. Its parts say so, in any order, each with a name of its own.
use crate::WISH;
use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{QString, QUrl};
use std::pin::Pin;
use std::thread;

/// These are over when we start.
const BEFORE: [&str; 3] = ["initial", "kcminit", "wm"];

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("kde.h");
        fn translate(engine: Pin<&mut QQmlApplicationEngine>);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// How many parts are ready
        #[qproperty(i32, now, READ, NOTIFY)]
        /// Only to look at
        #[qproperty(bool, test, READ, CONSTANT)]
        type Stage = super::StageRust;

        /// The picture of the theme, or the one after that. Empty if there are no more.
        #[qinvokable]
        fn script(&self, number: i32) -> QUrl;
        /// The windows are there.
        #[qinvokable]
        fn begin(self: Pin<&mut Self>);
        /// As if another part was ready
        #[qinvokable]
        fn next(self: Pin<&mut Self>);
    }

    impl cxx_qt::Threading for Stage {}
}

pub struct StageRust {
    now: i32,
    test: bool,
    ready: Vec<String>,
}

impl Default for StageRust {
    fn default() -> Self { Self { now: 0, test: WISH.get().is_some_and(|w| w.is_test), ready: Vec::new() } }
}

struct Splash(CxxQtThread<qobject::Stage>);

#[zbus::interface(name = "org.kde.KSplash")]
impl Splash {
    #[zbus(name = "setStage")]
    fn stage(&self, stage: String) { let _ = self.0.queue(move |all| all.reach(stage)); }
}

fn listen(ui: CxxQtThread<qobject::Stage>) -> zbus::Result<()> {
    let _bus = zbus::blocking::connection::Builder::session()?.serve_at("/KSplash", Splash(ui))?.name("org.kde.KSplash")?.build()?;
    loop {
        thread::park();
    }
}

impl qobject::Stage {
    fn script(&self, number: i32) -> QUrl {
        let all = WISH.get().map(|w| &*w.scripts).unwrap_or_default();
        usize::try_from(number).ok().and_then(|n| all.get(n)).map(|f| QUrl::from_local_file(&QString::from(&*f.to_string_lossy()))).unwrap_or_default()
    }

    fn begin(mut self: Pin<&mut Self>) {
        let ui = self.qt_thread();
        thread::spawn(move || {
            if let Err(e) = listen(ui) {
                eprintln!("nobody can say how far the desktop is: {e}");
            }
        });
        for name in BEFORE {
            self.as_mut().reach(name.to_owned());
        }
    }

    /// One after the other, because themes do something at some of them.
    fn next(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().now += 1;
        self.now_changed();
    }

    fn reach(mut self: Pin<&mut Self>, name: String) {
        if !self.rust().ready.contains(&name) {
            self.as_mut().rust_mut().ready.push(name);
            self.next();
        }
    }
}
