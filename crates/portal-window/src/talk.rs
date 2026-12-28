// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connection to the portal, which is standard input in both directions.
use crate::trigger;
use cxx_qt::{QObject, Threading};
use cxx_qt_lib::{QString, QVariant};
use saphirre_kde::service;
use saphirre_portal::{Ask, Reply, What, camera};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, OnceLock, PoisonError};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("kde.h");
        #[cxx_name = "belongTo"]
        unsafe fn belong_to(window: *mut QObject, parent: &QString);
        #[cxx_name = "iconFile"]
        fn icon_file(name: &QString, size: i32) -> QString;
        #[cxx_name = "showLetter"]
        fn show_letter(letter: &QString);
        #[cxx_name = "findPrograms"]
        fn find_programs(kind: &QString, wanted: &QString) -> QString;
        #[cxx_name = "findMorePrograms"]
        fn find_more_programs(kind: &QString);
        #[cxx_name = "watchPrograms"]
        unsafe fn watch_programs(talk: *mut QObject);
        #[cxx_name = "chooseProgram"]
        unsafe fn choose_program(talk: *mut QObject, window: *mut QObject, id: &QString, kind: &QString);
        #[cxx_name = "keysOf"]
        fn keys_of(numbers: &QString) -> QVariant;
        #[cxx_name = "numbersOf"]
        fn numbers_of(keys: &QVariant) -> QString;
        #[cxx_name = "takerOf"]
        fn taker_of(numbers: &QString) -> QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// What to ask, as JSON
        #[qproperty(QString, ask, READ, CONSTANT)]
        type Talk = super::TalkRust;

        /// Before the window is there: whose it is
        #[qinvokable]
        unsafe fn begin(&self, window: *mut QObject);
        /// Where the picture for this name is
        #[qinvokable]
        fn icon(&self, name: &QString, size: i32) -> QString;
        /// That's all: a `Reply` as JSON. The program ends.
        #[qinvokable]
        fn reply(&self, reply: &QString);
        /// All programs for "Open with", as JSON
        #[qinvokable]
        fn programs(&self, kind: &QString, wanted: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "findMore"]
        fn find_more(&self, kind: &QString);
        /// Somebody has picked this one, also for all files of this kind if there is one. That's all, too.
        #[qinvokable]
        unsafe fn choose(&self, talk: *mut QObject, window: *mut QObject, id: &QString, kind: &QString);
        /// Says when there are other programs. This and `choose` need to know what `Talk` is in C++.
        #[qinvokable]
        unsafe fn watch(&self, talk: *mut QObject);
        #[qinvokable]
        fn chosen(&self, id: &QString, token: &QString);
        /// The portal has other choices, as JSON. Without any, there are other programs.
        #[qsignal]
        fn offered(self: Pin<&mut Self>, choices: QString);
        /// A picture of the screen, without our window. It goes into this folder, and `taken` says what it's called.
        #[qinvokable]
        fn take(&self, area: i32, pointer: bool, borders: bool, folder: &QString);
        /// Without a name, it hasn't worked.
        #[qsignal]
        fn taken(self: Pin<&mut Self>, name: QString);
        /// The keys that a program would like, as numbers in JSON
        #[qinvokable]
        fn proposal(&self, trigger: &QString) -> QString;
        /// The same keys for QML, and back
        #[qinvokable]
        fn keys(&self, numbers: &QString) -> QVariant;
        #[qinvokable]
        fn numbers(&self, keys: &QVariant) -> QString;
        /// What these do already, as JSON
        #[qinvokable]
        fn taker(&self, numbers: &QString) -> QString;
    }

    impl cxx_qt::Threading for Talk {}
}

struct Portal {
    ask: Ask,
    stream: UnixStream,
}

static PORTAL: OnceLock<Portal> = OnceLock::new();
/// What the portal has said after its question, for the window
static NEWS: Mutex<Option<Receiver<String>>> = Mutex::new(None);

/// Wait until the portal has said what this is about.
pub fn listen() -> anyhow::Result<&'static Ask> {
    let stream = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    // There can be more in it already than the first line.
    let mut lines = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    lines.read_line(&mut line)?;
    anyhow::ensure!(line.ends_with('\n'), "this is only for the portal");
    let ask = serde_json::from_str(&line)?;
    let (sender, news) = channel();
    *NEWS.lock().unwrap_or_else(PoisonError::into_inner) = Some(news);
    std::thread::spawn(move || {
        lines.lines().map_while(Result::ok).for_each(|line| drop(sender.send(line)));
        // Nobody wants to know any more.
        std::process::exit(0);
    });
    Ok(&PORTAL.get_or_init(|| Portal { ask, stream }).ask)
}

fn send(reply: &Reply) -> ! {
    if let Some(p) = PORTAL.get()
        && let Ok(mut line) = serde_json::to_vec(reply)
    {
        line.push(b'\n');
        let _ = (&p.stream).write_all(&line);
    }
    std::process::exit(0)
}

pub fn say(yes: bool) -> ! { send(&Reply { yes, ..Reply::default() }) }

fn picture(area: usize, pointer: bool, borders: bool, folder: &Path) -> anyhow::Result<String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let content = async_io::block_on(async {
        let bus = service::session().await?;
        service::drive(&bus, camera::take(&bus, area, pointer, borders)).await
    })?;
    // Another name each time, or the window shows the old one.
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("{number}.png");
    std::fs::write(folder.join(&name), content)?;
    // Nobody can agree to the one before any more. They are big, and in memory.
    let _ = std::fs::remove_file(folder.join(format!("{}.png", number.wrapping_sub(1))));
    Ok(name)
}

pub struct TalkRust {
    ask: QString,
}

impl Default for TalkRust {
    fn default() -> Self { Self { ask: QString::from(&PORTAL.get().and_then(|p| serde_json::to_string(&p.ask).ok()).unwrap_or_default()) } }
}

impl qobject::Talk {
    unsafe fn begin(&self, window: *mut QObject) {
        let Some(p) = PORTAL.get() else { return };
        unsafe { qobject::belong_to(window, &QString::from(&p.ask.parent)) };
        if matches!(p.ask.what, What::Programs(_) | What::Share(_)) {
            let (ui, news) = (self.qt_thread(), NEWS.lock().unwrap_or_else(PoisonError::into_inner).take());
            std::thread::spawn(move || {
                for line in news.into_iter().flatten() {
                    let _ = ui.queue(move |talk| talk.offered(QString::from(&line)));
                }
            });
        }
    }

    unsafe fn watch(&self, talk: *mut QObject) { unsafe { qobject::watch_programs(talk) } }

    fn programs(&self, kind: &QString, wanted: &QString) -> QString { qobject::find_programs(kind, wanted) }

    fn find_more(&self, kind: &QString) { qobject::find_more_programs(kind); }

    unsafe fn choose(&self, talk: *mut QObject, window: *mut QObject, id: &QString, kind: &QString) { unsafe { qobject::choose_program(talk, window, id, kind) } }

    fn chosen(&self, id: &QString, token: &QString) { send(&Reply { yes: true, name: id.into(), token: token.into(), ..Reply::default() }) }

    fn proposal(&self, trigger: &QString) -> QString { QString::from(&serde_json::to_string(&trigger::read(&trigger.to_string())).unwrap_or_default()) }

    fn keys(&self, numbers: &QString) -> QVariant { qobject::keys_of(numbers) }

    fn numbers(&self, keys: &QVariant) -> QString { qobject::numbers_of(keys) }

    fn taker(&self, numbers: &QString) -> QString { qobject::taker_of(numbers) }

    fn icon(&self, name: &QString, size: i32) -> QString { qobject::icon_file(name, size) }

    fn reply(&self, reply: &QString) {
        match serde_json::from_str(&reply.to_string()) {
            Ok(reply) => send(&reply),
            // The portal hears nothing, and takes that for a mistake.
            Err(e) => {
                eprintln!("the window says something odd: {e}");
                std::process::exit(1);
            }
        }
    }

    fn take(&self, area: i32, pointer: bool, borders: bool, folder: &QString) {
        let (ui, folder) = (self.qt_thread(), folder.to_string());
        std::thread::spawn(move || {
            let name = picture(area.max(0) as usize, pointer, borders, folder.as_ref()).unwrap_or_else(|e| {
                eprintln!("no picture of the screen: {e:#}");
                String::new()
            });
            let _ = ui.queue(move |talk| talk.taken(QString::from(name)));
        });
    }
}
