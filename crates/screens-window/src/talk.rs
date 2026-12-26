// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window knows, and what somebody chooses
use crate::displays::{self, Display, Wish};
use cxx_qt::Threading;
use cxx_qt_lib::QString;
use std::pin::Pin;
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, OnceLock};
use std::thread;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("kde.h");
        fn prepare(engine: Pin<&mut QQmlApplicationEngine>);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type Talk = super::TalkRust;

        /// How many screens there are, and the one for the window
        #[qsignal]
        fn found(self: Pin<&mut Self>, count: i32, place: QString);
        /// Somebody has pressed the key again.
        #[qsignal]
        fn again(self: Pin<&mut Self>);
        /// Nobody needs the window any more, or its choice is done.
        #[qsignal]
        fn over(self: Pin<&mut Self>);

        #[qinvokable]
        fn begin(self: Pin<&mut Self>);
        /// `over` comes when that's done.
        #[qinvokable]
        fn choose(&self, wish: &QString);
    }

    impl cxx_qt::Threading for Talk {}
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Call {
    Show,
    Hide,
}

/// What comes over the bus after the first call
pub static CALLS: OnceLock<Mutex<Receiver<Call>>> = OnceLock::new();

#[derive(Default)]
pub struct TalkRust;

impl qobject::Talk {
    fn begin(self: Pin<&mut Self>) {
        let ui = self.qt_thread();
        thread::spawn(move || {
            let tell = |all: Vec<Display>| {
                let place = displays::place(&all).map(|d| d.name.clone()).unwrap_or_default();
                let _ = ui.queue(move |talk| talk.found(i32::try_from(all.len()).unwrap_or_default(), QString::from(place)));
            };
            if let Err(e) = displays::watch(tell) {
                eprintln!("the screens aren't known: {e:#}");
                let _ = ui.queue(|talk| talk.over());
            }
        });
        let ui = self.qt_thread();
        thread::spawn(move || {
            let calls = CALLS.get().and_then(|c| c.lock().ok());
            for call in calls.iter().flat_map(|c| c.iter()) {
                let _ = ui.queue(move |talk| if call == Call::Show { talk.again() } else { talk.over() });
            }
        });
    }

    fn choose(&self, wish: &QString) {
        let wish = match &*wish.to_string() {
            "external" => Some(Wish::External),
            "builtIn" => Some(Wish::BuiltIn),
            "mirror" => Some(Wish::Mirror),
            "left" => Some(Wish::Left),
            "right" => Some(Wish::Right),
            _ => None,
        };
        let ui = self.qt_thread();
        thread::spawn(move || {
            if let Some(Err(e)) = wish.map(displays::arrange) {
                eprintln!("{e:#}");
            }
            let _ = ui.queue(|talk| talk.over());
        });
    }
}
