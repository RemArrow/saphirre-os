// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shows in the panel how far something is.
use crate::service;
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use futures_lite::{StreamExt, future};
use std::collections::BTreeMap;
use std::time::Duration;
use zbus::message::Type;
use zbus::zvariant::{OwnedObjectPath, Value};
use zbus::{Connection, MatchRule};

const SERVER: &str = "org.kde.JobViewServer";
const VIEW: &str = "org.kde.JobViewV3";
/// It can be stopped.
const CAN_END: i32 = 1;

const POWER: service::Place = ["org.freedesktop.PowerManagement.Inhibit", "/org/freedesktop/PowerManagement/Inhibit", "org.freedesktop.PowerManagement.Inhibit"];
/// Most things are done before the computer could go to sleep.
const LONG: Duration = Duration::from_secs(10);

type State = BTreeMap<&'static str, Value<'static>>;

pub struct Progress {
    bus: Connection,
    program: String,
    /// All that we have said, for a panel that starts later
    state: State,
    view: Option<OwnedObjectPath>,
    /// The panel will say here which one it is.
    asked: Option<Receiver<Option<OwnedObjectPath>>>,
    servers: service::Owners,
    signals: service::Signals,
    /// The computer may sleep again when this is gone.
    _awake: Sender<()>,
}

enum News {
    /// A panel has started or ended.
    Server(zbus::fdo::NameOwnerChanged),
    View(Option<OwnedObjectPath>),
    Signal(zbus::Result<zbus::Message>),
}

/// Keeps the computer awake, but only if it takes long.
fn stay_awake(bus: &Connection, program: String, reason: String) -> Sender<()> {
    let (sender, over) = async_channel::bounded::<()>(1);
    let (executor, bus) = (bus.executor().clone(), bus.clone());
    executor.spawn(async move {
        let short = async {
            let _ = over.recv().await;
            true
        };
        let long = async {
            Timer::after(LONG).await;
            false
        };
        if future::or(short, long).await {
            return;
        }
        let Ok(reply) = service::ask(&bus, POWER, "Inhibit", &(program, reason)).await else { return };
        let _ = over.recv().await;
        if let Ok(number) = reply.body().deserialize::<u32>() {
            let _ = service::tell(&bus, POWER, "UnInhibit", &number).await;
        }
    }, "staying awake").detach();
    sender
}

async fn terminate(bus: &Connection, view: &OwnedObjectPath, (number, text): (u32, String)) -> zbus::Result<()> {
    service::tell(bus, [SERVER, view.as_str(), VIEW], "terminate", &(number, text, State::new())).await
}

/// Nothing if this desktop doesn't have it
async fn request(bus: &Connection, program: &str, state: &State) -> Result<OwnedObjectPath> {
    let mut hints = copy(state)?;
    hints.insert("immediate", true.into());
    let reply = service::ask(bus, [SERVER, "/JobViewServer", "org.kde.JobViewServerV2"], "requestView", &(program, CAN_END, hints)).await?;
    Ok(reply.body().deserialize()?)
}

/// Which one it is, as soon as the panel has said it. It never does if it wasn't asked.
async fn answer(asked: Option<&Receiver<Option<OwnedObjectPath>>>) -> Option<OwnedObjectPath> {
    let Some(asked) = asked else { return future::pending().await };
    asked.recv().await.ok().flatten()
}

fn copy(state: &State) -> Result<State> { state.iter().map(|(k, v)| Ok((*k, v.try_clone()?))).collect() }

impl Progress {
    /// `program` is the name of a desktop file.
    pub async fn new(bus: &Connection, program: &str, state: State) -> Result<Self> {
        let servers = service::owners(bus, &[(0, SERVER)]).await?;
        let rule = MatchRule::builder().msg_type(Type::Signal).interface(VIEW)?.member("cancelRequested")?.build();
        let signals = service::listen(bus, rule).await?;
        let title = state.get("title").and_then(|t| t.downcast_ref::<&str>().ok()).unwrap_or(program).to_owned();
        let awake = stay_awake(bus, program.into(), title);
        let mut new = Self { bus: bus.clone(), program: program.into(), state, view: None, asked: None, servers, signals, _awake: awake };
        new.show()?;
        let view = answer(new.asked.as_ref()).await;
        new.begin(view).await;
        Ok(new)
    }

    /// It goes on asking when nobody waits for `stopped` any more. Otherwise, there would be one that nobody knows about.
    fn show(&mut self) -> Result<()> {
        let (sender, asked) = async_channel::bounded(1);
        let (bus, program, state) = (self.bus.clone(), self.program.clone(), copy(&self.state)?);
        self.bus.executor().spawn(async move {
            let view = request(&bus, &program, &state).await.ok();
            if let Err(e) = sender.send(view).await && let Some(view) = e.into_inner() {
                let _ = terminate(&bus, &view, Default::default()).await;
            }
        }, "asking for progress to be shown").detach();
        self.asked = Some(asked);
        Ok(())
    }

    async fn begin(&mut self, view: Option<OwnedObjectPath>) {
        (self.view, self.asked) = (view, None);
        if let Some(view) = &self.view {
            // Something can have happened since we asked. And an older panel only takes it this way.
            let _ = service::tell(&self.bus, [SERVER, view.as_str(), VIEW], "update", &self.state).await;
        }
    }

    pub async fn set(&mut self, changes: State) -> Result<()> {
        let new = copy(&changes)?;
        self.state.extend(new);
        if let Some(view) = &self.view {
            service::tell(&self.bus, [SERVER, view.as_str(), VIEW], "update", &changes).await?;
        }
        Ok(())
    }

    /// Waits until somebody wants to stop it.
    pub async fn stopped(&mut self) -> Result<()> {
        loop {
            let answer = async { Some(News::View(answer(self.asked.as_ref()).await)) };
            let server = async { self.servers.next().await.map(News::Server) };
            let signal = async { self.signals.next().await.map(News::Signal) };
            match future::or(server, future::or(answer, signal)).await.context("the bus is gone")? {
                News::View(view) => self.begin(view).await,
                News::Server(change) => {
                    (self.view, self.asked) = (None, None);
                    if change.args()?.new_owner().is_some() {
                        self.show()?;
                    }
                }
                News::Signal(message) => {
                    if message?.header().path().is_some_and(|p| self.view.as_ref().is_some_and(|v| v.as_str() == p.as_str())) {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// With a number and a text if it went wrong
    pub async fn end(mut self, error: Option<(u32, String)>) -> Result<()> {
        if self.asked.is_some() {
            let view = answer(self.asked.as_ref()).await;
            self.begin(view).await;
        }
        let Some(view) = &self.view else { return Ok(()) };
        Ok(terminate(&self.bus, view, error.unwrap_or_default()).await?)
    }
}
