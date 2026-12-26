// SPDX-FileCopyrightText: 2009 Jaroslav Reznik <jreznik@redhat.com>
// SPDX-FileCopyrightText: 2023 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! When a program wants to do something that needs an administrator, polkit asks us, and we ask for the password.
mod helper;
mod window;

use anyhow::{Context, Result, bail};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use futures_lite::{StreamExt, future};
use helper::{Helper, Said};
use saphirre_kde::service;
use saphirre_kde::text::Texts;
use saphirre_polkit_agent::{Ask, FromWindow, KDE, ToWindow, protect};
use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use window::Window;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, DBusError, interface};

const NAME: &str = "org.kde.polkit-kde-authentication-agent-1";
const POLKIT: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY: &str = "/org/freedesktop/PolicyKit1/Authority";
const PATH: &str = "/org/kde/PolicyKit1/AuthenticationAgent";
const TRIES: u32 = 3;
/// How long it may take to find somebody's name.
const LOOK_UP: Duration = Duration::from_secs(10);
/// Seconds until we ask polkit again to take us.
const AGAIN: [u64; 5] = [1, 2, 5, 10, 20];

pub enum Event {
    /// From the conversation with this number.
    Helper(u32, Said),
    /// None when it is gone.
    Window(Option<FromWindow>),
    Tell(ToWindow),
    Cancel,
}

struct User {
    login: String,
    shown: String,
}

/// What is being asked right now.
struct Current {
    cookie: String,
    action: String,
    events: Sender<Event>,
}

#[derive(Default)]
struct Shared {
    current: Option<Current>,
    /// What programs said about their windows, for each action.
    parents: HashMap<String, String>,
    tokens: HashMap<String, String>,
}

#[derive(Clone, Default)]
struct State(Arc<Mutex<Shared>>);

impl State {
    fn lock(&self) -> MutexGuard<'_, Shared> { self.0.lock().unwrap_or_else(PoisonError::into_inner) }

    /// If the window for this action is open, it hears of it.
    fn tell(&self, action: &str, what: ToWindow) {
        if let Some(c) = self.lock().current.as_ref().filter(|c| c.action == action) {
            let _ = c.events.try_send(Event::Tell(what));
        }
    }
}

/// While it exists, others have to wait.
struct Busy(State);

impl Drop for Busy {
    fn drop(&mut self) { self.0.lock().current = None; }
}

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.PolicyKit1.Error")]
enum Error {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
}

struct Agent {
    state: State,
    bus: Connection,
    words: Texts,
}

type Identity = (String, HashMap<String, OwnedValue>);

#[interface(name = "org.freedesktop.PolicyKit1.AuthenticationAgent")]
impl Agent {
    /// Returns when the person is done. If the password was right, polkit knows already.
    async fn begin_authentication(&self, action_id: String, message: String, _icon_name: String, _details: HashMap<String, String>, cookie: String, identities: Vec<Identity>) -> Result<(), Error> {
        let (sender, events) = async_channel::unbounded();
        let _busy = {
            let mut shared = self.state.lock();
            if shared.current.is_some() {
                return Err(Error::Failed(self.words.get("", "Another client is already authenticating, please try again later.")));
            }
            shared.current = Some(Current { cookie: cookie.clone(), action: action_id.clone(), events: sender.clone() });
            Busy(self.state.clone())
        };
        // polkit can name somebody twice. KDE's shows people in another order after every login.
        let mut ids: Vec<u32> = Vec::new();
        for id in identities.iter().filter(|(kind, _)| kind == "unix-user").filter_map(|(_, details)| u32::try_from(details.get("uid")?).ok()) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let me = rustix::process::getuid().as_raw();
        let mut known = people(ids.iter().copied().chain([me]).collect()).await;
        let me = known.pop().flatten().map(|p| p.0);
        let mut users: Vec<User> = Vec::new();
        for user in known.into_iter().flatten().map(|p| self.user(p)) {
            if users.iter().all(|u| u.login != user.login) {
                users.push(user);
            }
        }
        if users.is_empty() {
            return Err(Error::Failed(self.words.get("Error response when polkit calls us with an empty list of identities", "No user to authenticate as. Please check your system configuration.")));
        }
        let mut ask = Ask {
            current: users.iter().position(|u| Some(&u.login) == me.as_ref()).unwrap_or(0),
            users: users.iter().map(|u| u.shown.clone()).collect(),
            message,
            action: action_id,
            ..Ask::default()
        };
        if let Err(e) = self.describe(&mut ask).await {
            eprintln!("Nothing known about {}: {e:#}", ask.action);
        }
        self.converse(ask, &users, &cookie, sender, events).await.map_err(|e| Error::Failed(format!("{e:#}")))
    }

    fn cancel_authentication(&self, cookie: String) -> Result<(), Error> {
        match self.state.lock().current.as_ref().filter(|c| c.cookie == cookie) {
            Some(c) => {
                let _ = c.events.try_send(Event::Cancel);
                Ok(())
            }
            None => Err(Error::Failed(format!("No pending authentication request for cookie '{cookie}'"))),
        }
    }
}

impl Agent {
    fn user(&self, (login, full): (String, String)) -> User {
        let shown = if full.is_empty() { login.clone() } else {
            self.words.get("%1 is the full user name, %2 is the user login name", "%1 (%2)").replace("%2", &login).replace("%1", &full)
        };
        User { login, shown }
    }

    /// What polkit knows about the action, for the details.
    async fn describe(&self, ask: &mut Ask) -> Result<()> {
        type Action = (String, String, String, String, String, String, u32, u32, u32, HashMap<String, String>);
        let all: Vec<Action> = self.bus.call_method(Some(POLKIT), AUTHORITY, Some("org.freedesktop.PolicyKit1.Authority"), "EnumerateActions", &locale()).await?.body().deserialize()?;
        let (_, description, _, vendor, vendor_url, ..) = all.into_iter().find(|a| a.0 == ask.action).context("polkit doesn't list it")?;
        (ask.description, ask.vendor, ask.vendor_url) = (description, vendor, vendor_url);
        Ok(())
    }

    async fn converse(&self, mut ask: Ask, users: &[User], cookie: &str, sender: Sender<Event>, events: Receiver<Event>) -> Result<()> {
        let token = {
            let shared = self.state.lock();
            ask.parent = shared.parents.get(&ask.action).cloned().unwrap_or_default();
            shared.tokens.get(&ask.action).cloned()
        };
        let tasks = self.bus.executor();
        let window = Window::open(token.as_deref())?;
        let _window = tasks.spawn(window.listen(sender.clone()), "window");
        let (mut user, mut round, mut failed) = (ask.current, 0, 0);
        window.tell(&ToWindow::Ask(ask)).await;
        loop {
            // A new conversation for every try, and for every person.
            round += 1;
            let helper = Helper::start(&users[user].login, cookie).await.inspect_err(|e| eprintln!("Cannot check the password: {e:#}")).ok();
            let _helper = match &helper {
                Some(h) => Some(tasks.spawn(h.listen(round, sender.clone()), "helper")),
                None => {
                    sender.send(Event::Helper(round, Said::Done(false))).await?;
                    None
                }
            };
            let answer = async |p: Secret| if let Some(h) = &helper {
                // If it has ended, `listen` says so.
                let _ = h.answer(&p.0).await;
            };
            // Whoever types fast answers before the question. But every question gets only one answer.
            let (mut early, mut waits, mut is_first) = (None, false, true);
            loop {
                match events.recv().await? {
                    Event::Helper(from, _) if from != round => {}
                    Event::Helper(_, Said::Question) => {
                        is_first = false;
                        match early.take() {
                            Some(p) => answer(p).await,
                            None => {
                                waits = true;
                                window.tell(&ToWindow::Question).await;
                            }
                        }
                    }
                    Event::Helper(_, Said::Problem(text)) => window.tell(&ToWindow::Problem(text)).await,
                    Event::Helper(_, Said::Info(text)) => window.tell(&ToWindow::Info(text)).await,
                    Event::Helper(_, Said::Done(true)) => return Ok(()),
                    Event::Helper(_, Said::Done(false)) => {
                        failed += 1;
                        if failed == TRIES {
                            return Ok(());
                        }
                        window.tell(&ToWindow::Failed).await;
                        break;
                    }
                    Event::Window(Some(FromWindow::Password(p))) => {
                        let p = Secret(p);
                        if std::mem::take(&mut waits) {
                            answer(p).await;
                        } else if is_first {
                            early.get_or_insert(p);
                        }
                    }
                    Event::Window(Some(FromWindow::User(n))) => {
                        user = n.min(users.len() - 1);
                        break;
                    }
                    Event::Window(Some(FromWindow::Cancel) | None) | Event::Cancel => return Ok(()),
                    Event::Tell(what) => window.tell(&what).await,
                }
            }
        }
    }
}

/// Nothing of it stays in memory.
struct Secret(String);

impl Drop for Secret {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
        std::hint::black_box(&bytes);
    }
}

/// Programs say here which window wants something, before they ask polkit.
struct Hints(State);

#[interface(name = "org.kde.Polkit1AuthAgent")]
impl Hints {
    #[zbus(name = "setWIdForAction")]
    fn set_wid_for_action(&self, action: String, id: u64) { self.set_window_handle_for_action(action, id.to_string()); }

    #[zbus(name = "setWindowHandleForAction")]
    fn set_window_handle_for_action(&self, action: String, handle: String) {
        self.0.tell(&action, ToWindow::Parent(handle.clone()));
        self.0.lock().parents.insert(action, handle);
    }

    #[zbus(name = "setActivationTokenForAction")]
    fn set_activation_token_for_action(&self, action: String, token: String) {
        self.0.tell(&action, ToWindow::Token(token.clone()));
        self.0.lock().tokens.insert(action, token);
    }
}

/// Login and full name. `getent` also knows people who aren't in /etc/passwd.
fn person(id: u32) -> Option<(String, String)> {
    let found = Command::new("getent").args(["passwd", &id.to_string()]).output().ok()?;
    parts(&String::from_utf8_lossy(&found.stdout))
}

/// All at the same time, because a server in the network may know them, or may not answer.
async fn people(ids: Vec<u32>) -> Vec<Option<(String, String)>> {
    let all: Vec<_> = ids.into_iter().map(|id| blocking::unblock(move || person(id))).collect();
    let end = Instant::now() + LOOK_UP;
    let mut found = Vec::new();
    for one in all {
        found.push(future::or(one, async { Timer::at(end).await; None }).await);
    }
    found
}

fn parts(line: &str) -> Option<(String, String)> {
    let mut fields = line.trim_end().split(':');
    let login = fields.next().filter(|l| !l.is_empty())?;
    let about = fields.nth(3)?;
    Some((login.into(), about.split(',').next().unwrap_or_default().into()))
}

fn locale() -> String { ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty()).unwrap_or_else(|| "en_US.UTF-8".into()) }

/// From now on, polkit asks us about everything in this session.
async fn enroll(system: &Connection) -> Result<()> {
    let (login, manager) = ("org.freedesktop.login1", "org.freedesktop.login1.Manager");
    // Ours, or the one on the screen, as we are a service of the user and in no session.
    let path: OwnedObjectPath = system.call_method(Some(login), "/org/freedesktop/login1", Some(manager), "GetSession", &"auto").await?.body().deserialize()?;
    let id: OwnedValue = system.call_method(Some(login), &path, Some("org.freedesktop.DBus.Properties"), "Get", &("org.freedesktop.login1.Session", "Id")).await?.body().deserialize()?;
    let subject = ("unix-session", HashMap::from([("session-id", Value::from(String::try_from(id)?))]));
    system.call_method(Some(POLKIT), AUTHORITY, Some("org.freedesktop.PolicyKit1.Authority"), "RegisterAuthenticationAgent", &(subject, locale(), PATH)).await?;
    Ok(())
}

async fn work(session: &Connection, system: &Connection) -> Result<()> {
    let state = State::default();
    session.object_server().at("/org/kde/Polkit1AuthAgent", Hints(state.clone())).await?;
    // A new one takes the place of the old one.
    if !service::register(session, NAME).await? {
        let _ = session.call_method(Some(NAME), "/MainApplication", Some("org.qtproject.Qt.QCoreApplication"), "quit", &()).await;
        for n in 0.. {
            if service::register(session, NAME).await? {
                break;
            }
            if n == 80 {
                bail!("another agent is running and doesn't end");
            }
            Timer::after(Duration::from_millis(100)).await;
        }
    }
    system.object_server().at(PATH, Agent { state: state.clone(), bus: system.clone(), words: Texts::load(KDE) }).await?;
    let mut polkit = zbus::fdo::DBusProxy::new(system).await?.receive_name_owner_changed_with_args(&[(0, POLKIT)]).await?;
    enroll(system).await.context("polkit doesn't want us")?;
    // It forgets us when it starts again.
    while let Some(change) = polkit.next().await {
        // Nobody waits for this answer now.
        if let Some(c) = &state.lock().current {
            let _ = c.events.try_send(Event::Cancel);
        }
        if change.args().is_ok_and(|a| a.new_owner().is_some()) {
            let mut left = AGAIN.iter();
            while let Err(e) = enroll(system).await {
                eprintln!("polkit doesn't want us any more: {e:#}");
                // systemd starts us once more.
                let Some(wait) = left.next() else { bail!("nobody would ask for passwords") };
                Timer::after(Duration::from_secs(*wait)).await;
            }
        }
    }
    future::pending().await
}

fn main() -> Result<()> {
    protect();
    service::run(async {
        let (session, system) = (service::session().await?, service::system().await?);
        service::drive(&system, service::drive(&session, work(&session, &system))).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people() {
        assert_eq!(parts("ada:x:1000:1000:Ada Lovelace,Room 1,,:/home/ada:/bin/bash\n"), Some(("ada".into(), "Ada Lovelace".into())));
        assert_eq!(parts("root:x:0:0::/root:/bin/bash"), Some(("root".into(), String::new())));
        assert_eq!(parts(""), None);
    }
}
