// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Between the window and `saphirre-login`, which looks at the passwords.
use crate::facts;
use cxx_qt::{QObject, Threading};
use cxx_qt_lib::QString;
use saphirre_login::settings::Settings;
use saphirre_login::words::{Answer, Wish};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::pin::Pin;
use std::sync::{Mutex, OnceLock, PoisonError};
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
        #[cxx_name = "darken"]
        fn darken_screens();
        #[cxx_name = "paper"]
        unsafe fn put_paper(into: *mut QObject, files: &QString);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// What `facts` has found, as JSON
        #[qproperty(QString, facts, READ, CONSTANT)]
        type Talk = super::TalkRust;

        /// From now on, somebody hears the signals.
        #[qinvokable]
        fn begin(self: Pin<&mut Self>);
        #[qinvokable]
        fn enter(&self, user: &QString, password: &QString, session: &QString, is_x11: bool);
        /// The name of one of the login service's methods
        #[qinvokable]
        fn want(self: Pin<&mut Self>, wish: &QString);
        #[qinvokable]
        fn darken(&self);
        #[qinvokable]
        unsafe fn paper(&self, into: *mut QObject);

        #[qsignal]
        fn welcome(self: Pin<&mut Self>);
        #[qsignal]
        fn refused(self: Pin<&mut Self>);
        #[qsignal]
        fn says(self: Pin<&mut Self>, text: &QString);
    }

    impl cxx_qt::Threading for Talk {}
}

pub struct Link {
    pub stream: UnixStream,
    pub facts: String,
    /// Who tries to log in, and with which session
    pub attempt: Mutex<(String, String)>,
}

pub static LINK: OnceLock<Link> = OnceLock::new();

pub struct TalkRust {
    facts: QString,
}

impl Default for TalkRust {
    fn default() -> Self { Self { facts: QString::from(LINK.get().map_or("{}", |l| &l.facts)) } }
}

fn tell(wish: &Wish) {
    if let Some(link) = LINK.get()
        && let Err(e) = (&link.stream).write_all(&wish.bytes())
    {
        eprintln!("saphirre-login doesn't listen: {e}");
    }
}

impl qobject::Talk {
    fn begin(self: Pin<&mut Self>) {
        let (ui, Some(link)) = (self.qt_thread(), LINK.get()) else { return };
        thread::spawn(move || {
            loop {
                let queued = match Answer::read(&mut &link.stream) {
                    Ok(Answer::Welcome) => {
                        let (user, session) = &*link.attempt.lock().unwrap_or_else(PoisonError::into_inner);
                        facts::remember(user, session).unwrap_or_else(|e| eprintln!("the next login screen won't know who was here: {e:#}"));
                        ui.queue(|talk| talk.welcome())
                    }
                    Ok(Answer::Refused) => ui.queue(|talk| talk.refused()),
                    Ok(Answer::Says(text)) => ui.queue(move |talk| talk.says(&QString::from(&text))),
                    // Without it, nobody can log in here. Whoever looks after us shows another one.
                    Err(e) => {
                        eprintln!("saphirre-login is gone: {e:#}");
                        std::process::exit(1);
                    }
                };
                if queued.is_err() {
                    return;
                }
            }
        });
        tell(&Wish::Hello);
    }

    fn enter(&self, user: &QString, password: &QString, session: &QString, is_x11: bool) {
        let (user, session) = (user.to_string(), session.to_string());
        if let Some(link) = LINK.get() {
            *link.attempt.lock().unwrap_or_else(PoisonError::into_inner) = (user.clone(), session.clone());
        }
        tell(&Wish::Login { user, password: password.to_string().into(), is_x11, session });
    }

    fn want(self: Pin<&mut Self>, wish: &QString) {
        let (ui, wish) = (self.qt_thread(), wish.to_string());
        thread::spawn(move || {
            if let Err(e) = facts::fulfil(&wish) {
                let text = format!("{e:#}");
                let _ = ui.queue(move |talk| talk.says(&QString::from(&text)));
            }
        });
    }

    fn darken(&self) { qobject::darken_screens(); }

    unsafe fn paper(&self, into: *mut QObject) {
        let files: Vec<_> = Settings::files().iter().map(|f| f.to_string_lossy().into_owned()).collect();
        unsafe { qobject::put_paper(into, &QString::from(&files.join("\n"))) }
    }
}
