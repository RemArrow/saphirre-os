// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window hears and says. The work happens on a thread of its own, in `program`.
use crate::program::{self, Input};
use async_channel::Sender;
use cxx_qt::{CxxQtType, QObject, Threading};
use cxx_qt_lib::QString;
use std::pin::Pin;
use std::{io, process, thread};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("kde.h");
        fn stay();
        #[cxx_name = "pretendClick"]
        unsafe fn pretend_click(window: *mut QObject);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type Talk = super::TalkRust;

        /// A menu with these items, as JSON. One of them may have to be chosen from the start.
        #[qsignal]
        fn show(self: Pin<&mut Self>, x: i32, y: i32, chosen: i32, items: QString);
        /// What is in one of the menus now
        #[qsignal]
        fn fill(self: Pin<&mut Self>, id: i32, items: QString);
        #[qsignal]
        fn hide(self: Pin<&mut Self>);

        /// The window is there, and can be told what to show.
        #[qinvokable]
        fn begin(&self);
        #[qinvokable]
        unsafe fn prepare(&self, window: *mut QObject);
        #[qinvokable]
        fn opened(&self, id: i32);
        #[qinvokable]
        fn closed(&self, id: i32);
        #[qinvokable]
        fn clicked(&self, id: i32);
    }

    impl cxx_qt::Threading for Talk {}
    impl cxx_qt::Initialize for Talk {}
}

pub enum ToWindow {
    Show { x: i32, y: i32, chosen: i32, items: String },
    Fill { id: i32, items: String },
    Hide,
}

#[derive(Default)]
pub struct TalkRust(Option<Sender<Input>>);

impl cxx_qt::Initialize for qobject::Talk {
    fn initialize(mut self: Pin<&mut Self>) {
        let ui = self.qt_thread();
        let (send, inputs) = async_channel::unbounded();
        self.as_mut().rust_mut().0 = Some(send.clone());
        let lines = send.clone();
        thread::spawn(move || {
            for line in io::stdin().lines().map_while(Result::ok) {
                match program::order(&line) {
                    Some(order) => _ = lines.send_blocking(order),
                    None => eprintln!("what is {line:?}?"),
                }
            }
            // Nobody needs menus any more.
            process::exit(0);
        });
        thread::spawn(move || {
            let tell = move |what: ToWindow| {
                let _ = ui.queue(move |talk| match what {
                    ToWindow::Show { x, y, chosen, items } => talk.show(x, y, chosen, QString::from(items)),
                    ToWindow::Fill { id, items } => talk.fill(id, QString::from(items)),
                    ToWindow::Hide => talk.hide(),
                });
            };
            if let Err(e) = program::run(send, inputs, tell) {
                eprintln!("no menus: {e:#}");
            }
            process::exit(1);
        });
    }
}

impl qobject::Talk {
    fn say(&self, what: Input) {
        if let Some(inputs) = &self.rust().0 {
            let _ = inputs.try_send(what);
        }
    }

    fn begin(&self) { self.say(Input::Ready); }

    unsafe fn prepare(&self, window: *mut QObject) { unsafe { qobject::pretend_click(window) } }

    fn opened(&self, id: i32) { self.say(Input::Opened(id)); }

    fn closed(&self, id: i32) { self.say(Input::Closed(id)); }

    fn clicked(&self, id: i32) { self.say(Input::Clicked(id)); }
}
