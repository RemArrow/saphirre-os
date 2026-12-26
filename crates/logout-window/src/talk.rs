// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window knows, and what somebody wants
use cxx_qt::QObject;
use cxx_qt_lib::{QString, QUrl};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("kde.h");
        fn prepare(engine: Pin<&mut QQmlApplicationEngine>, facts: &QString);
        #[cxx_name = "blur"]
        unsafe fn blur_behind(window: *mut QObject);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type Talk = super::TalkRust;

        /// The screen of the theme, or the one after that. Empty if there are no more.
        #[qinvokable]
        fn script(&self, number: i32) -> QUrl;
        #[qinvokable]
        fn want(&self, wish: &QString);
        #[qinvokable]
        unsafe fn blur(&self, window: *mut QObject);
    }
}

pub struct Link {
    pub scripts: Vec<PathBuf>,
    pub wishes: Sender<String>,
}

pub static LINK: OnceLock<Link> = OnceLock::new();

#[derive(Default)]
pub struct TalkRust;

impl qobject::Talk {
    fn script(&self, number: i32) -> QUrl {
        let all = LINK.get().map(|l| &*l.scripts).unwrap_or_default();
        usize::try_from(number).ok().and_then(|n| all.get(n)).map(|f| QUrl::from_local_file(&QString::from(&*f.to_string_lossy()))).unwrap_or_default()
    }

    fn want(&self, wish: &QString) {
        if let Some(link) = LINK.get() {
            let _ = link.wishes.send(wish.to_string());
        }
    }

    unsafe fn blur(&self, window: *mut QObject) { unsafe { qobject::blur_behind(window) } }
}
