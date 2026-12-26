// SPDX-FileCopyrightText: 2013-2014 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2014 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2015 Pinak Ahuja <pinak.ahuja@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What there is to do, and what comes next. Places and names come first, so that everybody finds new files at once. What
//! is inside of them is read when there's nothing else, and not on battery.
use crate::folders::Folders;
use crate::queue::{Event, Kind, Move, Queue};
use async_channel::{Receiver, Sender};
use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// If something fails, like on a full disk, it doesn't help to try again at once.
const PAUSE: Duration = Duration::from_mins(5);

/// KDE's numbers, for System Settings and `balooctl6`
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(i32)]
pub enum State {
    Idle = 0,
    Suspended = 1,
    First = 2,
    New = 3,
    Changed = 4,
    Properties = 5,
    Reading = 6,
    Checking = 7,
    Cleaning = 8,
    OnBattery = 9,
    Starting = 11,
}

#[derive(Debug, PartialEq)]
pub enum Job {
    Moves(Vec<Move>),
    Files(Kind, BTreeSet<String>),
    Clean,
    /// Also says whether every file has to be read again.
    Check(bool),
    Read,
    /// Until something happens, or it's this time
    Wait(Option<Instant>),
}

/// How long the rest takes. The last five rounds count, as KDE has them.
#[derive(Default)]
pub struct Guess {
    times: [f32; 5],
    at: usize,
    is_ready: bool,
    pub left: usize,
}

impl Guess {
    pub fn add(&mut self, time: Duration, count: usize) {
        self.times[self.at] = time.as_millis() as f32 / count.max(1) as f32;
        self.at = (self.at + 1) % self.times.len();
        self.is_ready |= self.at == 0;
    }

    /// In thousandths of a second, and 0 if nobody knows
    pub fn time(&self) -> u32 {
        if !self.is_ready {
            return 0;
        }
        let weights = (1..=self.times.len()).map(|i| (i as f32).sqrt());
        let sum: f32 = weights.clone().enumerate().map(|(i, w)| w * self.times[(self.at + i) % self.times.len()]).sum();
        (sum / weights.sum::<f32>() * self.left as f32) as u32
    }
}

#[expect(clippy::struct_excessive_bools, reason = "each is a wish or a fact of its own")]
pub struct Now {
    pub state: State,
    pub folders: Arc<Folders>,
    queue: Queue,
    /// Somebody wants us to do nothing.
    pub is_suspended: bool,
    /// Right after the login, others need the disk more.
    pub is_starting: bool,
    /// The folders are watched. Whatever happens from now on, we hear of it.
    pub is_watching: bool,
    pub on_battery: bool,
    /// Nobody has touched anything for a while.
    pub is_alone: bool,
    /// There was no index until now.
    pub is_first: bool,
    has_to_clean: bool,
    has_to_check: bool,
    has_to_read_all: bool,
    /// There may be files that nobody has read.
    has_unread: bool,
    pause: Option<Instant>,
    pub guess: Guess,
    /// The one that is being read
    pub file: String,
    /// Who wants to hear about each of the files
    pub listeners: HashSet<String>,
}

pub struct Desk {
    now: Mutex<Now>,
    bell: Sender<()>,
    news: Receiver<()>,
}

impl Desk {
    pub fn new(folders: Arc<Folders>) -> Self {
        let (bell, news) = async_channel::bounded(1);
        let now = Now {
            state: State::Starting,
            folders,
            queue: Queue::default(),
            is_suspended: false,
            is_starting: true,
            is_watching: false,
            on_battery: true,
            is_alone: false,
            is_first: false,
            has_to_clean: true,
            has_to_check: true,
            has_to_read_all: false,
            has_unread: true,
            pause: None,
            guess: Guess::default(),
            file: String::new(),
            listeners: HashSet::new(),
        };
        Self { now: Mutex::new(now), bell, news }
    }

    pub fn look(&self) -> MutexGuard<'_, Now> { self.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner) }

    /// Changes something, and has somebody look what is to be done now.
    pub fn set(&self, change: impl FnOnce(&mut Now)) {
        change(&mut self.look());
        _ = self.bell.try_send(());
    }

    pub fn hear(&self, events: Vec<Event>) { self.set(|now| now.queue.add(events, Instant::now())); }

    /// Until something has changed
    pub async fn wait(&self) { _ = self.news.recv().await; }
}

impl Now {
    /// The user has changed the settings.
    pub fn change(&mut self, folders: Arc<Folders>) {
        self.has_to_read_all |= self.folders.only_names() && !folders.only_names();
        self.queue.keep(|path| folders.wants(path));
        self.folders = folders;
        self.has_to_clean = true;
        self.has_to_check = true;
    }

    pub fn clean(&mut self) { self.has_to_clean = true; }

    pub fn check(&mut self) { self.has_to_check = true; }

    /// Files that came from somewhere, without anybody hearing about what is in them
    pub fn add(&mut self, files: BTreeSet<String>) { self.queue.add_new(files); }

    /// Something didn't work, so nobody knows what is in the index now.
    pub fn failed(&mut self) {
        self.pause = Some(Instant::now() + PAUSE);
        self.has_to_check = true;
    }

    pub fn nothing_to_read(&mut self) { self.has_unread = false; }

    /// What to do now, and what others see of that
    pub fn next(&mut self, time: Instant) -> (State, Job) {
        self.queue.tick(time);
        if let Some(until) = self.pause {
            if until > time {
                return (self.state, Job::Wait(Some(until)));
            }
            self.pause = None;
        }
        let later = Job::Wait(self.queue.next());
        // What is gone shouldn't be found, whatever else is going on.
        if self.queue.has_moves() {
            return (self.state, Job::Moves(self.queue.take_moves()));
        }
        if self.is_suspended {
            return (State::Suspended, later);
        }
        let is_ready = self.is_watching && !self.is_starting;
        if self.is_first {
            if !is_ready {
                return (self.state, later);
            }
            // The look at everything is the same.
            (self.is_first, self.has_to_check, self.has_to_clean, self.has_unread) = (false, false, false, true);
            self.queue = Queue::default();
            return (State::First, Job::Check(false));
        }
        if let Some((kind, files)) = self.queue.take_files() {
            self.has_unread = true;
            let state = match kind {
                Kind::New => State::New,
                Kind::Changed => State::Changed,
                Kind::Properties => State::Properties,
            };
            return (state, Job::Files(kind, files));
        }
        if self.is_starting {
            return (State::Starting, later);
        }
        if self.on_battery {
            return (State::OnBattery, later);
        }
        if self.has_to_clean {
            self.has_to_clean = false;
            return (State::Cleaning, Job::Clean);
        }
        if self.has_unread {
            return (State::Reading, Job::Read);
        }
        if self.has_to_check {
            if !self.is_watching {
                return (self.state, later);
            }
            (self.has_to_check, self.has_unread) = (false, true);
            return (State::Checking, Job::Check(std::mem::take(&mut self.has_to_read_all)));
        }
        (State::Idle, later)
    }
}
