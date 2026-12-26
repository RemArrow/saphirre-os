// SPDX-FileCopyrightText: 2008 Nicola Gigante <nicola.gigante@gmail.com>
// SPDX-FileCopyrightText: 2009-2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2020 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later AND GPL-3.0-or-later

//! Does what KDE's power service may not do itself, because it needs root's rights: brightness, the limit for charging,
//! and what Linux has to know before it sleeps. The system's bus starts it with the name of one helper, and polkit says
//! who may do what. It ends when nobody has needed it for a while.
mod files;

use anyhow::{Context, Result, bail};
use async_io::Timer;
use event_listener::Event;
use files::Failure;
use futures_lite::future;
use saphirre_kde::qt;
use saphirre_kde::service::{self, Place};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use zbus::fdo::RequestNameFlags;
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedFd, OwnedValue, Value};
use zbus::{Connection, interface};

const FAMILY: &str = "org.kde.powerdevil.";
const POLKIT: Place = ["org.freedesktop.PolicyKit1", "/org/freedesktop/PolicyKit1/Authority", "org.freedesktop.PolicyKit1.Authority"];
/// polkit may ask for a password.
const MAY_ASK: u32 = 1;
const IDLE: Duration = Duration::from_secs(10);

/// Who an answer is from, and what went wrong if it is from KDE's library.
const LIBRARY: u32 = 0;
const HELPER: u32 = 1;
const SUCCESS: u32 = 2;
const NO_SUCH_ACTION: i32 = 2;
const DENIED: i32 = 4;
const BUSY: i32 = 6;
/// Signals.
const STARTED: i32 = 0;
const DONE: i32 = 1;

struct Helper {
    /// Without what they all have in front.
    name: String,
    busy: Arc<AtomicBool>,
    used: Arc<Event>,
}

/// As KDE's programs expect it.
fn answer(map: &qt::Map, error: i32, from: u32, why: Option<&str>) -> Vec<u8> {
    let mut bytes = Vec::new();
    qt::write(&mut bytes, map);
    bytes.extend(error.to_be_bytes());
    bytes.extend(from.to_be_bytes());
    qt::write_text(&mut bytes, why);
    bytes
}

fn refusal(error: i32) -> Vec<u8> { answer(&qt::Map::new(), error, LIBRARY, None) }

async fn may(bus: &Connection, who: &str, action: &str) -> Result<bool> {
    let subject = ("system-bus-name", HashMap::from([("name", Value::from(who))]));
    // No time limit: people may think about their password. Programs can't send a text of their own for the question.
    let [name, path, interface] = POLKIT;
    let reply = bus.call_method(Some(name), path, Some(interface), "CheckAuthorization", &(subject, action, HashMap::<&str, &str>::new(), MAY_ASK, "")).await?;
    let (yes, _, _): (bool, bool, HashMap<String, String>) = reply.body().deserialize()?;
    Ok(yes)
}

impl Helper {
    async fn perform(&self, bus: &Connection, who: Option<&str>, action: &str, arguments: &[u8]) -> Vec<u8> {
        let allowed = match who {
            Some(who) => may(bus, who, action).await.unwrap_or_else(|e| {
                eprintln!("polkit says nothing about {action}: {e:#}");
                false
            }),
            None => false,
        };
        if !allowed {
            return refusal(DENIED);
        }
        let Some(what) = action.strip_prefix(FAMILY).and_then(|a| a.strip_prefix(&*self.name)?.strip_prefix('.')) else { return refusal(NO_SUCH_ACTION) };
        let Some(arguments) = qt::read(arguments) else {
            return answer(&qt::Map::new(), -1, HELPER, Some("Arguments that nobody can read"));
        };
        let (name, what) = (self.name.clone(), what.to_owned());
        match blocking::unblock(move || files::perform(Path::new("/sys"), &name, &what, &arguments)).await {
            Ok(map) => answer(&map, 0, SUCCESS, None),
            Err(Failure::Unknown) => refusal(NO_SUCH_ACTION),
            Err(Failure::Because(why)) => answer(&qt::Map::new(), -1, HELPER, why),
        }
    }
}

#[interface(name = "org.kde.kf6auth")]
impl Helper {
    #[zbus(name = "performAction", out_args("r"))]
    #[expect(clippy::too_many_arguments, reason = "KDE's library sends them")]
    async fn perform_action(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        action: String,
        _caller: Vec<u8>,
        _details: HashMap<String, OwnedValue>,
        arguments: Vec<u8>,
        _files: HashMap<String, OwnedFd>,
    ) -> Vec<u8> {
        if self.busy.swap(true, Ordering::Relaxed) {
            return refusal(BUSY);
        }
        let _ = Self::remote_signal(&emitter, STARTED, &action, &[]).await;
        let answer = self.perform(bus, header.sender().map(|s| s.as_str()), &action, &arguments).await;
        let _ = Self::remote_signal(&emitter, DONE, &action, &answer).await;
        self.busy.store(false, Ordering::Relaxed);
        self.used.notify(usize::MAX);
        answer
    }

    /// Nothing here takes long enough.
    #[zbus(name = "stopAction")]
    fn stop_action(&self, _action: String) {}

    #[zbus(signal, name = "remoteSignal")]
    async fn remote_signal(emitter: &SignalEmitter<'_>, r#type: i32, action: &str, blob: &[u8]) -> zbus::Result<()>;
}

fn main() -> Result<()> {
    let name = std::env::args().nth(1).context("the bus starts this with the name of a helper")?;
    let (busy, used) = (Arc::new(AtomicBool::new(false)), Arc::new(Event::new()));
    service::run(async {
        let bus = service::system().await?;
        bus.object_server().at("/", Helper { name: name.clone(), busy: busy.clone(), used: used.clone() }).await?;
        service::drive(&bus, async {
            if let Err(e) = bus.request_name_with_flags(format!("{FAMILY}{name}"), RequestNameFlags::DoNotQueue.into()).await {
                bail!("can't be {name}: {e}");
            }
            loop {
                let again = used.listen();
                let idle = async { Timer::after(IDLE).await; true };
                if future::or(idle, async { again.await; false }).await && !busy.load(Ordering::Relaxed) {
                    return Ok(());
                }
            }
        }).await
    })
}
