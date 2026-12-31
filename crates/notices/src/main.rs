// SPDX-FileCopyrightText: 2008 Dmitry Suzdalev <dimsuz@gmail.com>
// SPDX-FileCopyrightText: 2018-2020 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only AND GPL-3.0-or-later

//! Every program that wants to say something to people, or to show how far it is, calls this one. It keeps what is still
//! open, takes out what programs shouldn't do, and gives the rest to Plasma's panel, which shows it. If the panel ends,
//! nothing is lost.
mod hint;
mod ids;
mod interfaces;
mod job;
mod limits;
mod markup;
mod notice;
mod panel;
mod programs;
mod sender;
mod server;
mod settings;

use anyhow::Result;
use async_io::Timer;
use futures_lite::{StreamExt, future};
use panel::{Answer, Said};
use saphirre_kde::{gate, service};
use server::Server;
use std::collections::HashMap;
use zbus::fdo::{DBusProxy, RequestNameFlags};
use zbus::message::Type;
use zbus::{Connection, MatchRule, Message};

/// Of the server for notifications and of the two for jobs
const NAMES: [&str; 3] = ["org.freedesktop.Notifications", "org.kde.JobViewServer", "org.kde.kuiserver"];

enum Event {
    Panel(Option<String>),
    Answered(Answer),
    Said(Option<Said>),
    Replied(u32, String),
    Gone(String),
    Settings(usize),
    Call(Message),
    Time,
}

/// Signals of the panel: what people do with notifications and with jobs. Programs can send some that look the same, so
/// they have to come from the connection of the panel.
async fn listen(bus: &Connection, panel: &str) -> zbus::Result<[service::Signals; 2]> {
    let rule = || MatchRule::builder().msg_type(Type::Signal).sender(panel.to_owned());
    let notices = service::listen(bus, rule()?.path(interfaces::NOTICES)?.build()).await?;
    let jobs = service::listen(bus, rule()?.path_namespace(interfaces::JOBS)?.interface("org.kde.JobViewV3")?.build()).await?;
    Ok([notices, jobs])
}

/// How many groups of these settings have changed
fn groups(change: &Message) -> usize { change.body().deserialize::<(HashMap<String, Vec<Vec<u8>>>,)>().map_or(0, |(all,)| all.len()) }

async fn work(bus: &Connection, calls: async_channel::Receiver<Message>) -> Result<()> {
    let ((parcels, to_deliver), (answers, answered), replies) = (async_channel::unbounded(), async_channel::unbounded(), async_channel::unbounded());
    let mut gone = service::owners(bus, &[(2, "")]).await?;
    let mut panels = service::owners(bus, &[(0, panel::NAME)]).await?;
    let changes = |path: String| Ok::<_, zbus::Error>(MatchRule::builder().msg_type(Type::Signal).path(path)?.interface("org.kde.kconfig.notify")?.member("ConfigChanged")?.build());
    let replied = replies.1.clone();
    let mut server = Server::new(bus, parcels, replies);
    let mut settings = service::listen(bus, changes(server.settings.bus_path())?).await?;
    let mut shared = service::listen(bus, changes("/kdeglobals".into())?).await?;
    let mut signals: Option<[service::Signals; 2]> = None;

    let names = DBusProxy::new(bus).await?;
    let mut first = names.get_name_owner(panel::NAME.try_into()?).await.ok().map(|o| o.to_string());
    for name in NAMES {
        // A panel without the library that gives it other names takes these away, and then everything is as KDE has made it.
        // When it ends, they come back.
        bus.request_name_with_flags(name, RequestNameFlags::AllowReplacement | RequestNameFlags::ReplaceExisting).await?;
    }
    let events = async {
        loop {
            // First what others do, then what they want. Otherwise somebody who calls all the time could hold up the rest.
            let event = if let Some(panel) = first.take() {
                Event::Panel(Some(panel))
            } else {
                let from_panel = async {
                    let Some([notices, jobs]) = &mut signals else { future::pending().await };
                    let next: Option<zbus::Result<Message>> = future::or(async { StreamExt::next(notices).await }, async { StreamExt::next(jobs).await }).await;
                    match next {
                        Some(message) => Event::Said(message.ok().and_then(|m| panel::said(&m))),
                        None => future::pending().await,
                    }
                };
                let from_us = future::or(async { answered.recv().await.map_or(Event::Said(None), Event::Answered) }, async { replied.recv().await.map_or(Event::Said(None), |(id, text)| Event::Replied(id, text)) });
                let from_bus = future::or(
                    async { panels.next().await.map_or(Event::Said(None), |c| Event::Panel(c.args().ok().and_then(|a| a.new_owner().as_ref().map(ToString::to_string)))) },
                    async {
                        let change = future::or(settings.next(), shared.next()).await;
                        Event::Settings(change.and_then(Result::ok).map_or(0, |c| groups(&c)))
                    },
                );
                let left = async { gone.next().await.and_then(|c| Some(c.args().ok()?.name().to_string())).map_or(Event::Said(None), Event::Gone) };
                let time = async {
                    match server.next_time() {
                        Some(time) => _ = Timer::at(time).await,
                        None => future::pending().await,
                    }
                    Event::Time
                };
                let call = async { calls.recv().await.map_or(Event::Said(None), Event::Call) };
                future::or(future::or(future::or(from_us, from_panel), future::or(from_bus, time)), future::or(call, left)).await
            };
            match event {
                Event::Panel(panel) => {
                    // First listen, then talk.
                    signals = match &panel {
                        // If it has gone again already, that comes next.
                        Some(panel) => listen(bus, panel).await.ok(),
                        None => None,
                    };
                    server.panel_changed(panel).await;
                }
                Event::Answered(answer) => server.answered(answer).await,
                Event::Said(said) => {
                    if let Some(said) = said {
                        server.said(said).await;
                    }
                }
                Event::Replied(shown, text) => server.replied(shown, &text).await,
                Event::Gone(name) => server.gone(&name).await,
                Event::Settings(groups) => server.settings_changed(groups).await,
                Event::Call(call) => server.call(&call).await,
                Event::Time => server.time_has_come().await,
            }
        }
    };
    future::or(events, panel::deliver(bus, to_deliver, answers)).await;
    Ok(())
}

fn main() -> Result<()> {
    service::run(async {
        // All calls come here in their order, and none of them is for objects of zbus.
        let (bus, calls) = gate::session(|_| false).await?;
        service::drive(&bus, async {
            let lost = async {
                bus.closed().await;
                Ok(())
            };
            future::or(work(&bus, calls), lost).await
        }).await
    })
}
