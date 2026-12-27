// SPDX-FileCopyrightText: 2014 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! What the window knows, and what it is told to do
use crate::bus::{self, Ask};
use crate::words::Wish;
use async_channel::Receiver;
use cxx_qt::{CxxQtType, QObject, Threading};
use cxx_qt_lib::QString;
use saphirre_kde::config::Config;
use saphirre_kde::mime::data_folders;
use std::path::Path;
use std::pin::Pin;
use std::sync::OnceLock;
use std::{env, thread};
use zbus::Connection;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("kde.h");
        #[cxx_name = "setUp"]
        fn set_up();
        type Stage;
        fn build() -> UniquePtr<Stage>;
        fn quit();
        fn runners() -> QStringList;
        #[cxx_name = "selection"]
        fn selected() -> QString;
        #[cxx_name = "place"]
        unsafe fn place_window(window: *mut QObject, screen: &QString);
        #[cxx_name = "slide"]
        unsafe fn slide_window(window: *mut QObject, is_at_edge: bool);
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// In the middle of the screen instead of at its upper edge
        #[qproperty(bool, floating)]
        #[qproperty(bool, retain_prior_search)]
        /// `Disabled`, `ImmediateCompletion` or `CompletionSuggestion`
        #[qproperty(QString, history_behavior)]
        #[qproperty(bool, help_enabled)]
        /// Stays when somebody clicks somewhere else
        #[qproperty(bool, pinned, READ, WRITE = pin, NOTIFY)]
        /// Each one has a history of its own. Empty as long as nobody knows.
        #[qproperty(QString, activity)]
        type Talk = super::TalkRust;

        /// On the screen with this name, if there is one
        #[qsignal]
        fn open(self: Pin<&mut Self>, screen: &QString);
        #[qsignal]
        fn close(self: Pin<&mut Self>);
        #[qsignal]
        fn toggle(self: Pin<&mut Self>, screen: &QString);
        /// The window is open. The runner can be empty.
        #[qsignal]
        fn search(self: Pin<&mut Self>, runner: &QString, term: &QString);
        #[qsignal]
        fn search_selection(self: Pin<&mut Self>);

        /// From now on, somebody hears the signals.
        #[qinvokable]
        fn begin(self: Pin<&mut Self>);
        #[qinvokable]
        fn selection(&self) -> QString;
        #[qinvokable]
        unsafe fn place(&self, window: *mut QObject, screen: &QString);
        #[qinvokable]
        unsafe fn slide(&self, window: *mut QObject, is_at_edge: bool);

        fn pin(self: Pin<&mut Self>, pinned: bool);
    }

    impl cxx_qt::Threading for Talk {}
}

/// KDE's page with help. It's a runner that can be switched off.
const HELP: &str = "/usr/lib/qt6/plugins/kf6/krunner/helprunner.so";
/// Qt looks here for the permission to take the keyboard.
const TOKEN: &str = "XDG_ACTIVATION_TOKEN";

pub struct Link {
    pub bus: Connection,
    pub asks: Receiver<Ask>,
}

pub static LINK: OnceLock<Link> = OnceLock::new();

pub struct Settings {
    pub floating: bool,
    retain_prior_search: bool,
    history_behavior: String,
    help_enabled: bool,
}

impl Settings {
    pub fn read() -> Self {
        let config = Config::open("krunnerrc");
        Self {
            floating: config.get("General", "FreeFloating", false),
            retain_prior_search: config.get("General", "RetainPriorSearch", true),
            history_behavior: config.get("General", "historyBehavior", "CompletionSuggestion".to_owned()),
            help_enabled: config.get("Plugins", "helprunnerEnabled", true) && Path::new(HELP).exists(),
        }
    }
}

/// KRunner's library keeps the history in the same file.
fn state() -> Config {
    let mut folders = data_folders();
    let own = folders.remove(0);
    Config::at("krunnerstaterc", own, folders, false)
}

pub struct TalkRust {
    floating: bool,
    retain_prior_search: bool,
    history_behavior: QString,
    help_enabled: bool,
    pinned: bool,
    activity: QString,
}

impl Default for TalkRust {
    fn default() -> Self {
        let Settings { floating, retain_prior_search, history_behavior, help_enabled } = Settings::read();
        Self { floating, retain_prior_search, history_behavior: (&history_behavior).into(), help_enabled, pinned: state().get("General", "Pinned", false), activity: QString::default() }
    }
}

impl qobject::Talk {
    fn begin(self: Pin<&mut Self>) {
        let (ui, Some(link)) = (self.qt_thread(), LINK.get()) else { return };
        thread::spawn(move || {
            if let Err(e) = async_io::block_on(bus::serve(link, &ui)) {
                // Nobody can open the window any more.
                eprintln!("{e:#}");
                let _ = ui.queue(|_| qobject::quit());
            }
        });
    }

    pub fn learn(mut self: Pin<&mut Self>, new: &Settings) {
        self.as_mut().set_floating(new.floating);
        self.as_mut().set_retain_prior_search(new.retain_prior_search);
        self.as_mut().set_history_behavior((&new.history_behavior).into());
        self.set_help_enabled(new.help_enabled);
    }

    pub fn fulfil(mut self: Pin<&mut Self>, ask: Ask, screen: &str) {
        let screen = QString::from(screen);
        if let Some(token) = &ask.token {
            // SAFETY: Since version 2.41 of the C library, others can read the variables meanwhile.
            unsafe { env::set_var(TOKEN, token) };
        }
        match &ask.wish {
            Wish::Hide => self.close(),
            Wish::Show => self.open(&screen),
            Wish::Toggle => self.toggle(&screen),
            Wish::Selection => {
                self.as_mut().open(&screen);
                self.search_selection();
            }
            Wish::Search { runner, term } => {
                self.as_mut().open(&screen);
                self.search(&runner.into(), &term.into());
            }
            Wish::Quit => qobject::quit(),
        }
        if ask.token.is_some() {
            // SAFETY: as above. It isn't for the programs that somebody starts from here.
            unsafe { env::remove_var(TOKEN) };
        }
        drop(ask.done);
    }

    fn pin(mut self: Pin<&mut Self>, pinned: bool) {
        if self.pinned == pinned {
            return;
        }
        self.as_mut().rust_mut().pinned = pinned;
        self.pinned_changed();
        // A thread of its own reads and writes it, one click after the other, so that the last one wins.
        drop(saphirre_kde::config::soon(move || {
            let mut state = state();
            state.set("General", "Pinned", &pinned);
            state.save()
        }));
    }

    fn selection(&self) -> QString { qobject::selected() }

    unsafe fn place(&self, window: *mut QObject, screen: &QString) { unsafe { qobject::place_window(window, screen) } }

    unsafe fn slide(&self, window: *mut QObject, is_at_edge: bool) { unsafe { qobject::slide_window(window, is_at_edge) } }
}
