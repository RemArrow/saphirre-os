// SPDX-FileCopyrightText: 2008 Nicola Gigante <nicola.gigante@gmail.com>
// SPDX-FileCopyrightText: 2009-2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2020 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later AND GPL-3.0-or-later

//! What all helpers have in common: how KDE's library calls them, and who may do what. Every program on the computer can
//! call us, so whatever it says is looked at before anybody is asked for a password, and only our own actions lead to a
//! question.
use anyhow::{Result, bail};
use async_io::Timer;
use event_listener::Event;
use futures_lite::{StreamExt, future};
use saphirre_kde::qt::{self, Map};
use saphirre_kde::service::{self, Place};
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;
use zbus::fdo::{DBusProxy, RequestNameFlags};
use zbus::message::Header;
use zbus::names::UniqueName;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{self, OwnedValue, Value};
use zbus::{Connection, interface};

const POLKIT: Place = ["org.freedesktop.PolicyKit1", "/org/freedesktop/PolicyKit1/Authority", "org.freedesktop.PolicyKit1.Authority"];
/// polkit may ask for a password.
const MAY_ASK: u32 = 1;
const IDLE: Duration = Duration::from_secs(10);
/// For somebody who has to look for the password. Nobody else gets anything done meanwhile.
const PATIENCE: Duration = Duration::from_secs(600);
/// What takes longer never ends: somebody can hand us a file that gives nothing back when we read it.
const LONGEST: Duration = Duration::from_secs(120);
/// Anybody can send us something, and it takes a few times as much memory here.
const LARGEST: usize = 4 << 20;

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

/// What went wrong, for whoever has called: a number and words for the log. The number is never 0. KDE's library takes that
/// for a success.
#[derive(Debug, PartialEq)]
pub struct Failure(pub i32, pub Option<String>);

impl From<&str> for Failure {
    fn from(why: &str) -> Self { Self(-1, Some(why.into())) }
}

/// What is left to do once polkit has said yes
pub type Work = Box<dyn FnOnce() -> Result<(), Failure> + Send>;

pub struct Request<'a> {
    /// The number of the user whose program has called
    pub who: u32,
    /// Without the name of the helper in front
    pub action: &'a str,
    pub arguments: Map,
    /// Open files of the program that has called, by names that it has given to them
    pub files: HashMap<String, OwnedFd>,
}

pub struct Kind {
    /// On the bus, and in front of its actions
    pub name: &'static str,
    pub actions: &'static [&'static str],
    /// Looks at everything before anybody is asked, and changes nothing.
    pub prepare: fn(Request) -> Result<Work, Failure>,
}

struct Helper {
    kind: &'static Kind,
    state: Arc<State>,
}

#[derive(Default)]
struct State {
    is_busy: AtomicBool,
    /// Something here hangs, and only the end of the program ends it.
    is_stuck: AtomicBool,
    used: Event,
}

/// As KDE's programs expect it.
fn answer(error: i32, from: u32, why: Option<&str>) -> Vec<u8> {
    let mut bytes = Vec::new();
    qt::write(&mut bytes, &Map::new());
    bytes.extend(error.to_be_bytes());
    bytes.extend(from.to_be_bytes());
    qt::write_text(&mut bytes, why);
    bytes
}

fn refusal(error: i32) -> Vec<u8> { answer(error, LIBRARY, None) }

fn failed(Failure(code, why): &Failure) -> Vec<u8> { answer(if *code == 0 { -1 } else { *code }, HELPER, why.as_deref()) }

/// Whether polkit lets this program do that. If the program goes away or nobody answers, the question goes, too.
async fn may(bus: &Connection, who: &UniqueName<'_>, action: &str) -> Result<bool> {
    static QUESTION: AtomicU32 = AtomicU32::new(0);
    let id = QUESTION.fetch_add(1, Ordering::Relaxed).to_string();
    let subject = ("system-bus-name", HashMap::from([("name", Value::from(who.as_str()))]));
    let [name, path, interface] = POLKIT;
    let mut leaves = service::owners(bus, &[(0, who.as_str()), (2, "")]).await?;
    if !DBusProxy::new(bus).await?.name_has_owner(who.as_ref().into()).await? {
        bail!("{who} is gone");
    }
    // Programs can't send a text of their own for the question. KDE's library passes that on, and then the question for
    // the password says whatever a program wants.
    let question = (subject, action, HashMap::<&str, &str>::new(), MAY_ASK, &*id);
    let asked = async {
        let reply = bus.call_method(Some(name), path, Some(interface), "CheckAuthorization", &question).await?;
        let (yes, _, _): (bool, bool, HashMap<String, String>) = reply.body().deserialize()?;
        Ok(Some(yes))
    };
    let over = async {
        future::or(async { _ = leaves.next().await }, async { _ = Timer::after(PATIENCE).await }).await;
        Ok::<_, anyhow::Error>(None)
    };
    match future::or(asked, over).await? {
        Some(yes) => Ok(yes),
        None => {
            service::tell(bus, POLKIT, "CancelCheckAuthorization", &&*id).await?;
            bail!("nobody waits for it any more")
        }
    }
}

impl Helper {
    async fn perform(&self, bus: &Connection, who: &UniqueName<'_>, action: &str, arguments: &[u8], files: HashMap<String, zvariant::OwnedFd>) -> Vec<u8> {
        let ours = action.strip_prefix(self.kind.name).and_then(|a| a.strip_prefix('.')).filter(|a| self.kind.actions.contains(a));
        let Some(what) = ours else { return refusal(NO_SUCH_ACTION) };
        let Some(arguments) = Some(arguments).filter(|a| a.len() <= LARGEST).and_then(qt::read) else { return failed(&"Arguments that nobody can read".into()) };
        let files = files.into_iter().map(|(name, file)| (name, file.into())).collect();
        // The bus knows that. What a program says about itself can be wrong.
        let user = async { DBusProxy::new(bus).await?.get_connection_unix_user(who.as_ref().into()).await };
        let Ok(user) = user.await else { return refusal(DENIED) };
        let work = match (self.kind.prepare)(Request { who: user, action: what, arguments, files }) {
            Ok(work) => work,
            Err(failure) => return failed(&failure),
        };
        match may(bus, who, action).await {
            Ok(true) => {}
            Ok(false) => return refusal(DENIED),
            Err(e) => {
                eprintln!("no permission for {action}: {e:#}");
                return refusal(DENIED);
            }
        }
        let late = async {
            Timer::after(LONGEST).await;
            self.state.is_stuck.store(true, Ordering::Relaxed);
            Err("It takes too long".into())
        };
        match future::or(blocking::unblock(work), late).await {
            Ok(()) => answer(0, SUCCESS, None),
            Err(failure) => {
                eprintln!("{action}: {}", failure.1.as_deref().unwrap_or("it didn't work"));
                failed(&failure)
            }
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
        files: HashMap<String, zvariant::OwnedFd>,
    ) -> Vec<u8> {
        let Some(who) = header.sender() else { return refusal(DENIED) };
        // KDE's library waits for the signal, not for the answer. Nobody else has to know, and another program that has
        // asked for the same would take it for its own.
        let emitter = emitter.set_destination(who.as_ref().into());
        if self.state.is_busy.swap(true, Ordering::Relaxed) {
            let answer = refusal(BUSY);
            let _ = Self::remote_signal(&emitter, DONE, &action, &answer).await;
            return answer;
        }
        let _ = Self::remote_signal(&emitter, STARTED, &action, &[]).await;
        let answer = self.perform(bus, who, &action, &arguments, files).await;
        let _ = Self::remote_signal(&emitter, DONE, &action, &answer).await;
        self.state.is_busy.store(self.state.is_stuck.load(Ordering::Relaxed), Ordering::Relaxed);
        self.state.used.notify(usize::MAX);
        answer
    }

    /// Nothing here takes long enough.
    #[zbus(name = "stopAction")]
    fn stop_action(&self, _action: String) {}

    #[zbus(signal, name = "remoteSignal")]
    async fn remote_signal(emitter: &SignalEmitter<'_>, r#type: i32, action: &str, blob: &[u8]) -> zbus::Result<()>;
}

/// Runs until nobody has needed it for a while.
pub fn run(kind: &'static Kind) -> Result<()> {
    let state = Arc::new(State::default());
    service::run(async {
        let bus = service::system().await?;
        bus.object_server().at("/", Helper { kind, state: state.clone() }).await?;
        service::drive(&bus, async {
            if let Err(e) = bus.request_name_with_flags(kind.name, RequestNameFlags::DoNotQueue.into()).await {
                bail!("can't be {}: {e}", kind.name);
            }
            loop {
                let again = state.used.listen();
                if state.is_stuck.load(Ordering::Relaxed) {
                    // The answer has to leave first.
                    Timer::after(Duration::from_millis(500)).await;
                    bail!("something hangs, so this ends");
                }
                let idle = async { Timer::after(IDLE).await; true };
                if future::or(idle, async { again.await; false }).await && !state.is_busy.load(Ordering::Relaxed) {
                    return Ok(());
                }
            }
        }).await
    })
}
