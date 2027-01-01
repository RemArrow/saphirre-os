// SPDX-FileCopyrightText: 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2023 Janet Blackquill <uhhadd@gmail.com>
// SPDX-FileCopyrightText: 2026 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Qt calls back synchronously, even from a property notification. Finish each transition before
//! taking another order from the theme. In particular a prompt can get its answer right away.
use crate::qt::{self, Change};
use anyhow::{Context, Result};
use cxx_qt_lib::QString;
use rustix::io::Errno;
use saphirre_kde::config::Config;
use saphirre_lock_worker::{FINGER, LIMIT, Message, REGULAR, SERVICES, pair, read, tell};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::File;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use std::{env, thread};
use zeroize::Zeroizing;

const NAMES: [&str; 5] = ["Regular", "Fingerprint", "Smartcard", "Face", "Universal2Factor"];

/// Open from the beginning, since an update may replace it while the screen is locked.
static PROGRAM: OnceLock<File> = OnceLock::new();

struct Worker {
    child: Child,
    fd: OwnedFd,
    waiting: bool,
    answered: bool,
}

impl Worker {
    fn new(kind: usize) -> Result<Self> {
        let (fd, other) = pair()?;
        let program = PROGRAM.get().context("no worker")?.as_raw_fd();
        let mut command = Command::new(format!("/proc/self/fd/{program}"));
        command.arg0("lock-worker").arg(std::process::id().to_string()).arg(SERVICES[kind]);
        command.stdin(other).stdout(Stdio::null()).env_remove("WAYLAND_SOCKET");
        // Safety: only an async-signal-safe system call in the child. Even an inherited compositor socket stays private.
        unsafe {
            command.pre_exec(|| {
                if libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // Ours are blocked for the descriptor. PAM and whatever it starts must get theirs.
                let mut none = std::mem::zeroed();
                libc::sigemptyset(&mut none);
                libc::pthread_sigmask(libc::SIG_SETMASK, &none, std::ptr::null_mut());
                Ok(())
            });
        }
        Ok(Self { child: command.spawn()?, fd, waiting: false, answered: false })
    }

    fn respond(&mut self, bytes: &[u8]) -> Result<()> {
        self.waiting = false;
        self.answered = true;
        tell(&self.fd, bytes, false)
    }

    fn end(mut self) {
        let _ = self.child.kill();
        // Even a stuck driver cannot block the other methods or the window.
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = thread::Builder::new().spawn(move || self.child.wait());
        }
    }
}

#[derive(Default)]
struct Method {
    worker: Option<Worker>,
    /// Somebody typed faster than PAM asks.
    early: Option<Zeroizing<Vec<u8>>>,
    /// Which timer counts. Never zero for one of ours.
    generation: u64,
    cooling: bool,
    unavailable: bool,
    last_failure: Option<Instant>,
    failures: u32,
}

#[derive(Default)]
struct Lock {
    methods: [Method; 5],
    enabled: u32,
    /// Chosen by somebody, and then they didn't work.
    defunct: u32,
    active: usize,
    started: bool,
    /// Whether there is a reader next to the password
    finger: Option<bool>,
    unlocked: bool,
}

enum Action {
    Select(usize),
    Start,
    Stop(Option<usize>),
    Drop,
    Answer(i32, Zeroizing<Vec<u8>>),
    Read(usize),
    Retry(usize, u64),
}

thread_local! {
    static LOCK: RefCell<Lock> = RefCell::default();
    static QUEUE: RefCell<VecDeque<Action>> = const { RefCell::new(VecDeque::new()) };
    static RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SUCCESS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn dispatch(action: Action) {
    QUEUE.with_borrow_mut(|q| q.push_back(action));
    if RUNNING.replace(true) { return; }
    while let Some(next) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        LOCK.with_borrow_mut(|lock| lock.apply(next));
    }
    RUNNING.set(false);
}

fn remembered(value: &str, enabled: u32) -> usize {
    NAMES.iter().position(|&s| s == value).filter(|i| enabled & (1 << i) != 0).unwrap_or(REGULAR)
}

pub fn setup(config: &Config) -> Result<(u32, i32)> {
    let here = env::current_exe()?;
    let program = ["lock-worker", "saphirre-lock-worker"].iter().find_map(|name| File::open(here.with_file_name(name)).ok());
    let _ = PROGRAM.set(program.context("no worker")?);
    let mut enabled = 1;
    for (i, key) in NAMES.iter().enumerate().skip(1) {
        if config.get("Authenticators", key, false) { enabled |= 1 << i; }
    }
    let name = Config::state("kscreenlockerrc").text("Greeter", "Authenticator").unwrap_or_default();
    let active = remembered(&name, enabled);
    LOCK.set(Lock { enabled, active, ..Lock::default() });
    Ok((enabled, active as i32))
}

pub fn remember() {
    let active = LOCK.with_borrow(|lock| lock.active);
    let mut state = Config::state("kscreenlockerrc");
    state.set("Greeter", "Authenticator", &NAMES[active].to_string());
    // A locked settings file or full disk must never hold up the unlock.
    let (sent, saved) = std::sync::mpsc::channel();
    let _ = thread::Builder::new().spawn(move || { let _ = sent.send(state.save()); });
    let _ = saved.recv_timeout(Duration::from_millis(80));
}

pub fn select(kind: i32) { dispatch(Action::Select(kind as usize)); }
pub fn start() { dispatch(Action::Start); }
/// Only this one, or all with a negative number
pub fn stop(kind: i32) { dispatch(Action::Stop(usize::try_from(kind).ok())); }
/// Only an answer that PAM is still thinking about. Without one, nothing changes, as with KDE's.
pub fn drop_answer() { dispatch(Action::Drop); }
pub fn received(kind: i32) { dispatch(Action::Read(kind as usize)); }
pub fn expired(kind: i32, generation: u64) { dispatch(Action::Retry(kind as usize, generation)); }
pub fn unlocked() -> bool { SUCCESS.get() }

pub fn answer(kind: i32, bytes: &[u8]) {
    // Nobody has such a password, and PAM's texts end at the first zero.
    if bytes.len() >= LIMIT || bytes.contains(&0) || std::str::from_utf8(bytes).is_err() { return; }
    let mut answer = Zeroizing::new(Vec::with_capacity(bytes.len() + 1));
    answer.push(b'a');
    answer.extend_from_slice(bytes);
    dispatch(Action::Answer(kind, answer));
}

fn notify(kind: usize, change: Change, value: u32) {
    qt::changed(kind as i32, change, value, &QString::default());
}

impl Lock {
    fn apply(&mut self, action: Action) {
        if self.unlocked {
            if matches!(action, Action::Stop(None)) { self.state(false); }
            return;
        }
        match action {
            Action::Select(i) if i < NAMES.len() && self.enabled & !self.defunct & (1 << i) != 0 => {
                for old in [self.active, i] {
                    self.cancel(old);
                    let generation = self.methods[old].generation + 1;
                    self.methods[old] = Method { generation, last_failure: Some(Instant::now()), ..Method::default() };
                }
                if i != FINGER && self.finger.is_none() { qt::retry(FINGER as i32, 0, 2000); }
                let is_new = self.active != i;
                self.active = i;
                self.started = true;
                notify(i, Change::Chosen, 0);
                // The first time, PAM and the reader wait until the theme shows itself to somebody.
                if is_new { self.start(); }
            }
            Action::Start => self.start(),
            Action::Stop(Some(i)) if i < NAMES.len() => self.cancel(i),
            Action::Stop(None) => {
                self.cancel(self.active);
                self.cancel(FINGER);
                self.state(false);
            }
            Action::Drop => {
                let m = &self.methods[self.active];
                if m.early.is_some() || m.worker.as_ref().is_some_and(|w| w.answered && !w.waiting) {
                    self.cancel(self.active);
                    self.state(false);
                }
            }
            Action::Answer(kind, answer) if kind == self.active as i32 => {
                let i = self.active;
                let m = &mut self.methods[i];
                match &mut m.worker {
                    Some(worker) if worker.waiting => {
                        if worker.respond(&answer).is_err() { self.failure(i, false, true); }
                    }
                    Some(worker) if worker.answered => (),
                    _ => {
                        m.early = Some(answer);
                        self.launch(i);
                    }
                }
            }
            Action::Read(i) => self.receive(i),
            // The reader hasn't said that it isn't there.
            Action::Retry(_, 0) if self.finger.is_none() => {
                self.finger = Some(true);
                notify(FINGER, Change::Types, 1);
            }
            Action::Retry(i, generation) if self.methods[i].generation == generation => {
                self.methods[i].cooling = false;
                if self.started { self.launch(i); }
            }
            _ => (),
        }
    }

    fn state(&mut self, active: bool) {
        if self.started != active {
            self.started = active;
            notify(self.active, Change::State, u32::from(active));
        }
    }

    /// The chosen one and the fingerprint reader. Others would turn on a camera or let a key blink.
    fn start(&mut self) {
        self.launch(self.active);
        self.launch(FINGER);
        self.state(true);
    }

    fn launch(&mut self, i: usize) {
        let m = &mut self.methods[i];
        if m.worker.is_some() || m.unavailable || m.cooling { return; }
        match Worker::new(i) {
            Ok(worker) => {
                qt::watch(i as i32, worker.fd.as_raw_fd());
                m.worker = Some(worker);
                notify(i, Change::Ready, 1);
                notify(i, Change::Busy, 1);
            }
            Err(e) => {
                eprintln!("{}: {e}", SERVICES[i]);
                self.failure(i, false, true);
            }
        }
    }

    fn finish(&mut self, i: usize) {
        if let Some(worker) = self.methods[i].worker.take() {
            qt::watch(i as i32, -1);
            worker.end();
            notify(i, Change::Busy, 0);
        }
    }

    fn cancel(&mut self, i: usize) {
        self.finish(i);
        self.methods[i].early = None;
        notify(i, Change::Clear, 0);
    }

    fn receive(&mut self, i: usize) {
        let m = &mut self.methods[i];
        let Some(worker) = &mut m.worker else { return };
        let data = match read(&worker.fd, false) {
            Err(e) if e.downcast_ref() == Some(&Errno::AGAIN) => return,
            data => data.ok(),
        };
        let message = data.as_ref().and_then(|bytes| Message::parse(bytes));
        match message {
            // Also without a question: some people have no password, and administrators have other ways.
            Some(Message::Success) => {
                self.unlocked = true;
                SUCCESS.set(true);
                for j in 0..NAMES.len() { self.finish(j); }
                notify(i, Change::Success, 0);
            }
            Some(Message::Question(text) | Message::Secret(text)) => {
                worker.waiting = true;
                if let Some(bytes) = m.early.take() {
                    // The theme would take the question for the next one, and think that PAM waits for somebody.
                    if worker.respond(&bytes).is_ok() { notify(i, Change::Answered, 0); } else { self.failure(i, false, true); }
                    return;
                }
                notify(i, Change::Busy, 0);
                let what = if matches!(message, Some(Message::Secret(_))) { Change::Secret } else { Change::Question };
                qt::changed(i as i32, what, 0, &QString::from(text));
            }
            Some(Message::Info(text)) => qt::changed(i as i32, Change::Info, 0, &QString::from(text)),
            Some(Message::Error(text)) => qt::changed(i as i32, Change::Error, 0, &QString::from(text)),
            Some(Message::Delay(usec)) => notify(i, Change::Delay, usec),
            Some(Message::Unavailable) => self.failure(i, true, false),
            Some(Message::Failed) => self.failure(i, false, false),
            _ => self.failure(i, false, true),
        }
    }

    fn failure(&mut self, i: usize, absent: bool, broken: bool) {
        let answered = self.methods[i].worker.as_ref().is_some_and(|w| w.answered);
        self.finish(i);
        let m = &mut self.methods[i];
        // Whoever has heard that it failed may be gone when PAM asks the next time.
        m.early = None;
        let now = Instant::now();
        m.failures = if m.last_failure.is_some_and(|t| now.duration_since(t) < Duration::from_secs(2)) { m.failures + 1 } else { 0 };
        m.last_failure = Some(now);
        // With KDE's, the password can end like this, too, and then nobody gets in any more.
        if i != REGULAR && (absent || m.failures > 3) {
            m.unavailable = true;
            if i == self.active { self.defunct |= 1 << i; } else { self.finger = Some(false); }
            notify(i, Change::Absent, 0);
            notify(FINGER, Change::Types, u32::from(self.finger == Some(true)));
            // Not every theme lets people choose.
            if i == self.active { select(REGULAR as i32); }
            if absent { return; }
        }
        // A module can return just an error, without asking anything. Don't spin in onFailed.
        if broken || !answered {
            m.cooling = true;
            m.generation += 1;
            qt::retry(i as i32, m.generation, 1000);
        }
        if i == self.active { self.state(false); }
        notify(i, Change::Failed, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_working_method() {
        for (key, expected) in [("", 0), ("Regular", 0), ("Fingerprint", 1), ("Face", 0), ("NoSuchAuthenticator", 0)] {
            assert_eq!(remembered(key, 3), expected);
        }
        assert_eq!(remembered("Smartcard", 5), 2);
    }
}
