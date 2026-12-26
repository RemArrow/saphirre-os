// SPDX-FileCopyrightText: 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2005 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT AND GPL-3.0-or-later

//! Knows which programs belong to the session. At a logout it lets them save, or say that they don't want to end yet, and
//! remembers how to start them, so that they come back after the next login.
mod launch;
mod listen;

use anyhow::{Context, Result, bail};
use async_channel::{Receiver, Sender};
use async_io::{Async, Timer};
use async_signal::{Signal, Signals};
use futures_lite::io::{AsyncReadExt, AsyncWriteExt};
use futures_lite::{StreamExt, future};
use listen::Doors;
use rustix::process::{Resource, getrlimit};
use saphirre_kde::config::Config;
use saphirre_kde::notify::{self, Words};
use saphirre_kde::service;
use saphirre_kde::text::Texts;
use saphirre_ksmserver::connection::{Connection, Said, save, talk};
use saphirre_ksmserver::wire::{HEADER, ICE, Message, Property, body_length, ice};
use std::collections::{BTreeMap, HashMap};
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zbus::{Task, fdo, interface};

const NAME: &str = "org.kde.ksmserver";
const KWIN: service::Place = ["org.kde.KWin", "/Session", "org.kde.KWin.Session"];
/// Groups in the settings with the programs of a session.
const SESSION: &str = "Session: ";
const LAST: &str = "saved at previous logout";
const BY_PERSON: &str = "saved by user";
/// No message is longer. A property is a command or a name.
const LONGEST: usize = 1 << 24;
/// Files that we may need for other things than programs.
const SPARE_FILES: u64 = 128;
/// How long a program that removes old files may take. KDE's waited for good.
const TIDY: Duration = Duration::from_secs(10);

/// What KWin wants to know.
#[derive(Clone, Copy)]
enum Phase {
    Normal = 0,
    Saving = 1,
    Quitting = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum State {
    Idle,
    /// Saving, to log out.
    LogOut,
    /// Saving, and going on.
    Checkpoint,
    /// Everything has to end now.
    Killing,
}

/// From D-Bus, with where the answer goes.
enum Call {
    IsShuttingDown(Sender<bool>),
    Sessions(Sender<Vec<String>>),
    Current(Sender<String>),
    Save(Option<String>, Sender<()>),
    Restore(Sender<()>),
    LogOut(Sender<bool>),
    Reset(Sender<()>),
}

enum Event {
    Connected(UnixStream, [u8; 16]),
    Message(u32, Message),
    Gone(u32),
    Call(Call),
    SoundOver,
    /// KWin knows where the windows of the last session were.
    Loaded(Sender<()>),
    /// Something took as long as it may.
    Late,
}

struct Program {
    id: u32,
    connection: Connection,
    _reader: Task<()>,
    /// The name it keeps after a restart, as it is for others.
    name: Vec<u8>,
    properties: Vec<Property>,
    saved: bool,
    wants_to_talk: bool,
    /// Waits until all others have saved.
    last: bool,
}

/// Most programs use UTF-8. KDE's server read everything as Latin-1 and could not start programs with other letters again.
fn text(bytes: &[u8]) -> String { std::str::from_utf8(bytes).map_or_else(|_| bytes.iter().map(|b| char::from(*b)).collect(), str::to_owned) }

impl Program {
    fn values(&self, name: &str, kind: &str) -> &[Vec<u8>] { self.properties.iter().find(|p| p.name == name.as_bytes() && p.kind == kind.as_bytes()).map_or(&[], |p| &p.values) }

    fn program(&self) -> String { self.values("Program", "ARRAY8").first().map(|v| text(v)).unwrap_or_default() }

    fn person(&self) -> String { self.values("UserID", "ARRAY8").first().map(|v| text(v)).unwrap_or_default() }

    fn command(&self, name: &str) -> Vec<String> { self.values(name, "LISTofARRAY8").iter().map(|v| text(v)).collect() }

    /// 0 if it was running at logout, 1 always, 2 at once, 3 never.
    fn restart(&self) -> u8 { self.values("RestartStyleHint", "CARD8").first().and_then(|v| v.first().copied()).unwrap_or(0) }

    fn reset(&mut self) { (self.saved, self.wants_to_talk, self.last) = (false, false, false); }

    fn save(&mut self, kind: u8, log_out: bool) {
        self.reset();
        self.connection.save(kind, log_out, if log_out { talk::ANYTHING } else { talk::NOTHING }, false);
    }
}

async fn read(stream: Arc<Async<UnixStream>>, id: u32, to: Sender<Event>) {
    let mut swap = false;
    loop {
        let mut header = [0; HEADER];
        if (&*stream).read_exact(&mut header).await.is_err() {
            break;
        }
        let [major, minor, a, b, ..] = header;
        if (major, minor) == (ICE, ice::BYTE_ORDER) {
            swap = (a == 1) != cfg!(target_endian = "big");
        }
        let length = body_length(header, swap);
        let mut body = Vec::new();
        if length > LONGEST || (&*stream).take(length as u64).read_to_end(&mut body).await.is_err() || body.len() < length {
            break;
        }
        if to.send(Event::Message(id, Message { major, minor, small: [a, b], body })).await.is_err() {
            return;
        }
    }
    let _ = to.send(Event::Gone(id)).await;
}

/// The rest still goes out after we have forgotten the program.
async fn write(stream: Arc<Async<UnixStream>>, from: Receiver<Vec<u8>>) {
    while let Ok(message) = from.recv().await {
        if (&*stream).write_all(&message).await.is_err() {
            break;
        }
    }
}

struct Server {
    bus: zbus::Connection,
    events: Sender<Event>,
    words: Texts,
    config: Config,
    variables: Vec<(String, String)>,
    /// In the order in which they came.
    programs: Vec<Program>,
    /// Connections that don't belong to the session yet, and maybe never will.
    visitors: Vec<Program>,
    state: State,
    /// The group in the settings. Empty if nothing comes back.
    group: String,
    /// How many programs it had at the login.
    before: usize,
    /// Programs come back after the next login.
    keep: bool,
    /// Who talks to people right now. Everybody else waits.
    talking: Option<u32>,
    log_outs: Vec<Sender<bool>>,
    /// Somebody wants to log out as soon as this is saved.
    log_out_next: bool,
    sound: bool,
    ended: bool,
    /// Until then, programs may save.
    patience: Option<Instant>,
    /// Until then, they may end.
    killing: Option<Instant>,
    quiet: Option<Instant>,
    next: u32,
    names: u32,
}

impl Server {
    fn new(bus: &zbus::Connection, events: Sender<Event>, variables: Vec<(String, String)>) -> Self {
        let config = Config::open("ksmserverrc");
        let session = match &*config.get("General", "loginMode", "restorePreviousLogout".to_owned()) {
            "restorePreviousLogout" => Some(LAST),
            "restoreSavedSession" => Some(BY_PERSON),
            _ => None,
        };
        let group = session.map(|s| format!("{SESSION}{s}")).unwrap_or_default();
        let before = config.get(&group, "count", 0u32) as usize;
        Self {
            bus: bus.clone(), events, words: Texts::load("ksmserver"), config, variables, programs: Vec::new(), visitors: Vec::new(), state: State::Idle, group, before, keep: false, talking: None,
            log_outs: Vec::new(), log_out_next: false, sound: false, ended: false, patience: None, killing: None, quiet: None, next: 0, names: 0,
        }
    }

    fn session(&self) -> &str { self.group.strip_prefix(SESSION).unwrap_or_default() }

    async fn tell_kwin(&self, phase: Phase) {
        let _ = service::tell(&self.bus, KWIN, "setState", &(phase as u32)).await;
    }

    /// KWin has to be done before anything else changes.
    async fn kwin(&self, method: &str) { ask_kwin(&self.bus, method, self.session()).await; }

    fn is_saving(&self) -> bool { matches!(self.state, State::LogOut | State::Checkpoint) }

    fn wait_for_programs(&mut self) {
        self.config.reload();
        self.patience = Some(Instant::now() + Duration::from_secs(self.config.get("General", "clientShutdownTimeoutSecs", 15u32).into()));
    }

    /// One of the desktop's own events. If a sound plays, what comes back says when it is over.
    async fn tell_people(&self, name: &str, text: &str, stays: bool) -> Option<Receiver<()>> {
        let event = notify::Event::new("plasma_workspace", name);
        // The panel shows it, and may hang. Nobody has to wait for that.
        if let Some(m) = event.message(Words { text: text.into(), stays, ..Words::default() }) && let Err(e) = service::tell(&self.bus, notify::PLACE, "Notify", &m).await {
            eprintln!("nobody shows {text:?}: {e}");
        }
        event.sound()
    }

    /// Remove something that a program left behind and nobody needs. That can't take long, and a logout waits for it.
    async fn run(&self, command: Vec<String>) {
        let Some((name, words)) = command.split_first() else { return };
        let mut command = Command::new(name);
        command.args(words).envs(self.variables.iter().map(|(k, v)| (k, v)));
        if let Err(e) = service::wait(command, TIDY).await {
            eprintln!("can't run {name}: {e}");
        }
    }

    async fn log_out(&mut self) {
        if self.state == State::Killing && self.ended && !self.sound {
            self.logged_out(true);
            return;
        }
        if self.state >= State::LogOut {
            // First they finish. KDE's took their next answer as one about the logout, and they could lose something.
            self.log_out_next = self.state == State::Checkpoint;
            return;
        }
        self.log_out_next = false;
        self.tell_kwin(Phase::Saving).await;
        self.state = State::LogOut;
        self.config.reload();
        self.keep = self.config.get("General", "loginMode", "restorePreviousLogout".to_owned()) == "restorePreviousLogout";
        if self.keep {
            self.group = format!("{SESSION}{LAST}");
            // Before a program asks something, which changes the active window.
            self.kwin("aboutToSaveSession").await;
        }
        self.programs.iter_mut().for_each(|p| p.save(if self.keep { save::BOTH } else { save::GLOBAL }, true));
        self.wait_for_programs();
        self.go_on().await;
    }

    async fn checkpoint(&mut self, name: Option<String>) {
        if self.state != State::Idle {
            return;
        }
        if let Some(name) = name {
            self.group = format!("{SESSION}{name}");
        }
        if self.session().is_empty() || self.session() == LAST {
            self.group = format!("{SESSION}{BY_PERSON}");
        }
        (self.state, self.keep) = (State::Checkpoint, true);
        self.kwin("aboutToSaveSession").await;
        self.programs.iter_mut().for_each(|p| p.save(save::LOCAL, false));
        self.wait_for_programs();
        self.go_on().await;
    }

    /// Once everybody has saved, the next step.
    async fn go_on(&mut self) {
        if !self.is_saving() || self.programs.iter().any(|p| !p.saved && !p.last) {
            return;
        }
        let mut more = false;
        for p in self.programs.iter_mut().filter(|p| !p.saved && p.last) {
            p.last = false;
            p.connection.save_second_phase();
            more = true;
        }
        if more {
            return;
        }
        if self.keep { self.store().await } else { self.discard().await }
        if self.state == State::Checkpoint {
            self.programs.iter().for_each(|p| p.connection.save_complete());
            self.state = State::Idle;
            return;
        }
        let text = self.words.get("@info:status", "Session is exiting");
        if let Some(over) = self.tell_people("exitkde", &text, false).await {
            let events = self.events.clone();
            self.bus.executor().spawn(async move { if over.recv().await.is_ok() { let _ = events.send(Event::SoundOver).await; } }, "sound").detach();
            (self.sound, self.quiet) = (true, Some(Instant::now() + Duration::from_secs(5)));
        }
        (self.state, self.ended) = (State::Killing, false);
        self.tell_kwin(Phase::Quitting).await;
        self.programs.iter().for_each(|p| p.connection.end());
        self.killing = Some(Instant::now() + Duration::from_secs(10));
        self.see_whether_all_ended();
    }

    fn see_whether_all_ended(&mut self) {
        if self.state == State::Killing && self.programs.is_empty() {
            self.all_ended();
        }
    }

    fn all_ended(&mut self) {
        self.ended = true;
        if !self.sound {
            self.logged_out(true);
        }
    }

    fn logged_out(&mut self, yes: bool) { self.log_outs.drain(..).for_each(|l| _ = l.try_send(yes)); }

    /// One at a time may talk to people.
    fn next_to_talk(&mut self) {
        if self.talking.is_some() {
            return;
        }
        match self.programs.iter_mut().find(|p| p.wants_to_talk) {
            Some(p) => {
                p.wants_to_talk = false;
                p.connection.talk();
                (self.talking, self.patience) = (Some(p.id), None);
            }
            None => self.wait_for_programs(),
        }
    }

    /// Somebody wants to stay.
    async fn cancel(&mut self, id: u32) {
        self.talking = None;
        let name = self.program(id).map(|p| p.program()).unwrap_or_default();
        let text = self.words.get("", "Logout canceled by '%1'").replace("%1", &name);
        self.tell_people("cancellogout", &text, false).await;
        let mut old = Vec::new();
        for p in &mut self.programs {
            p.connection.cancelled();
            if p.saved {
                old.push(p.command("DiscardCommand"));
            }
            p.reset();
        }
        for command in old {
            self.run(command).await;
        }
        self.state = State::Idle;
        self.tell_kwin(Phase::Normal).await;
        self.logged_out(false);
    }

    fn program(&mut self, id: u32) -> Option<&mut Program> { self.programs.iter_mut().chain(&mut self.visitors).find(|p| p.id == id) }

    async fn forget(&mut self, id: u32) {
        self.visitors.retain(|p| p.id != id);
        let before = self.programs.len();
        self.programs.retain(|p| p.id != id);
        if self.programs.len() == before {
            return;
        }
        if self.talking == Some(id) {
            self.talking = None;
            self.next_to_talk();
        }
        self.go_on().await;
        self.see_whether_all_ended();
    }

    fn connected(&mut self, stream: UnixStream, secret: [u8; 16]) -> Result<()> {
        let stream = Arc::new(Async::new(stream)?);
        let (out, messages) = async_channel::unbounded();
        self.next += 1;
        let tasks = self.bus.executor();
        tasks.spawn(write(stream.clone(), messages), "write").detach();
        let reader = tasks.spawn(read(stream, self.next, self.events.clone()), "read");
        self.visitors.push(Program {
            id: self.next, connection: Connection::new(out, secret), _reader: reader, name: Vec::new(), properties: Vec::new(), saved: false, wants_to_talk: false, last: false,
        });
        Ok(())
    }

    /// Like libSM would make one: where, when, who, and how many before.
    fn new_name(&mut self) -> Vec<u8> {
        let mut parts = [0i32; 4];
        rustix::system::uname().nodename().to_bytes().iter().enumerate().for_each(|(n, c)| parts[n % 4] += i32::from(*c as i8));
        let place: String = parts.iter().map(|p| format!("{p:x}")).collect();
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs());
        let name = format!("10{place}{time:013}{:010}{:04}", std::process::id(), self.names);
        self.names = (self.names + 1) % 10000;
        name.into_bytes()
    }

    async fn message(&mut self, id: u32, message: &Message) {
        let (state, talks) = (self.state, self.talking == Some(id));
        let Some(p) = self.program(id) else { return };
        match p.connection.take(message) {
            Said::Nothing => {}
            Said::Hello if state == State::Killing => p.connection.refuse("Connection rejected: ksmserver is shutting down"),
            Said::Hello => {
                p.connection.welcome();
                self.programs.extend(self.visitors.extract_if(.., |p| p.id == id));
            }
            Said::Register(name) => {
                let name = name.unwrap_or_else(|| self.new_name());
                let Some(p) = self.program(id) else { return };
                p.connection.registered(&name);
                p.name = name;
                p.connection.save(save::LOCAL, false, talk::NOTHING, false);
                p.connection.save_complete();
            }
            Said::SaveRequest { shutdown, global, kind, style, fast } => {
                if shutdown {
                    eprintln!("{} wants to log out, but that only works over D-Bus", p.program());
                }
                if !global {
                    p.connection.save(kind, false, style, fast);
                    p.connection.save_complete();
                }
            }
            Said::SecondPhase => {
                p.last = true;
                self.go_on().await;
            }
            Said::Saved if state == State::Idle => {
                // Nobody asked for it any more.
                let command = p.command("DiscardCommand");
                self.run(command).await;
            }
            Said::Saved => {
                p.saved = true;
                self.go_on().await;
                self.wait_for_programs();
            }
            Said::MayTalk => {
                if state == State::LogOut { p.wants_to_talk = true } else { p.connection.talk() }
                self.next_to_talk();
            }
            Said::Talked { cancel } if talks => {
                self.talking = None;
                if cancel { self.cancel(id).await } else { self.next_to_talk() }
            }
            Said::Talked { .. } => {}
            Said::Set(all) => {
                for new in all {
                    p.properties.retain(|old| old.name != new.name);
                    p.properties.push(new);
                }
            }
            Said::Delete(names) => p.properties.retain(|old| !names.contains(&old.name)),
            Said::Get => p.connection.properties(&p.properties),
            Said::End => self.forget(id).await,
        }
    }

    async fn call(&mut self, call: Call) {
        match call {
            Call::IsShuttingDown(to) => _ = to.try_send(self.state >= State::LogOut),
            Call::Sessions(to) => {
                let sessions = self.config.groups().into_iter().filter_map(|g| g.strip_prefix(SESSION).map(str::to_owned));
                let _ = to.try_send(std::iter::once("default".into()).chain(sessions).collect());
            }
            Call::Current(to) => _ = to.try_send(self.session().into()),
            Call::Save(name, to) => {
                self.checkpoint(name).await;
                let _ = to.try_send(());
            }
            Call::Restore(to) if self.group.is_empty() => _ = to.try_send(()),
            Call::Restore(to) => {
                let (bus, events, session) = (self.bus.clone(), self.events.clone(), self.session().to_owned());
                self.bus.executor().spawn(async move {
                    ask_kwin(&bus, "loadSession", &session).await;
                    let _ = events.send(Event::Loaded(to)).await;
                }, "load").detach();
            }
            Call::LogOut(to) => {
                self.log_outs.push(to);
                self.log_out().await;
            }
            Call::Reset(to) if self.state == State::Idle => _ = to.try_send(()),
            // A window stays open, for example. KDE's forgot to tell the compositor, and those who wait.
            Call::Reset(to) => {
                self.state = State::Idle;
                (self.talking, self.killing, self.quiet, self.sound, self.ended) = (None, None, None, false, false);
                self.programs.iter_mut().for_each(Program::reset);
                self.logged_out(false);
                self.tell_kwin(Phase::Normal).await;
                let _ = to.try_send(());
            }
        }
    }

    async fn late(&mut self) {
        let now = Instant::now();
        let is_over = |t: &mut Option<Instant>| t.take_if(|t| *t <= now).is_some();
        if is_over(&mut self.patience) && self.is_saving() && self.talking.is_none() {
            for p in self.programs.iter_mut().filter(|p| !p.last) {
                p.saved = true;
            }
            self.go_on().await;
            self.wait_for_programs();
        }
        if is_over(&mut self.killing) && self.state == State::Killing {
            self.programs.iter().for_each(|p| eprintln!("{} doesn't end", p.program()));
            self.all_ended();
        }
        if is_over(&mut self.quiet) {
            self.sound_over();
        }
    }

    fn sound_over(&mut self) {
        if std::mem::take(&mut self.sound) && self.ended {
            self.logged_out(true);
        }
    }

    /// Programs of the last session. What they need to save again belongs to them now.
    async fn store(&mut self) {
        self.config.reload();
        let left_out = self.config.get("General", "excludeApps", String::new()).to_lowercase();
        let left_out: Vec<&str> = left_out.split([',', ':']).filter(|n| !n.is_empty()).collect();
        let group = self.group.clone();
        let mut old = self.discards(&group);
        old.retain(|command| !command.is_empty() && self.programs.iter().all(|p| p.command("DiscardCommand") != *command));
        self.config.keys(&group).iter().for_each(|k| self.config.delete(&group, k));
        self.kwin("finishSaveSession").await;
        let mut count = 0u32;
        for p in &self.programs {
            let (program, restart) = (p.program(), p.command("RestartCommand"));
            let is_left_out = |name: &str| left_out.contains(&&*name.to_lowercase());
            if p.restart() == 3 || program.is_empty() && restart.is_empty() || is_left_out(&program) || is_left_out(program.rsplit('/').next().unwrap_or_default()) {
                continue;
            }
            count += 1;
            let mut set = |key: &str, value: String| self.config.set(&group, &format!("{key}{count}"), &value);
            set("program", program);
            set("clientId", text(&p.name));
            set("restartStyleHint", p.restart().to_string());
            set("userId", p.person());
            self.config.set(&group, &format!("restartCommand{count}"), &restart);
            self.config.set_paths(&group, &format!("discardCommand{count}"), &p.command("DiscardCommand"));
        }
        self.config.set(&group, "count", &count);
        if let Err(e) = self.config.save() {
            // Then the one before comes back, and needs what belongs to it.
            eprintln!("the session is not saved: {e:#}");
            return;
        }
        for command in old {
            self.run(command).await;
        }
    }

    fn discards(&self, group: &str) -> Vec<Vec<String>> {
        let count = self.config.get(group, "count", 0u32);
        (1..=count).map(|n| self.config.get(group, &format!("discardCommand{n}"), Vec::new())).collect()
    }

    /// Nothing comes back, so what programs kept for that can go. But only what they already had then.
    async fn discard(&self) {
        let known = self.discards(&self.group);
        for command in self.programs.iter().map(|p| p.command("DiscardCommand")) {
            if !command.is_empty() && known.contains(&command) {
                self.run(command).await;
            }
        }
    }

    async fn restore(&mut self) {
        if self.state != State::Idle {
            return;
        }
        let get = |key: &str, n: usize| self.config.get(&self.group, &format!("{key}{n}"), String::new());
        let all: Vec<(String, Vec<String>)> = (1..=self.before).filter(|n| get("restartStyleHint", *n) != "3").map(|n| (n, get("clientId", n))).filter_map(|(n, id)| {
            let command: Vec<String> = self.config.get(&self.group, &format!("restartCommand{n}"), Vec::new());
            // KDE's would ask for the password of somebody else, with a program that isn't there any more.
            let person = get("userId", n);
            let mine = person.is_empty() || person == whoami();
            let running = self.programs.iter().any(|p| text(&p.name) == id);
            (mine && !running && !command.is_empty()).then_some((id, command))
        }).collect();
        // A program that forgets to go away would start more often every time.
        let mut often: BTreeMap<&str, u64> = BTreeMap::new();
        all.iter().for_each(|(_, c)| *often.entry(&*c[0]).or_default() += 1);
        let limit = getrlimit(Resource::Nofile).current.unwrap_or(u64::MAX) / 4;
        often.retain(|_, n| *n >= limit);
        for name in often.keys() {
            let text = self.words.get("@label notification; %1 is an executable name", "Unable to restore <application>%1</application> because it is broken and has exhausted the system's session restoration resources. Please report this to the app's developers.");
            self.tell_people("fatalerror", &plain(&text).replace("%1", name), false).await;
        }
        for (_, command) in all.iter().filter(|(_, c)| !often.contains_key(&*c[0])) {
            if let Err(e) = launch::start(&self.bus, command, &self.variables).await {
                eprintln!("{} doesn't come back: {e:#}", command[0]);
            }
        }
    }

    /// Programs that open connections and never close them must not take away all the files.
    async fn too_many(&self) -> bool {
        let limit = getrlimit(Resource::Nofile).current.unwrap_or(u64::MAX).saturating_sub(SPARE_FILES);
        if ((self.programs.len() + self.visitors.len()) as u64) < limit {
            return false;
        }
        let mut names: HashMap<String, usize> = HashMap::new();
        for p in &self.programs {
            let names_of = [p.program(), p.command("RestartCommand").into_iter().next().unwrap_or_default(), self.words.get("@label an unknown executable is using resources", "[unknown]")];
            *names.entry(names_of.into_iter().find(|n| !n.is_empty()).unwrap_or_default()).or_default() += 1;
        }
        let mut names: Vec<_> = names.into_iter().collect();
        names.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        let list = names.iter().take(3).map(|(name, n)| format!("{name}:{n}")).collect::<Vec<_>>().join(", ");
        let text = self.words.get("@label notification; %1 is a list of executables", "Unable to manage some apps because the system's session management resources are exhausted. Here are the top three consumers of session resources:\n%1");
        self.tell_people("fatalerror", &plain(&text).replace("%1", &list), true).await;
        true
    }

    async fn handle(&mut self, event: Event) {
        match event {
            Event::Connected(stream, secret) => {
                if !self.too_many().await && let Err(e) = self.connected(stream, secret) {
                    eprintln!("a program can't join: {e:#}");
                }
            }
            Event::Message(id, message) => self.message(id, &message).await,
            Event::Gone(id) => self.forget(id).await,
            Event::Call(call) => self.call(call).await,
            Event::SoundOver => self.sound_over(),
            Event::Loaded(to) => {
                self.restore().await;
                let _ = to.try_send(());
            }
            Event::Late => self.late().await,
        }
        if self.log_out_next && self.state == State::Idle {
            self.log_out().await;
        }
    }

    async fn serve(&mut self, events: &Receiver<Event>) -> Result<()> {
        loop {
            let first = [self.patience, self.killing, self.quiet].into_iter().flatten().min();
            let late = async {
                match first {
                    Some(at) => _ = Timer::at(at).await,
                    None => future::pending().await,
                }
                Ok(Event::Late)
            };
            let event = future::or(async { events.recv().await }, late).await?;
            self.handle(event).await;
        }
    }
}

/// Without KDE's marks for kinds of words.
fn plain(text: &str) -> String { text.replace("<application>", "").replace("</application>", "") }

fn whoami() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let id = rustix::process::getuid().as_raw().to_string();
        let found = Command::new("getent").args(["passwd", &id]).output();
        found.ok().and_then(|f| Some(String::from_utf8_lossy(&f.stdout).split_once(':')?.0.to_owned())).unwrap_or_default()
    }).clone()
}

async fn ask_kwin(bus: &zbus::Connection, method: &str, session: &str) {
    if let Err(e) = service::ask(bus, KWIN, method, &session).await {
        eprintln!("KWin doesn't know about the session ({method}): {e}");
    }
}

struct Interface(Sender<Event>);

impl Interface {
    async fn ask<T>(&self, call: impl FnOnce(Sender<T>) -> Call) -> fdo::Result<T> {
        let (to, answer) = async_channel::bounded(1);
        let gone = |_| fdo::Error::Failed("the session is over".into());
        self.0.send(Event::Call(call(to))).await.map_err(|_| fdo::Error::Failed("the session is over".into()))?;
        answer.recv().await.map_err(gone)
    }
}

#[interface(name = "org.kde.KSMServerInterface")]
impl Interface {
    #[zbus(name = "isShuttingDown")]
    async fn is_shutting_down(&self) -> fdo::Result<bool> { self.ask(Call::IsShuttingDown).await }

    #[zbus(name = "sessionList")]
    async fn session_list(&self) -> fdo::Result<Vec<String>> { self.ask(Call::Sessions).await }

    #[zbus(name = "currentSession")]
    async fn current_session(&self) -> fdo::Result<String> { self.ask(Call::Current).await }

    #[zbus(name = "saveCurrentSession")]
    async fn save_current_session(&self) -> fdo::Result<()> { self.ask(|to| Call::Save(None, to)).await }

    #[zbus(name = "saveCurrentSessionAs")]
    async fn save_current_session_as(&self, name: String) -> fdo::Result<()> { self.ask(|to| Call::Save(Some(name), to)).await }

    /// Once, after the login. Returns when all programs are on their way.
    #[zbus(name = "restoreSession")]
    async fn restore_session(&self) -> fdo::Result<()> { self.ask(Call::Restore).await }

    /// Returns whether everything ended, or false if a program wants to stay.
    #[zbus(name = "closeSession")]
    async fn close_session(&self) -> fdo::Result<bool> { self.ask(Call::LogOut).await }

    #[zbus(name = "resetLogout")]
    async fn reset_logout(&self) -> fdo::Result<()> { self.ask(Call::Reset).await }
}

/// Everything that starts from now on finds us.
async fn publish(bus: &zbus::Connection, variables: &[(String, String)]) {
    for (name, value) in variables {
        let _ = bus.call_method(Some("org.kde.Startup"), "/Startup", Some("org.kde.Startup"), "updateLaunchEnv", &(name, value)).await;
    }
    let all: HashMap<_, _> = variables.iter().map(|(k, v)| (k, v)).collect();
    let _ = bus.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "UpdateActivationEnvironment", &all).await;
    let all: Vec<_> = variables.iter().map(|(k, v)| format!("{k}={v}")).collect();
    if let Err(e) = bus.call_method(Some("org.freedesktop.systemd1"), "/org/freedesktop/systemd1", Some("org.freedesktop.systemd1.Manager"), "SetEnvironment", &all).await {
        eprintln!("systemd doesn't tell new programs about us: {e}");
    }
}

async fn work(bus: &zbus::Connection) -> Result<()> {
    // Before anything of its own gets replaced.
    if fdo::DBusProxy::new(bus).await?.name_has_owner(NAME.try_into()?).await? {
        bail!("another one is running");
    }
    let doors = Doors::open()?;
    publish(bus, &doors.variables).await;
    let (sender, events) = async_channel::unbounded();
    let mut server = Server::new(bus, sender.clone(), doors.variables.clone());
    bus.object_server().at("/KSMServer", Interface(sender.clone())).await?;
    service::tell(bus, ["org.kde.KSplash", "/KSplash", "org.kde.KSplash"], "setStage", &"ksmserver").await?;
    if !service::register(bus, NAME).await? {
        bail!("another one is running");
    }
    let knocking = async {
        let mut all = doors.all.iter().map(|d| Box::pin(knock(d, &sender))).collect::<Vec<_>>();
        // They never end by themselves.
        match all.len() {
            1 => all.remove(0).await,
            _ => future::or(all.remove(1), all.remove(0)).await,
        }
    };
    let mut signals = Signals::new([Signal::Term, Signal::Int, Signal::Hup])?;
    let ended = async {
        while let Some(signal) = signals.next().await {
            if !matches!(signal, Ok(Signal::Hup)) {
                break;
            }
        }
        Ok(())
    };
    future::or(ended, future::or(server.serve(&events), knocking)).await
}

async fn knock(door: &listen::Door, to: &Sender<Event>) -> Result<()> {
    loop {
        match door.listener.accept().await {
            Ok((stream, _)) => to.send(Event::Connected(stream.into_inner()?, door.secret)).await.context("the session is over")?,
            Err(e) => {
                eprintln!("a program can't join: {e}");
                Timer::after(Duration::from_millis(500)).await;
            }
        }
    }
}

fn main() -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus)).await
    })
}
