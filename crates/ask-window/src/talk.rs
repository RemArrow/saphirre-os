// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connection to the service, which is standard input in both directions.
use cxx_qt::Threading;
use cxx_qt_lib::QString;
use saphirre_kde::ask::{Ask, Reply};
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
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// What to ask, as JSON
        #[qproperty(QString, ask, READ, CONSTANT)]
        type Talk = super::TalkRust;

        /// That's all: a list of texts, as JSON. The program ends.
        #[qinvokable]
        fn reply(&self, texts: &QString, kept: bool, without: bool);
        #[qinvokable]
        fn other(&self);
        #[qinvokable]
        fn cancel(&self);

        /// Somebody wants the same again, and may not have seen this window.
        #[qsignal]
        fn wanted(self: Pin<&mut Self>);
    }

    impl cxx_qt::Threading for Talk {}
    impl cxx_qt::Initialize for Talk {}
}

struct Service {
    ask: Ask,
    stream: UnixStream,
}

static SERVICE: OnceLock<Service> = OnceLock::new();

/// Wait until the service has said what this is about.
pub fn listen() -> anyhow::Result<()> {
    let mut stream = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    let mut line = Vec::new();
    // Byte by byte, because what comes after it is read elsewhere.
    let mut byte = [0];
    while stream.read(&mut byte)? == 1 && byte[0] != b'\n' {
        line.push(byte[0]);
    }
    let _ = SERVICE.set(Service { ask: serde_json::from_slice(&line)?, stream });
    Ok(())
}

pub struct TalkRust {
    ask: QString,
}

impl Default for TalkRust {
    fn default() -> Self { Self { ask: QString::from(&SERVICE.get().and_then(|s| serde_json::to_string(&s.ask).ok()).unwrap_or_default()) } }
}

impl cxx_qt::Initialize for qobject::Talk {
    fn initialize(self: Pin<&mut Self>) {
        let ui = self.qt_thread();
        let Some(stream) = SERVICE.get().and_then(|s| s.stream.try_clone().ok()) else { return };
        std::thread::spawn(move || {
            for _ in BufReader::new(stream).lines().map_while(Result::ok) {
                let _ = ui.queue(|talk| talk.wanted());
            }
            // The service doesn't want to know any more, or is gone.
            std::process::exit(0);
        });
    }
}

fn say(reply: &Reply) {
    if let Some(s) = SERVICE.get()
        && let Ok(mut line) = serde_json::to_vec(reply)
    {
        line.push(b'\n');
        let _ = (&s.stream).write_all(&line);
    }
    std::process::exit(0);
}

impl qobject::Talk {
    fn reply(&self, texts: &QString, kept: bool, without: bool) {
        match serde_json::from_str(&texts.to_string()) {
            Ok(texts) => say(&Reply { texts, kept, without, other: false }),
            Err(_) => self.cancel(),
        }
    }

    fn other(&self) { say(&Reply { texts: Vec::new(), kept: false, without: false, other: true }) }

    fn cancel(&self) { std::process::exit(0) }
}
