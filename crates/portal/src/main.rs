// SPDX-FileCopyrightText: 2016 Red Hat Inc
// SPDX-FileCopyrightText: 2016 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What programs in a sandbox may know and ask. They talk to xdg-desktop-portal, and that asks us. Questions are windows of
//! our own, each a program for as long as it is open. For files, printers and control from afar, KDE's portal starts, and
//! ends when nobody needs it any more. It gets the calls from us, and we say what it says.
mod access;
mod account;
mod background;
mod chooser;
mod gnome;
mod inhibit;
mod launcher;
mod line;
mod mail;
mod questions;
mod recorder;
mod screencast;
mod screenshot;
mod settings;
mod shortcuts;
mod sign;
mod theirs;
mod usb;
mod values;
mod wallpaper;
mod windows;

use anyhow::{Context, Result, bail, ensure};
use async_channel::Receiver;
use background::Background;
use futures_lite::{FutureExt, StreamExt, future};
use gnome::{Gnome, Lockdown};
use inhibit::{End, Inhibit, News};
use questions::Questions;
use saphirre_kde::{gate, service};
use screencast::Screencast;
use settings::Settings;
use shortcuts::Shortcuts;
use std::collections::HashMap;
use std::env;
use std::time::Duration;
use theirs::Theirs;
use zbus::export::serde::Serialize;
use zbus::fdo::DBusProxy;
use zbus::message::{Flags, Type};
use zbus::zvariant::{DynamicType, Structure, Value};
use zbus::{Connection, MatchRule, Message};

const NAME: &str = "org.freedesktop.impl.portal.desktop.saphirre";
const PATH: &str = "/org/freedesktop/portal/desktop";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const SESSION: &str = "org.freedesktop.impl.portal.Session";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// The one that programs talk to
const FRONT: &str = "org.freedesktop.portal.Desktop";

/// Objects that come and go are below `PATH`: requests and sessions.
fn kind(path: &str) -> Option<&str> { path.strip_prefix(PATH)?.strip_prefix('/')?.split('/').next() }

/// The part of us that a call is for. Whoever asks for properties names it.
fn part(call: &Message) -> Option<String> {
    let (header, body) = (call.header(), call.body());
    let interface = header.interface()?.as_str();
    if interface != PROPERTIES {
        return Some(interface.into());
    }
    let all: Structure = body.deserialize().ok()?;
    all.fields().first()?.downcast_ref::<String>().ok()
}

/// The properties of a part that isn't simple
fn numbers(part: &str) -> Option<&'static [(&'static str, u32)]> {
    if part == inhibit::NAME {
        return Some(&[("version", inhibit::VERSION)]);
    }
    if part == shortcuts::NAME {
        return Some(&[("version", shortcuts::VERSION)]);
    }
    if part == screencast::NAME {
        return Some(screencast::NUMBERS);
    }
    questions::PARTS.iter().chain(&theirs::PARTS).find(|(name, _)| *name == part).map(|(_, all)| *all)
}

/// What the bus shows by itself. Everything else has to be done in the order in which it comes.
fn is_simple(call: &Message) -> bool {
    let is_ours = || part(call).is_none_or(|p| numbers(&p).is_none());
    call.header().path().is_none_or(|p| kind(p).is_none() && (p.as_str() != PATH || is_ours()))
}

fn wants_answer(call: &Message) -> bool { !call.primary_header().flags().contains(Flags::NoReplyExpected) }

async fn answer(bus: &Connection, call: &Message, what: &(impl Serialize + DynamicType)) -> Result<()> {
    if wants_answer(call) {
        bus.reply(&call.header(), what).await?;
    }
    Ok(())
}

async fn unknown(bus: &Connection, call: &Message) -> Result<()> {
    if wants_answer(call) {
        bus.reply_error(&call.header(), "org.freedesktop.DBus.Error.UnknownMethod", &"There is no such object, or it can't do this").await?;
    }
    Ok(())
}

/// For whoever asks about the properties of an object
async fn properties(bus: &Connection, call: &Message, interface: &str, all: &[(&str, u32)]) -> Result<()> {
    let (header, body) = (call.header(), call.body());
    let number = |name: &str| all.iter().find(|(key, _)| *key == name).map(|(_, number)| *number);
    match (header.interface().map(|i| i.as_str()), header.member().map(|m| m.as_str())) {
        (Some(PROPERTIES), Some("GetAll")) if body.deserialize::<&str>().is_ok_and(|i| i == interface) => {
            answer(bus, call, &all.iter().map(|(key, number)| (*key, (*number).into())).collect::<HashMap<_, Value>>()).await
        }
        (Some(PROPERTIES), Some("Get")) => match body.deserialize::<(&str, &str)>().ok().filter(|(i, _)| *i == interface).and_then(|(_, key)| number(key)) {
            Some(number) => answer(bus, call, &Value::from(number)).await,
            None => unknown(bus, call).await,
        },
        _ => unknown(bus, call).await,
    }
}

async fn serve(bus: &Connection, theirs: &Theirs, shortcuts: Shortcuts, calls: Receiver<Message>, mut inhibit: Inhibit, news: Receiver<News>) -> Result<()> {
    let mut front = service::owners(bus, &[(0, FRONT), (2, "")]).await?;
    let (questions, screencast) = (Questions::new(bus), Screencast::new(bus));
    enum Next {
        Call(Message),
        News(News),
        FrontGone,
    }
    loop {
        let call = async { Ok(Next::Call(calls.recv().await?)) };
        let news = async { Ok(Next::News(news.recv().await?)) };
        let gone = async { front.next().await.context("no bus").map(|_| Next::FrontGone) };
        let next: Result<Next> = call.or(news).or(gone).await;
        let call = match next? {
            Next::Call(call) => call,
            Next::News(news) => {
                inhibit.hear(news).await?;
                continue;
            }
            Next::FrontGone => {
                inhibit.forget();
                questions.forget();
                screencast.forget();
                shortcuts.forget();
                continue;
            }
        };
        let header = call.header();
        let path = header.path().context("no path")?.as_str();
        let result = if kind(path).is_some() {
            if inhibit.has(path) {
                inhibit.call_object(&call, path).await
            } else if shortcuts.has(path) {
                shortcuts.call_object(&call, path).await
            } else if screencast.has(path) {
                screencast.call_object(&call, path).await
            } else if header.member().is_some_and(|m| m == "Close") && (questions.close(path) || theirs.close(path)) {
                answer(bus, &call, &()).await
            } else if theirs.is_there() {
                theirs.call(call.clone()).await;
                Ok(())
            } else {
                unknown(bus, &call).await
            }
        } else if header.interface().is_some_and(|i| i == PROPERTIES) {
            let part = part(&call).unwrap_or_default();
            properties(bus, &call, &part, numbers(&part).unwrap_or_default()).await
        } else if header.interface().is_some_and(|i| i == inhibit::NAME) {
            inhibit.call(&call).await
        } else if header.interface().is_some_and(|i| i == shortcuts::NAME) {
            shortcuts.call(&questions, &call).await
        // Whoever controls the computer from afar can see the screen as well. That belongs to a session of KDE's.
        } else if header.interface().is_some_and(|i| i == screencast::NAME) && !theirs.knows(&call) {
            screencast.call(&questions, &call, |path| inhibit.has(path) || shortcuts.has(path) || theirs.has(path)).await
        } else if header.interface().is_some_and(|i| questions::PARTS.iter().any(|(name, _)| i == name)) {
            questions.call(&call).await
        } else {
            theirs.call(call.clone()).await;
            Ok(())
        };
        if let Err(e) = result {
            eprintln!("a call goes wrong: {e:#}");
        }
    }
}

async fn lock(bus: &Connection, news: async_channel::Sender<News>) -> Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).path("/ScreenSaver")?.interface("org.freedesktop.ScreenSaver")?.member("ActiveChanged")?.build();
    let mut changes = service::listen(bus, rule).await?;
    if inhibit::is_locked(bus).await {
        news.send(News::Locked(true)).await?;
    }
    loop {
        let change = changes.next().await.context("no bus")??;
        news.send(News::Locked(change.body().deserialize()?)).await?;
    }
}

async fn work(bus: &Connection, calls: Receiver<Message>, patience: Duration) -> Result<()> {
    let (theirs, began) = Theirs::new(bus, patience);
    let (shortcuts, jobs) = Shortcuts::new(bus);
    let (own, news) = async_channel::unbounded();
    let all = bus.object_server();
    let gnome = Gnome::default();
    all.at(PATH, Settings(bus.clone(), gnome.clone())).await?;
    all.at(PATH, Lockdown(gnome.clone())).await?;
    all.at(PATH, Background(theirs.clone())).await?;
    all.at("/org/kde/SessionState", End(own.clone())).await?;
    let mut lost = service::flow(bus, DBusProxy::new(bus).await?.receive_name_lost().await?);
    let inhibit = Inhibit::new(bus, own.clone());
    let lost = async {
        while let Some(name) = lost.next().await {
            if let Ok(name) = name.args() {
                bail!("somebody else is {} now", name.name());
            }
        }
        bail!("the bus is gone")
    };
    let name = async {
        ensure!(service::register(bus, NAME).await?, "it's running already");
        future::pending().await
    };
    let each = [
        serve(bus, &theirs, shortcuts, calls, inhibit, news).boxed_local(),
        jobs.run().boxed_local(),
        theirs.echo().boxed_local(),
        theirs.look_after(began).boxed_local(),
        settings::watch(bus).boxed_local(),
        gnome.watch(bus).boxed_local(),
        background::watch(bus).boxed_local(),
        lock(bus, own).boxed_local(),
        lost.boxed_local(),
        // Last, when all others listen
        name.boxed_local(),
    ];
    each.into_iter().fold(future::pending().boxed_local(), |all, one| all.or(one).boxed_local()).await
}

/// How many seconds KDE's portal stays when nobody needs it can be said when this starts.
fn main() -> Result<()> {
    let patience = env::args().nth(1).map_or(Ok(theirs::PATIENCE), |a| a.parse().map(Duration::from_secs)).context("not a number of seconds")?;
    service::run(async {
        let (bus, calls) = gate::session(is_simple).await?;
        service::drive(&bus, work(&bus, calls, patience)).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_does_what() {
        let call = |path: &str, interface: &str| Message::method_call(path, "a").unwrap().interface(interface).unwrap().build(&()).unwrap();
        let asks = |about: &str| Message::method_call(PATH, "GetAll").unwrap().interface(PROPERTIES).unwrap().build(&about).unwrap();
        assert!(is_simple(&call(PATH, "org.freedesktop.impl.portal.Settings")) && is_simple(&call("/", "org.freedesktop.DBus.Introspectable")));
        assert!(!is_simple(&call(PATH, inhibit::NAME)) && !is_simple(&call(PATH, "org.freedesktop.impl.portal.FileChooser")));
        assert!(!is_simple(&call(&format!("{PATH}/request/1_2/a"), REQUEST)) && !is_simple(&call(&format!("{PATH}/session/1_2/a"), PROPERTIES)));
        assert!(is_simple(&asks("org.freedesktop.impl.portal.Settings")) && !is_simple(&asks("org.freedesktop.impl.portal.ScreenCast")) && !is_simple(&asks(inhibit::NAME)));
        assert_eq!([kind(PATH), kind(&format!("{PATH}/session/1_2/a")), kind("/org/freedesktop/portal/desktops/x")], [None, Some("session"), None]);
    }
}
