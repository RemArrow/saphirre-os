// SPDX-FileCopyrightText: 2010 Sebastian Trueg <trueg@kde.org>
// SPDX-FileCopyrightText: 2013-2014 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keeps an index of the user's files, so that the launcher, Dolphin and others find them at once. In place of KDE's
//! baloo_file, with the same index: its programs read it by themselves.
mod bus;
mod codec;
mod desk;
mod disk;
mod extractor;
mod filters;
mod find;
mod folders;
mod index;
mod jobs;
mod launcher;
mod letters;
mod properties;
mod query;
mod queue;
mod reader;
mod store;
mod thai;
mod tools;
mod watch;
mod words;

use anyhow::{Context, Result, bail, ensure};
use async_io::Timer;
use async_signal::{Signal, Signals};
use blocking::unblock;
use desk::{Desk, Job, State};
use folders::{Folders, Settings};
use futures_lite::{StreamExt, future};
use jobs::Jobs;
use reader::{End, Event, Reader};
use saphirre_kde::idle::Idle;
use saphirre_kde::{mounts, service};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};
use store::{Problem, Store};
use watch::{News, Watch};
use zbus::object_server::SignalEmitter;
use zbus::{Connection, MatchRule, message::Type};

/// So many files are read until they are in the index. KDE has it in the settings, but nowhere to change it.
const BATCH: usize = 40;
/// At the login, everybody else needs the disk.
const START: Duration = Duration::from_secs(5);
/// When nobody has touched anything for so long, we don't have to be careful any more.
const ALONE: Duration = Duration::from_mins(1);
/// The compositor may come later than we do.
const AGAIN: Duration = Duration::from_secs(30);

const GONE: &str = "the bus is gone";

const POWER: service::Place = ["org.freedesktop.PowerManagement", "/org/freedesktop/PowerManagement", "org.freedesktop.PowerManagement"];

/// Where the index is. KDE's programs look at the variable.
fn data() -> Result<PathBuf> {
    let set = std::env::var_os("BALOO_DB_PATH").filter(|p| !p.is_empty());
    set.map_or_else(|| Ok(saphirre_kde::mime::data_folders().into_iter().next().context("no folder for data")?.join("baloo")), |p| Ok(p.into()))
}

/// Somebody who reads files, and with which files to go on after a failure
#[derive(Default)]
struct Reading {
    reader: Option<Reader>,
    /// How many at once, if that isn't as usual
    count: Option<usize>,
    /// This one was there when the reader crashed.
    suspect: Option<index::Id>,
}

impl Reading {
    /// Reads the next ones. Says whether there were any.
    async fn round(&mut self, bus: &Connection, desk: &Desk, jobs: &Arc<Jobs>) -> Result<bool> {
        let count = self.count.unwrap_or(BATCH);
        let all = jobs.clone();
        let (mut files, left) = unblock(move || all.unread(count)).await?;
        if let Some(one) = self.suspect.take() {
            files = vec![one];
        }
        if files.is_empty() {
            return Ok(false);
        }
        let is_fast = desk.look().is_alone;
        let reader = match &mut self.reader {
            Some(reader) => reader,
            none => none.insert(Reader::start(is_fast, None)?),
        };
        reader.set_fast(is_fast);
        desk.look().guess.left = left;
        let (tell, news) = async_channel::unbounded();
        let (start, mut new, mut count) = (Instant::now(), Vec::new(), 0);
        let read = async {
            // The other half ends when nobody can tell it anything any more.
            let tell = tell;
            let end = reader.read(&files, |event| {
                let mut now = desk.look();
                match &event {
                    Event::Started(path) => now.file.clone_from(path),
                    Event::Finished { path, is_new, .. } => {
                        now.file.clear();
                        count += 1;
                        now.guess.left = left.saturating_sub(count);
                        if *is_new {
                            new.push(path.clone());
                        }
                    }
                }
                if !now.listeners.is_empty() {
                    _ = tell.try_send(event);
                }
            }).await;
            Ok::<_, anyhow::Error>(end)
        };
        let pass = async {
            let emitter = SignalEmitter::new(bus, bus::INDEXER)?;
            while let Ok(event) = news.recv().await {
                match event {
                    Event::Started(path) => bus::Indexer::started(&emitter, &path).await?,
                    Event::Finished { path, is_new, result } => bus::Indexer::finished_one(&emitter, &path, is_new.into(), result).await?,
                }
            }
            Ok(())
        };
        let (end, ()) = future::try_zip(read, pass).await?;
        desk.look().file.clear();
        if end.as_ref().is_ok_and(|e| *e == End::Done) {
            self.count = None;
            let time = start.elapsed();
            desk.look().guess.add(time, files.len());
            if !new.is_empty() {
                bus.emit_signal(None::<&str>, "/files", "org.kde", "changed", &(new,)).await?;
            }
            bus::Indexer::round(&SignalEmitter::new(bus, bus::INDEXER)?, time.as_millis().try_into().unwrap_or(u32::MAX), files.len() as u32).await?;
            return Ok(true);
        }
        self.reader = None;
        match end? {
            End::Unable(code) => bail!("the reader can't do its work ({code})"),
            _ if files.len() == 1 => {
                let (all, one) = (jobs.clone(), files[0]);
                unblock(move || all.give_up(one)).await?;
                self.count = None;
            }
            End::Crashed(Some(path)) => {
                // Next time only this one, to see whether it was that.
                let all = jobs.clone();
                self.suspect = unblock(move || all.find(&path)).await?.filter(|id| files.contains(id));
                self.count = self.suspect.is_none().then_some(files.len() / 2);
            }
            _ => self.count = Some(files.len() / 2),
        }
        Ok(true)
    }
}

/// One thing after the other
async fn work(bus: &Connection, desk: &Desk, jobs: Arc<Jobs>) -> Result<()> {
    let mut reading = Reading::default();
    bus::state(bus, State::Starting).await;
    loop {
        let (state, job, folders, is_new) = {
            let mut now = desk.look();
            let (state, job) = now.next(Instant::now());
            // Whether there is something to read, only the index knows.
            let is_new = now.state != state && job != Job::Read;
            if is_new {
                now.state = state;
            }
            (state, job, now.folders.clone(), is_new)
        };
        if is_new {
            bus::state(bus, state).await;
        }
        if !matches!(job, Job::Read | Job::Moves(_) | Job::Files(..)) {
            // It reads the settings only once, and takes some memory.
            reading.reader = None;
        }
        let all = jobs.clone();
        let result = match job {
            Job::Wait(None) => {
                desk.wait().await;
                Ok(())
            }
            Job::Wait(Some(until)) => {
                future::or(desk.wait(), async { _ = Timer::at(until).await }).await;
                Ok(())
            }
            Job::Moves(moves) => unblock(move || all.moves(&folders, &moves)).await.map(|new| desk.look().add(new)),
            Job::Files(kind, files) => unblock(move || all.files(&folders, &files, kind)).await,
            Job::Clean => unblock(move || all.clean(&folders)).await,
            Job::Check(everything) => unblock(move || all.check(&folders, everything)).await,
            Job::Read => {
                if desk.look().state != State::Reading && jobs.has_unread()? {
                    desk.look().state = State::Reading;
                    bus::state(bus, State::Reading).await;
                }
                reading.round(bus, desk, &jobs).await.map(|is_more| if !is_more { desk.look().nothing_to_read() })
            }
        };
        if let Err(e) = result {
            if e.downcast_ref::<Problem>().is_some_and(Problem::is_broken) {
                store::remove(&data()?)?;
                bail!("The index is broken ({e}). The next start makes a new one.");
            }
            eprintln!("{e:#}. We'll try again in a few minutes.");
            reading = Reading::default();
            desk.look().failed();
        }
    }
}

/// Whether the computer runs on battery
async fn power(bus: &Connection, desk: &Desk) -> Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).interface(POWER[2])?.member("PowerSaveStatusChanged")?.path(POWER[1])?.build();
    let mut news = service::listen(bus, rule).await?;
    let mut owners = service::owners(bus, &[(0, POWER[0])]).await?;
    loop {
        let now = service::ask(bus, POWER, "GetPowerSaveStatus", &()).await.and_then(|m| m.body().deserialize::<bool>());
        // A computer without anybody who knows has no battery.
        desk.set(|desk| desk.on_battery = now.unwrap_or(false));
        let news = async {
            loop {
                let message = news.next().await.context(GONE)?;
                if let Ok(is_on) = message.and_then(|m| m.body().deserialize::<bool>()) {
                    desk.set(|desk| desk.on_battery = is_on);
                }
            }
        };
        // Whoever knows may come later than we do. Then we ask again.
        let another = async { owners.next().await.map(drop).context(GONE) };
        future::or(another, news).await?;
    }
}

/// Whether somebody is at the computer
async fn people(desk: &Desk) -> Result<()> {
    loop {
        let all = async {
            let mut idle = Idle::new(ALONE).await?;
            loop {
                let is_alone = idle.next().await?;
                desk.look().is_alone = is_alone;
            }
        };
        let _: Result<()> = all.await;
        desk.look().is_alone = false;
        Timer::after(AGAIN).await;
    }
}

async fn hear(news: async_channel::Receiver<News>, desk: &Desk) -> Result<()> {
    while let Ok(news) = news.recv().await {
        match news {
            News::Events(events) => desk.hear(events),
            News::Ready => desk.set(|now| now.is_watching = true),
            News::Lost => {
                eprintln!("More has changed than the kernel could tell us. We look at everything again.");
                desk.set(|now| now.check());
            }
        }
    }
    // Then only the next start finds what has changed, but that's no reason to stop.
    desk.set(|now| now.is_watching = true);
    future::pending().await
}

/// Opens the index, or begins a new one. Also says whether it's new.
fn open(is_current: bool) -> Result<(Store, bool)> {
    let folder = data()?;
    if !is_current {
        store::remove(&folder)?;
    }
    let index = store::open_or_new(&folder)?;
    if !is_current {
        Settings::is_new()?;
    }
    Ok(index)
}

async fn run(bus: &Connection, settings: Settings) -> Result<()> {
    let mut lost = service::owners(bus, &[(0, bus::NAME)]).await?;
    let mut gone = service::owners(bus, &[(2, "")]).await?;
    let mut signals = Signals::new([Signal::Term, Signal::Int, Signal::Hup])?;
    let ((tell, news), (end, over)) = (async_channel::unbounded(), async_channel::bounded(1));
    let is_current = settings.is_current;
    let folders = Arc::new(unblock(move || Folders::new(settings, &mounts::read())).await);
    let watch = Watch::start(folders.clone(), tell).inspect_err(|e| eprintln!("Nobody tells us what changes: {e:#}")).ok();
    let desk = Arc::new(Desk::new(folders));
    let all = bus.object_server();
    all.at("/", bus::Main { desk: desk.clone(), watch, over: end }).await?;
    all.at(bus::SCHEDULER, bus::Scheduler(desk.clone())).await?;
    all.at(bus::INDEXER, bus::Indexer(desk.clone())).await?;
    // Only one of us may write into the index.
    ensure!(service::register(bus, bus::NAME).await?, "somebody else is {} already", bus::NAME);
    let (store, is_first) = unblock(move || open(is_current)).await?;
    desk.look().is_first = is_first;

    let start = async {
        Timer::after(START).await;
        desk.set(|now| now.is_starting = false);
        future::pending().await
    };
    let leave = async {
        while let Some(change) = gone.next().await {
            if let Ok(change) = change.args() {
                desk.look().listeners.remove(change.name().as_str());
            }
        }
        bail!(GONE)
    };
    let another = async {
        while let Some(change) = lost.next().await {
            if change.args().is_ok_and(|a| a.new_owner().as_ref() != bus.unique_name().map(|n| &**n)) {
                bail!("somebody else is {} now", bus::NAME);
            }
        }
        bail!(GONE)
    };
    let over = async {
        future::or(async { _ = signals.next().await }, async { _ = over.recv().await }).await;
        Ok(())
    };
    let work = work(bus, &desk, Arc::new(Jobs::new(store)));
    let hear = future::or(hear(news, &desk), future::or(power(bus, &desk), people(&desk)));
    let bus = future::or(leave, another);
    future::or(over, future::or(bus, future::or(hear, future::or(start, work)))).await
}

fn main() -> Result<ExitCode> {
    if let Some(code) = std::env::args_os().next().and_then(|name| tools::run(&name)) {
        return Ok(code);
    }
    let mut words = std::env::args().skip(1);
    match words.next().as_deref() {
        Some("launcher") => {
            service::run(launcher::run())?;
            return Ok(ExitCode::SUCCESS);
        }
        Some("extractor") => return Ok(extractor::run(words.next().as_deref())),
        _ => {}
    }
    let settings = Settings::load();
    if !settings.is_on {
        println!("Searching for files is switched off.");
        return Ok(ExitCode::SUCCESS);
    }
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, run(&bus, settings)).await
    })?;
    Ok(ExitCode::SUCCESS)
}
