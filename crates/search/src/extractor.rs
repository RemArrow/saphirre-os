// SPDX-FileCopyrightText: 2014-2015 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2025 Stefan Brüns <stefan.bruens@rwth-aachen.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Looks into files, so that people find them by what is in them. In place of KDE's baloo_file_extractor, with the same
//! orders and answers. A file can come from anybody, and it can be made to take over whoever reads it. So there are three
//! of us, and the one that may write into the index never looks into a file:
//!
//! - This one hears what the indexer wants, opens the files and hands them on, looks at each answer, and writes it down.
//! - `inside` reads most kinds of documents. It has given up everything but the files that it gets, already open.
//! - KDE's program reads what needs a large library, like PDF, music and photos, in a cell of its own: see `theirs`.
mod csv;
mod dates;
mod documents;
mod found;
mod inside;
mod pages;
mod png;
mod po;
mod postscript;
mod sandbox;
mod talk;
mod text;
mod theirs;
mod xml;
mod zip;

use crate::disk::{self, Disk, Found};
use crate::folders::{Folders, Settings};
use crate::index::{Edit, Id, Known};
use crate::store::Store;
use anyhow::{Context, Result, bail, ensure};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::fs::{Mode, OFlags, open};
use rustix::io::Errno;
use saphirre_kde::mounts;
use std::collections::VecDeque;
use std::fs;
use std::io::{Write, stdin, stdout};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitCode};
use std::time::{Duration, Instant};
use talk::{Content, Patience};
use theirs::{Round, Tools};

/// The argument that makes us the part that looks into files
const INSIDE: &str = "inside";
/// As long as somebody is at the computer, we rest before each round, after each file, and after writing.
const REST: Duration = Duration::from_millis(500);
const SHORT_REST: Duration = Duration::from_millis(10);
/// So often, what we know is written down.
const WRITE: Duration = Duration::from_secs(2);
/// The index may be busy, but not this often.
const TRIES: usize = 11;
/// Larger texts aren't written by people.
const LARGE: i64 = 10 << 20;
/// How long our reader may work on one file, and how long we wait for that on a busy computer
const WORK: Duration = Duration::from_mins(1);
const WAIT: Duration = Duration::from_mins(10);
/// No round has more files.
const MOST_FILES: usize = 1 << 20;

/// How we end, for the indexer
const NO_INDEX: u8 = 1;
const NOT_WRITTEN: u8 = 2;
const INDEX_IS_BUSY: u8 = 3;
const NO_READER: u8 = 4;

/// What we say about a file. The indexer passes that on to KDE's programs.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u8)]
enum Say {
    Started = b'S',
    Finished = b'F',
    Unwanted = b's',
    UnwantedKind = b'm',
    TooLarge = b'l',
    Gone = b'i',
    Failed = b'f',
}

fn tell(what: Say, path: &str) -> Result<()> {
    let text: Vec<u8> = path.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let mut out = stdout().lock();
    out.write_all(&[&[what as u8][..], &u32::try_from(text.len())?.to_be_bytes(), &text].concat())?;
    Ok(out.flush()?)
}

/// What the indexer wants from us
struct Orders {
    bytes: Vec<u8>,
    rounds: VecDeque<Vec<Id>>,
    /// Somebody is at the computer, so we take our time.
    is_busy: bool,
    /// Nobody will ever tell us anything any more.
    is_over: bool,
}

impl Orders {
    fn new() -> Self { Self { bytes: Vec::new(), rounds: VecDeque::new(), is_busy: true, is_over: false } }

    fn read(&mut self) -> Result<()> {
        let mut buffer = [0; 4096];
        match rustix::io::read(stdin(), &mut buffer) {
            Ok(0) => self.is_over = true,
            Ok(size) => self.bytes.extend(&buffer[..size]),
            Err(Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
        while let Some(order) = self.bytes.first() {
            let mut size = 1;
            match order {
                b'F' => self.is_busy = false,
                b'S' => self.is_busy = true,
                b'B' => {
                    let Some(count) = self.bytes.get(1..5).and_then(|b| b.first_chunk()) else { break };
                    let count = u32::from_be_bytes(*count) as usize;
                    ensure!(count <= MOST_FILES, "{count} files at once");
                    size = 5 + count * 8;
                    let Some(files) = self.bytes.get(5..size) else { break };
                    self.rounds.push_back(files.as_chunks().0.iter().map(|id| Id::from_be_bytes(*id)).collect());
                }
                _ => {}
            }
            self.bytes.drain(..size);
        }
        Ok(())
    }

    /// Hears what there is for so long, or until there is something to read in `other`. Says whether there is.
    fn hear(&mut self, other: Option<BorrowedFd<'_>>, time: Option<Duration>) -> Result<bool> {
        let time = time.map(Timespec::try_from).transpose()?;
        let input = stdin();
        let mut lines = vec![PollFd::from_borrowed_fd(input.as_fd(), if self.is_over { PollFlags::empty() } else { PollFlags::IN })];
        lines.extend(other.map(|o| PollFd::from_borrowed_fd(o, PollFlags::IN)));
        match poll(&mut lines, time.as_ref()) {
            Ok(_) => {}
            Err(Errno::INTR) => return Ok(false),
            Err(e) => return Err(e.into()),
        }
        let is_ready = lines.get(1).is_some_and(|l| !l.revents().is_empty());
        if !lines[0].revents().is_empty() && !self.is_over {
            self.read()?;
        }
        Ok(is_ready)
    }

    /// Does nothing else for so long.
    fn rest(&mut self, time: Duration) -> Result<()> {
        let end = Instant::now() + time;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            self.hear(None, Some(left))?;
            if left.is_zero() || self.is_over {
                return Ok(());
            }
        }
    }
}

/// How far we are with a file
#[derive(Default)]
enum State {
    #[default]
    Waiting,
    /// For KDE's program. Those files come last, all together.
    Theirs,
    /// It doesn't belong into the index any more.
    Gone,
    /// It stays the way it is.
    Unread,
    Read(Content),
    Failed,
    Written,
}

struct Entry {
    id: Id,
    path: String,
    /// KDE's program needs others for it.
    needs_tools: bool,
    state: State,
    /// What the indexer has heard already. It doesn't have to hear it twice, when somebody else begins anew.
    is_started: bool,
    is_finished: bool,
}

impl Entry {
    fn new(id: Id, path: Vec<u8>) -> Self {
        // A name that isn't text is nowhere on the disk.
        let path = String::from_utf8(path).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into());
        Self { id, path, needs_tools: false, state: State::Waiting, is_started: false, is_finished: false }
    }

    fn start(&mut self) -> Result<()> { if std::mem::replace(&mut self.is_started, true) { Ok(()) } else { tell(Say::Started, &self.path) } }

    fn finish(&mut self, what: Say) -> Result<()> { if std::mem::replace(&mut self.is_finished, true) { Ok(()) } else { tell(what, &self.path) } }

    fn end(&mut self, what: Say, state: State) -> Result<()> {
        self.state = state;
        self.finish(what)
    }

    /// Nobody gets through with it. It won't come again until it changes.
    fn fail(&mut self) -> Result<()> { self.end(Say::Failed, State::Failed) }
}

/// The part of us that looks into files
struct Inside {
    child: Child,
    line: UnixStream,
}

impl Drop for Inside {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
    }
}

impl Inside {
    fn start(is_first: bool) -> Result<Self> {
        let (line, there) = UnixStream::pair()?;
        let mut command = Command::new("/proc/self/exe");
        command.args(["extractor", INSIDE]).stdin(OwnedFd::from(there)).stdout(std::io::stderr());
        // SAFETY: Two calls to the kernel, nothing else
        unsafe { command.pre_exec(sandbox::belong) };
        let inside = Self { child: command.spawn().context("no reader")?, line };
        // It has the other end of the line, too, and we wouldn't notice when the reader is gone.
        drop(command);
        let (_, walls, _) = talk::receive(&inside.line, Some(&inside.patience(WORK, WAIT)))?.context("the reader doesn't start")?;
        if is_first && let Some(complaint) = sandbox::Walls::from(&walls[..]).complaint() {
            eprintln!("{complaint}");
        }
        Ok(inside)
    }

    fn patience(&self, work: Duration, wait: Duration) -> Patience { Patience::new(self.child.id(), work, wait) }

    fn ask(&self, what: u8, about: &[u8], file: Option<BorrowedFd<'_>>) -> Result<(u8, Vec<u8>)> {
        let patience = self.patience(WORK, WAIT);
        talk::send(&self.line, what, about, file)?;
        let (what, bytes, _) = talk::receive(&self.line, Some(&patience))?.context("it's gone")?;
        Ok((what, bytes))
    }
}

/// The name of a kind of file, if it really is one
fn kind_of(bytes: Vec<u8>) -> Result<String> {
    let kind = String::from_utf8(bytes)?;
    let is_good = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b));
    ensure!(kind.len() < 256 && kind.split_once('/').is_some_and(|(group, name)| is_good(group) && is_good(name)), "{kind:?} isn't a kind of file");
    Ok(kind)
}

/// Programs read this without asking whether it's right, so it has to be: an object, and one of its values is the kind.
fn check_about(about: &[u8], kind: Option<&str>) -> Result<()> {
    let all: serde_json::Value = serde_json::from_slice(about)?;
    let known = all.as_object().and_then(|all| all.get("M")?.as_str()).context("no kind")?;
    ensure!(kind.is_none_or(|k| k == known), "it's {known} now");
    kind_of(known.as_bytes().to_vec()).map(drop)
}

/// Why we have to end
#[derive(Debug)]
struct Quit(u8);

impl std::fmt::Display for Quit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "code {}", self.0) }
}

impl std::error::Error for Quit {}

struct Extractor {
    orders: Orders,
    store: Option<Store>,
    folders: Folders,
    disk: Disk,
    inside: Option<Inside>,
    /// How many readers there were
    readers: usize,
    /// How often the index was busy, one time after the other
    busy: usize,
    /// Whether the system has just the readers of KDE that we know. Others may know more about any kind of file.
    is_usual: bool,
}

impl Extractor {
    fn store(&self) -> Result<&Store> { self.store.as_ref().context("no index") }

    /// Does something with the index, which may be busy. Nothing if nobody wants it any more.
    fn patiently<T>(&mut self, code: u8, work: impl Fn(&Store) -> Result<T>) -> Result<Option<T>> {
        loop {
            match work(self.store()?) {
                Ok(done) => {
                    self.busy = 0;
                    return Ok(Some(done));
                }
                Err(e) if self.busy >= TRIES => {
                    eprintln!("The index is always busy: {e:#}");
                    bail!(Quit(code));
                }
                Err(_) => self.busy += 1,
            }
            self.orders.rest(REST)?;
            if self.orders.is_over {
                return Ok(None);
            }
        }
    }

    /// Writes down what we know by now.
    fn write(&mut self, entries: &mut [Entry]) -> Result<()> {
        // Somebody else may be writing. This waits until he's done.
        let store = self.store()?;
        let mut edit = Edit::new(store.change().map_err(|e| {
            eprintln!("Nobody can write into the index: {e:#}");
            Quit(INDEX_IS_BUSY)
        })?);
        let mut work = || {
            for entry in entries.iter_mut().filter(|e| !matches!(e.state, State::Waiting | State::Theirs | State::Written)) {
                let id = entry.id;
                match std::mem::replace(&mut entry.state, State::Written) {
                    State::Gone => edit.remove(id)?,
                    State::Unread => edit.skip(id)?,
                    // While we were reading, it may have changed again, or gone somewhere else.
                    State::Failed if edit.is_unread(id)? => edit.give_up(id)?,
                    State::Read(content) if edit.is_unread(id)? && edit.path(id)?.is_some_and(|p| p == entry.path.as_bytes()) => edit.set_content(id, &content.words, &content.about)?,
                    _ => {}
                }
            }
            Ok(())
        };
        let done: Result<()> = work();
        done.and_then(|()| edit.commit()).map_err(|e| {
            eprintln!("Nothing is written into the index: {e:#}");
            Quit(NOT_WRITTEN).into()
        })
    }

    fn inside(&mut self) -> Result<&Inside> {
        if self.inside.is_none() {
            self.inside = Some(Inside::start(self.readers == 0).map_err(|e| {
                eprintln!("{e:#}");
                Quit(NO_READER)
            })?);
            self.readers += 1;
        }
        self.inside.as_ref().context("no reader")
    }

    /// Asks our reader. Nothing if this question was the end of it.
    fn ask(&mut self, what: u8, about: &[u8], file: Option<BorrowedFd<'_>>, name: &str) -> Result<Option<(u8, Vec<u8>)>> {
        let answer = self.inside()?.ask(what, about, file);
        Ok(answer.inspect_err(|e| {
            eprintln!("Nobody gets through with reading {name}: {e:#}");
            self.inside = None;
        }).ok())
    }

    /// Looks into a file, or finds out that somebody else has to. Says whether that was any work.
    fn look(&mut self, entry: &mut Entry) -> Result<bool> {
        let path = entry.path.clone();
        if path.is_empty() {
            entry.state = State::Gone;
            return Ok(false);
        }
        if fs::metadata(&path).is_err() {
            return entry.end(Say::Gone, State::Gone).map(|()| false);
        }
        if !self.folders.wants(&path) {
            return entry.end(Say::Unwanted, State::Gone).map(|()| false);
        }
        let there = self.disk.look(path.as_bytes());
        let is_file = there.as_ref().is_some_and(|(_, stat)| disk::is_file(stat));
        // It's not our business when somebody has read it last. Only the owner can ask for that.
        let how = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
        let file = is_file.then(|| open(&*path, how | OFlags::NOATIME, Mode::empty()).or_else(|_| open(&*path, how, Mode::empty())).ok()).flatten();
        let name = path.rsplit('/').next().unwrap_or_default();
        let Some((_, kind)) = self.ask(inside::LOOK, name.as_bytes(), file.as_ref().map(AsFd::as_fd), &path)? else { return entry.fail().map(|()| true) };
        let Ok(kind) = kind_of(kind) else {
            self.inside = None;
            return entry.fail().map(|()| true);
        };
        if !self.folders.wants_kind(&kind) {
            return entry.end(Say::UnwantedKind, State::Unread).map(|()| false);
        }
        let is_large = there.as_ref().is_some_and(|(_, stat)| stat.st_size >= LARGE);
        if is_large && (kind.starts_with("text/") || kind == "application/mbox") {
            return entry.end(Say::TooLarge, State::Unread).map(|()| false);
        }
        // From here on, KDE's program says the same, when it is its turn.
        let Some((id, stat)) = there.filter(|(id, _)| *id == entry.id) else {
            entry.start()?;
            return entry.end(Say::Gone, State::Gone).map(|()| false);
        };
        if !self.is_usual && file.is_some() {
            entry.state = State::Theirs;
            return Ok(false);
        }
        let content = if file.is_some() {
            let Some((what, bytes)) = self.ask(inside::READ, b"", None, &path)? else {
                entry.start()?;
                return entry.fail().map(|()| true);
            };
            match what {
                inside::THEIRS => {
                    entry.needs_tools = !bytes.is_empty();
                    entry.state = State::Theirs;
                    return Ok(false);
                }
                inside::TOO_LARGE => return entry.end(Say::TooLarge, State::Unread).map(|()| false),
                _ => {}
            }
            let content = Content::unpack(&mut &bytes[..]).and_then(|content| check_about(&content.about, Some(&kind)).map(|()| content));
            match content {
                Ok(content) => content,
                Err(e) => {
                    eprintln!("The reader says something odd about {path}: {e:#}");
                    self.inside = None;
                    return entry.fail().map(|()| true);
                }
            }
        } else {
            found::Found::default().content(&kind)
        };
        entry.start()?;
        let mut all = self.disk.file_of(&Found { id, parent: 0, path: &path, stat }, kind, false).words;
        content.words.into_iter().for_each(|(word, places)| _ = all.entry(word).or_insert(places));
        entry.end(Say::Finished, State::Read(Content { words: all, about: content.about }))?;
        Ok(true)
    }

    /// Gives these files to KDE's program. Some may still wait afterwards, because it hasn't come to them. Nothing is
    /// changed by a round that never got anywhere, because then it's not the fault of a file.
    fn round(&mut self, entries: &mut [&mut Entry], tools: Tools) -> Result<Option<Id>> {
        let files: Vec<(Id, &str)> = entries.iter().map(|e| (e.id, &*e.path)).collect();
        let (mut round, complaint) = Round::start(&self.disk, &files, self.orders.is_busy, tools)?;
        if self.readers <= 1 && let Some(complaint) = complaint {
            eprintln!("{complaint}");
        }
        let (mut now, mut has_said) = (None, false);
        let is_through = loop {
            let is_busy = self.orders.is_busy;
            let Some((what, path)) = round.next(&mut self.orders)? else { break false };
            if self.orders.is_over {
                return Ok(None);
            }
            if self.orders.is_busy != is_busy {
                round.set_busy(self.orders.is_busy);
            }
            let Some(what) = what else { continue };
            has_said = true;
            if what == b'B' {
                break true;
            }
            // It may have been taken over, so it can say anything.
            let Some(entry) = entries.iter_mut().find(|e| e.path == path && matches!(e.state, State::Theirs)) else { continue };
            now = (what == b'S').then_some(entry.id);
            match what {
                b'S' => entry.start()?,
                b'F' => entry.finish(Say::Finished)?,
                b'i' => entry.end(Say::Gone, State::Gone)?,
                _ => entry.fail()?,
            }
        };
        ensure!(has_said || is_through, Quit(NO_READER));
        if !is_through {
            eprintln!("KDE's reader has ended with {}.", entries.iter().find(|e| Some(e.id) == now).map_or("nothing", |e| &e.path));
        }
        let ids: Vec<u8> = entries.iter().flat_map(|e| e.id.to_le_bytes()).collect();
        let index = round.end()?;
        let answer = self.ask(inside::PAGES, &ids, Some(index.as_fd()), "what KDE's reader has written")?;
        if let Some((_, bytes)) = answer {
            let mut bytes = &bytes[..];
            for entry in entries.iter_mut() {
                let Some((is_read, rest)) = bytes.split_first() else { break };
                bytes = rest;
                if *is_read == 0 {
                    continue;
                }
                let Ok(content) = Content::unpack(&mut bytes) else { break };
                if entry.is_finished && matches!(entry.state, State::Theirs) && check_about(&content.about, None).is_ok() {
                    entry.state = State::Read(content);
                }
            }
        }
        if is_through {
            // It has said that it's done, but there is nothing.
            entries.iter_mut().filter(|e| matches!(e.state, State::Theirs)).try_for_each(|e| e.fail())?;
        }
        Ok(now)
    }

    /// All files that only KDE's program can read
    fn theirs(&mut self, entries: &mut [Entry]) -> Result<()> {
        for tools in Tools::all(self.is_usual) {
            let is_ours = |e: &Entry| matches!(e.state, State::Theirs) && (*tools == Tools::All || e.needs_tools == (*tools == Tools::Office));
            let mut count = entries.len();
            loop {
                let mut now: Vec<&mut Entry> = entries.iter_mut().filter(|e| is_ours(e)).take(count).collect();
                if now.is_empty() {
                    break;
                }
                let is_one = now.len() == 1;
                let half = (now.len() / 2).max(1);
                let guilty = self.round(&mut now, *tools)?;
                if self.orders.is_over {
                    return Ok(());
                }
                let mut left = now.into_iter().filter(|e| matches!(e.state, State::Theirs));
                if let Some(guilty) = left.find(|e| is_one || Some(e.id) == guilty) {
                    guilty.fail()?;
                    count = usize::MAX;
                } else {
                    // Nobody knows whose fault it was.
                    count = half;
                }
            }
        }
        Ok(())
    }

    /// Everything that the indexer wants to know about at once
    fn files(&mut self, files: &[Id]) -> Result<()> {
        if self.store.is_none() {
            let store = crate::data().and_then(|folder| Store::open_known(&folder)).map_err(|e| {
                eprintln!("Nobody can open the index: {e:#}");
                Quit(NO_INDEX)
            })?;
            self.store = Some(store);
        }
        let only_names = self.folders.only_names();
        let entries = self.patiently(INDEX_IS_BUSY, |store| {
            let look = store.look()?;
            files.iter().map(|id| {
                let mut entry = Entry::new(*id, if only_names { Vec::new() } else { look.path(*id)?.unwrap_or_default() });
                if only_names {
                    entry.state = State::Unread;
                }
                Ok(entry)
            }).collect::<Result<Vec<_>>>()
        })?;
        let Some(mut entries) = entries else { return Ok(()) };
        let mut since = Instant::now();
        if self.orders.is_busy {
            self.orders.rest(REST)?;
        }
        for at in 0..entries.len() {
            if self.orders.is_over {
                return Ok(());
            }
            if !matches!(entries[at].state, State::Waiting) {
                continue;
            }
            let was_work = self.look(&mut entries[at])?;
            let rest = if since.elapsed() >= WRITE {
                self.write(&mut entries)?;
                since = Instant::now();
                REST
            } else if was_work {
                SHORT_REST
            } else {
                Duration::ZERO
            };
            self.orders.rest(if self.orders.is_busy { rest } else { Duration::ZERO })?;
        }
        if entries.iter().any(|e| matches!(e.state, State::Theirs)) {
            self.write(&mut entries)?;
            self.theirs(&mut entries)?;
        }
        if self.orders.is_over {
            return Ok(());
        }
        self.write(&mut entries)?;
        let mut out = stdout().lock();
        out.write_all(b"B")?;
        Ok(out.flush()?)
    }

    fn run(&mut self) -> Result<()> {
        loop {
            while let Some(files) = self.orders.rounds.pop_front() {
                self.files(&files)?;
                if self.orders.is_over {
                    return Ok(());
                }
            }
            if self.orders.is_over {
                return Ok(());
            }
            self.orders.hear(None, None)?;
        }
    }
}

/// Everybody else comes first.
fn step_back() {
    // SAFETY: Plain numbers. It doesn't matter if one of them doesn't work.
    unsafe {
        libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13);
        libc::sched_setscheduler(0, libc::SCHED_IDLE, &libc::sched_param { sched_priority: 0 });
        libc::setpriority(libc::PRIO_PROCESS, 0, 19);
    }
}

pub fn run(part: Option<&str>) -> ExitCode {
    if part == Some(INSIDE) {
        return inside::run().map_or_else(|e| {
            eprintln!("The reader: {e:#}");
            ExitCode::FAILURE
        }, |()| ExitCode::SUCCESS);
    }
    step_back();
    let folders = Folders::new(Settings::load(), &mounts::read());
    let mut all = Extractor { orders: Orders::new(), store: None, folders, disk: Disk::new(), inside: None, readers: 0, busy: 0, is_usual: theirs::is_usual() };
    match all.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => match e.downcast_ref::<Quit>() {
            Some(Quit(code)) => ExitCode::from(*code),
            None => {
                eprintln!("{e:#}");
                ExitCode::from(NO_READER)
            }
        },
    }
}
