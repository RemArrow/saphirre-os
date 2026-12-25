// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connection to the agent, which is standard input in both directions.
use cxx_qt::{CxxQtType, QObject, Threading};
use cxx_qt_lib::QString;
use saphirre_kde::text::Texts;
use saphirre_polkit_agent::{FromWindow, KDE, ToWindow};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::pin::Pin;
use std::sync::OnceLock;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("kde.h");
        #[cxx_name = "belongTo"]
        unsafe fn belong_to(window: *mut QObject, handle: &QString);
        #[cxx_name = "comeForward"]
        unsafe fn come_forward(window: *mut QObject, token: &QString);
        fn ring(text: &QString);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// What is wanted, as JSON.
        #[qproperty(QString, ask, READ, CONSTANT)]
        type Talk = super::TalkRust;

        #[qinvokable]
        fn words(&self, text: &QString) -> QString;
        #[qinvokable]
        fn password(&self, password: &QString);
        #[qinvokable]
        fn user(&self, index: i32);
        #[qinvokable]
        fn cancel(&self);
        /// Before the window is shown: whose it is, and the sound.
        #[qinvokable]
        unsafe fn begin(&self, window: *mut QObject);
        #[qinvokable]
        unsafe fn parent_window(&self, window: *mut QObject, handle: &QString);
        #[qinvokable]
        unsafe fn token(&self, window: *mut QObject, token: &QString);

        /// The agent said something. The kinds are those of `ToWindow`.
        #[qsignal]
        fn said(self: Pin<&mut Self>, kind: QString, text: QString);
    }

    impl cxx_qt::Threading for Talk {}
    impl cxx_qt::Initialize for Talk {}
}

struct Agent {
    ask: saphirre_polkit_agent::Ask,
    stream: UnixStream,
}

static AGENT: OnceLock<Agent> = OnceLock::new();

/// Wait until the agent has said what this is about.
pub fn listen() -> anyhow::Result<()> {
    let mut stream = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    let mut line = Vec::new();
    // Byte by byte, because what comes after it is read elsewhere.
    let mut byte = [0];
    while stream.read(&mut byte)? == 1 && byte[0] != b'\n' {
        line.push(byte[0]);
    }
    let ToWindow::Ask(ask) = serde_json::from_slice(&line)? else { anyhow::bail!("this is only for the password agent") };
    let _ = AGENT.set(Agent { ask, stream });
    Ok(())
}

fn tell(what: &FromWindow) {
    if let Some(a) = AGENT.get()
        && let Ok(mut line) = serde_json::to_vec(what)
    {
        line.push(b'\n');
        let _ = (&a.stream).write_all(&line);
        line.fill(0);
        std::hint::black_box(&line);
    }
}

pub struct TalkRust {
    ask: QString,
    words: Texts,
}

impl Default for TalkRust {
    fn default() -> Self {
        let ask = AGENT.get().and_then(|a| serde_json::to_string(&a.ask).ok()).unwrap_or_default();
        Self { ask: QString::from(ask), words: Texts::load(KDE) }
    }
}

impl cxx_qt::Initialize for qobject::Talk {
    fn initialize(self: Pin<&mut Self>) {
        let ui = self.qt_thread();
        let Some(stream) = AGENT.get().and_then(|a| a.stream.try_clone().ok()) else { return };
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                let Ok(what) = serde_json::from_str(&line) else { continue };
                let (kind, text) = match what {
                    ToWindow::Ask(_) => continue,
                    ToWindow::Question => ("question", String::new()),
                    ToWindow::Failed => ("failed", String::new()),
                    ToWindow::Problem(t) => ("problem", t),
                    ToWindow::Info(t) => ("info", t),
                    ToWindow::Parent(t) => ("parent", t),
                    ToWindow::Token(t) => ("token", t),
                };
                let _ = ui.queue(move |talk| talk.said(QString::from(kind), QString::from(text)));
            }
            // The agent has its answer, or is gone.
            std::process::exit(0);
        });
    }
}

impl qobject::Talk {
    fn words(&self, text: &QString) -> QString { QString::from(self.rust().words.get("", &text.to_string())) }

    fn password(&self, password: &QString) { tell(&FromWindow::Password(password.to_string())); }

    fn user(&self, index: i32) { tell(&FromWindow::User(index.max(0) as usize)); }

    fn cancel(&self) { tell(&FromWindow::Cancel); }

    unsafe fn begin(&self, window: *mut QObject) {
        if let Some(a) = AGENT.get().filter(|a| !a.ask.parent.is_empty()) {
            unsafe { qobject::belong_to(window, &QString::from(&a.ask.parent)) };
        }
        qobject::ring(&self.words(&QString::from("Authentication Required")));
    }

    unsafe fn parent_window(&self, window: *mut QObject, handle: &QString) { unsafe { qobject::belong_to(window, handle) } }

    unsafe fn token(&self, window: *mut QObject, token: &QString) { unsafe { qobject::come_forward(window, token) } }
}
