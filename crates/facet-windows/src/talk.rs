// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window knows, and what happens after a click.
use crate::ask::Ask;
use crate::killer::{self, End, Program};
use crate::undo;
use cxx_qt::{CxxQtThread, CxxQtType, QObject, Threading};
use cxx_qt_lib::QString;
use rustix::process::Pid;
use saphirre_kde::notify::Event;
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};
use std::thread::{self, JoinHandle};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("kde.h");
        #[cxx_name = "setIcon"]
        fn set_icon(name: &QString);
        #[cxx_name = "belongTo"]
        unsafe fn belong_to(window: *mut QObject, handle: &QString, time: u32);
        #[cxx_name = "endAsRoot"]
        unsafe fn end_as_root(window: *mut QObject, pid: i32, done: fn(bool));
        #[cxx_name = "keysFor"]
        fn keys_for(action: &QString) -> QString;
        /// Ending in any other way is a crash now and then: Qt still has threads.
        fn quit(code: i32);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// What to ask, as JSON
        #[qproperty(QString, ask, READ, CONSTANT)]
        /// The program is about to end.
        #[qproperty(bool, busy, READ, NOTIFY)]
        /// Why it's still there after a click
        #[qproperty(QString, problem, READ, NOTIFY)]
        type Talk = super::TalkRust;

        /// Before the window is shown: whose it is, and the sound
        #[qinvokable]
        unsafe fn begin(&self, window: *mut QObject);
        /// The usual button or a closed window, and whether the box is ticked
        #[qinvokable]
        fn leave(self: Pin<&mut Self>, never_again: bool);
        /// The other one
        #[qinvokable]
        fn act(self: Pin<&mut Self>);
        /// It isn't allowed to end the program, but somebody with the password is.
        #[qsignal]
        fn forbidden(self: Pin<&mut Self>);
        #[qinvokable]
        unsafe fn ask_for_password(self: Pin<&mut Self>, window: *mut QObject);
    }

    impl cxx_qt::Threading for Talk {}
}

pub enum About {
    Killer(Program),
    Undo,
}

pub struct Question {
    pub ask: Ask,
    pub about: About,
    /// The window that this is about
    pub window: String,
    /// When somebody has done something to it, for X
    pub time: u32,
}

pub static QUESTION: OnceLock<Question> = OnceLock::new();
static WINDOW: OnceLock<CxxQtThread<qobject::Talk>> = OnceLock::new();
static ENDING: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

pub struct TalkRust {
    ask: QString,
    busy: bool,
    problem: QString,
    /// The window was closed before the program has ended. Whoever has said that it should go still means it.
    is_closed: bool,
}

impl Default for TalkRust {
    fn default() -> Self { Self { ask: QString::from(QUESTION.get().and_then(|q| serde_json::to_string(&q.ask).ok()).unwrap_or_default()), busy: false, problem: QString::default(), is_closed: false } }
}

/// Qt can end before the program does.
pub fn finish() {
    if let Some(ending) = ENDING.lock().ok().and_then(|mut e| e.take()) {
        let _ = ending.join();
    }
}

/// Whether the program is gone. If somebody doesn't know the password, they can try once more.
fn done(is_gone: bool) {
    let _ = WINDOW.get().map(|w| w.queue(move |talk| if is_gone || talk.is_closed { qobject::quit(0) } else { talk.set_busy(false) }));
}

impl qobject::Talk {
    fn set_busy(mut self: Pin<&mut Self>, busy: bool) {
        self.as_mut().rust_mut().busy = busy;
        self.busy_changed();
    }

    /// Nothing has happened, and people can read why.
    fn stay(mut self: Pin<&mut Self>, problem: &str) {
        self.as_mut().rust_mut().problem = QString::from(problem);
        self.as_mut().problem_changed();
        self.set_busy(false);
    }

    unsafe fn begin(&self, window: *mut QObject) {
        let Some(question) = QUESTION.get() else { return };
        unsafe { qobject::belong_to(window, &QString::from(&question.window), question.time) };
        let _ = Event::new("plasma_workspace", if matches!(question.about, About::Undo) { "messageQuestion" } else { "messageWarning" }).sound();
    }

    fn leave(mut self: Pin<&mut Self>, never_again: bool) {
        if self.busy {
            self.as_mut().rust_mut().is_closed = true;
            return;
        }
        if never_again && let Err(e) = undo::never_again() {
            eprintln!("this will be asked again: {e:#}");
        }
        qobject::quit(0);
    }

    fn act(mut self: Pin<&mut Self>) {
        let Some(About::Killer(program)) = QUESTION.get().map(|q| &q.about) else { return qobject::quit(undo::UNDO.into()) };
        if self.busy {
            return;
        }
        self.as_mut().set_busy(true);
        let window = self.qt_thread();
        let ending = thread::spawn(move || {
            let end = program.end();
            let _ = window.queue(move |talk| match end {
                End::NotAllowed if !talk.is_closed => talk.forbidden(),
                End::NotReached if !talk.is_closed => talk.stay(&killer::not_reached()),
                _ => qobject::quit(0),
            });
        });
        let _ = ENDING.lock().map(|mut e| *e = Some(ending));
    }

    unsafe fn ask_for_password(self: Pin<&mut Self>, window: *mut QObject) {
        let _ = WINDOW.set(self.qt_thread());
        match QUESTION.get().map(|q| &q.about) {
            Some(About::Killer(program)) if program.is_there() => unsafe { qobject::end_as_root(window, Pid::as_raw(Some(program.pid)), done) },
            _ => qobject::quit(0),
        }
    }
}
