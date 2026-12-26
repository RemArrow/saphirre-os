// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shows in the panel how far something is.
use crate::service;
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Timer;
use futures_lite::{StreamExt, future};
use std::collections::BTreeMap;
use std::time::Duration;
use zbus::fdo::{DBusProxy, NameOwnerChangedStream};
use zbus::message::Type;
use zbus::zvariant::{OwnedObjectPath, Value};
use zbus::{Connection, MatchRule, MessageStream};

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
    /// The panel has started since then.
    is_new: bool,
    servers: NameOwnerChangedStream,
    signals: MessageStream,
    /// The computer may sleep again when this is gone.
    _awake: Sender<()>,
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

fn copy(state: &State) -> Result<State> { state.iter().map(|(k, v)| Ok((*k, v.try_clone()?))).collect() }

impl Progress {
    /// `program` is the name of a desktop file.
    pub async fn new(bus: &Connection, program: &str, state: State) -> Result<Self> {
        let servers = DBusProxy::new(bus).await?.receive_name_owner_changed_with_args(&[(0, SERVER)]).await?;
        let rule = MatchRule::builder().msg_type(Type::Signal).interface(VIEW)?.member("cancelRequested")?.build();
        let signals = MessageStream::for_match_rule(rule, bus, None).await?;
        let title = state.get("title").and_then(|t| t.downcast_ref::<&str>().ok()).unwrap_or(program).to_owned();
        let awake = stay_awake(bus, program.into(), title);
        let mut new = Self { bus: bus.clone(), program: program.into(), state, view: None, is_new: false, servers, signals, _awake: awake };
        new.show().await;
        Ok(new)
    }

    /// Not every desktop has this.
    async fn show(&mut self) {
        let request = async {
            let mut hints = copy(&self.state)?;
            hints.insert("immediate", true.into());
            let reply = service::ask(&self.bus, [SERVER, "/JobViewServer", "org.kde.JobViewServerV2"], "requestView", &(&*self.program, CAN_END, hints)).await?;
            let view: OwnedObjectPath = reply.body().deserialize()?;
            // An older one only takes them this way.
            service::tell(&self.bus, [SERVER, view.as_str(), VIEW], "update", &copy(&self.state)?).await?;
            anyhow::Ok(view)
        };
        self.view = request.await.ok();
        self.is_new = false;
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
            if self.is_new {
                self.show().await;
            }
            let server = async { self.servers.next().await.map(Ok) };
            let signal = async { self.signals.next().await.map(Err) };
            match future::or(server, signal).await.context("the bus is gone")? {
                Ok(change) => (self.view, self.is_new) = (None, change.args()?.new_owner().is_some()),
                Err(message) => {
                    if message?.header().path().is_some_and(|p| self.view.as_ref().is_some_and(|v| v.as_str() == p.as_str())) {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// With a number and a text if it went wrong
    pub async fn end(self, error: Option<(u32, String)>) -> Result<()> {
        let Some(view) = self.view else { return Ok(()) };
        let (number, text) = error.unwrap_or_default();
        Ok(service::tell(&self.bus, [SERVER, view.as_str(), VIEW], "terminate", &(number, text, State::new())).await?)
    }
}
