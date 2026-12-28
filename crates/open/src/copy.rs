// SPDX-FileCopyrightText: 2000 Stephan Kulow <coolo@kde.org>
// SPDX-FileCopyrightText: 2000-2006 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2000 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Copies and moves files and folders of this computer. A file has no name in its new folder until all of it is there, so
//! nobody ever finds half of one, whenever this program ends. Nothing is replaced unless somebody has asked for that, and
//! what goes to another disk is deleted only after everything has arrived there and was written out.
use crate::files::{DENIED, FILE_EXISTS, FOLDER_EXISTS, GONE, NOT_DELETED, NOT_ENTERED, NOT_MADE, NOT_OPENED, NOT_READ, NOT_REMOVED, NOT_RENAMED, NOT_WRITTEN, NOT_WRITTEN_TO, Problem, fails, is_denied, itself};
use crate::open;
use crate::trash::{link, tell};
use rustix::fs::{AtFlags, CWD, Gid, Mode, OFlags, RenameFlags, SeekFrom, Timespec, Timestamps, Uid, XattrFlags, copy_file_range, fchmod, fchown, fgetxattr, flistxattr, fsetxattr, fstat, futimens, ioctl_ficlone, linkat, open as open_file, renameat_with, seek, statvfs, symlinkat, syncfs};
use rustix::io::Errno;
use rustix::rand::{GetRandomFlags, getrandom};
use saphirre_kde::mounts;
use saphirre_kde::options::{End, Given};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, DirBuilder, File, Metadata};
use std::io::{self, ErrorKind};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, FileExt, FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use zbus::blocking::Connection;

const CHANGED: &str = "%1 changed after it was copied, so it was not deleted.";
const FOLDER_WANTED: &str = "%1 is a file, but a folder was expected.";
const INTO_ITSELF: &str = "A folder cannot be moved into itself";
const NO_LINK: &str = "Could not create symlink %1.\nPlease check permissions.";
const NO_ROOM: &str = "There is not enough space on the disk to write %1.";
const SAME: &str = "The source and destination are the same file.\n%1";
const WRITE_DENIED: &str = "Access denied.\nCould not write to %1.";
/// So much is read at once if the system can't copy by itself.
const PART: usize = 1 << 18;

enum Stop {
    /// Something is wrong, and nothing has happened.
    Because(Problem),
    /// KDE's program has to do it.
    Theirs,
}

impl From<Problem> for Stop {
    fn from(problem: Problem) -> Self { Self::Because(problem) }
}

/// One file, link or folder, as it was when we looked, and where it goes
struct Thing {
    from: PathBuf,
    to: PathBuf,
    about: Metadata,
}

#[derive(Default)]
struct Job {
    is_move: bool,
    may_replace: bool,
    /// The folder where everything goes
    folder: PathBuf,
    /// What only has to get another name
    renames: Vec<Thing>,
    /// Those above the others come first.
    folders: Vec<Thing>,
    files: Vec<Thing>,
    /// These were in the way of folders, which is fine.
    merged: HashSet<PathBuf>,
    /// What somebody has asked to move. If one is in another one, it goes its own way.
    sources: HashSet<PathBuf>,
    /// The first thing that has gone wrong
    problem: Option<Problem>,
    signals: Signals,
}

/// What windows that show these folders have to know
#[derive(Default)]
struct Signals {
    added: BTreeSet<PathBuf>,
    moved: Vec<(PathBuf, PathBuf)>,
    removed: Vec<PathBuf>,
}

pub fn work(given: &Given, words: &[&str], places: &[String], is_move: bool) -> Option<End> {
    let (to, all) = places.split_last()?;
    let is_strange = |word: &str| matches!(word.trim_end_matches('/').rsplit('/').next(), Some("" | "." | ".."));
    // The folder that somebody is in, and what a link with a slash after it leads to: KDE's makes strange names of these.
    if words[..all.len()].iter().any(|w| is_strange(w)) || all.iter().any(|p| p.ends_with('/') && itself(p).is_symlink()) {
        return None;
    }
    let mut job = match Job::plan(all, to, is_move, given.has("overwrite")) {
        Ok(job) => job,
        Err(Stop::Theirs) => return None,
        Err(Stop::Because((text, path))) => return Some(fails(given, (text, &path))),
    };
    job.run();
    job.signals.send(&job.folder);
    Some(job.problem.map_or_else(End::default, |(text, path)| fails(given, (text, &path))))
}

fn is_pipe(about: &Metadata) -> bool { about.file_type().is_fifo() || about.file_type().is_socket() }

fn is_same(a: &Metadata, b: &Metadata) -> bool { (a.dev(), a.ino()) == (b.dev(), b.ino()) }

/// Whether nobody has changed it since then. To read something changes only the time when it was read.
fn is_unchanged(a: &Metadata, b: &Metadata) -> bool {
    let all = |m: &Metadata| (m.size(), m.mode(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec());
    is_same(a, b) && all(a) == all(b)
}

fn exists(to: &Path) -> Problem { (if to.symlink_metadata().is_ok_and(|m| m.is_dir()) { FOLDER_EXISTS } else { FILE_EXISTS }, to.into()) }

impl Job {
    /// Finds out everything that can be known before anything happens. Then either nothing happens or, if no disk breaks
    /// and nobody else changes something meanwhile, everything.
    fn plan(all: &[String], to: &str, is_move: bool, may_replace: bool) -> Result<Self, Stop> {
        let (place, there) = (itself(to), fs::metadata(to).ok());
        let is_folder = there.as_ref().is_some_and(Metadata::is_dir);
        // A link that leads nowhere is something, too.
        let is_there = there.is_some() || place.is_symlink();
        let mut job = Self { is_move, may_replace, folder: if is_folder { place.into() } else { place.parent().unwrap_or(place).into() }, ..Self::default() };
        if is_move && all.iter().any(|from| to.strip_prefix(from.trim_end_matches('/')).is_some_and(|rest| rest.starts_with('/')) && itself(from).is_dir()) {
            return Err(Stop::Because((INTO_ITSELF, to.into())));
        } else if fs::metadata(place).is_ok_and(|m| m.mode() & 0o200 == 0) {
            return Err(Stop::Because((WRITE_DENIED, to.into())));
        }
        let mut things = Vec::new();
        for typed in all {
            let from = itself(typed);
            let about = from.symlink_metadata().map_err(|e| if !is_move { (GONE, from.into()) } else { (if e.kind() == ErrorKind::PermissionDenied { DENIED } else { GONE }, typed.into()) })?;
            let to = if is_folder { place.join(from.file_name().ok_or(Stop::Theirs)?) } else { (if about.is_dir() { Path::new(to) } else { place }).to_owned() };
            things.push(Thing { about, from: from.into(), to });
        }
        if all.len() > 1 && !is_folder {
            // The first one becomes the folder for the others.
            return Err(if !is_move && !is_there && things[0].about.is_dir() { Stop::Theirs } else { Stop::Because((if is_there { FOLDER_WANTED } else { GONE }, to.into())) });
        }
        let device = fs::metadata(&job.folder).map(|m| m.dev()).ok();
        let is_near = |about: &Metadata| device.is_none_or(|d| d == about.dev());
        if let [Thing { from, about, .. }] = &things[..]
            && !is_folder
            && !about.is_dir()
            && to.ends_with('/')
        {
            return Err(Stop::Because(match is_move && is_near(about) {
                true if !may_replace && place.symlink_metadata().is_ok() => (FILE_EXISTS, to.into()),
                true => (if device.is_none() { GONE } else { NOT_RENAMED }, from.clone()),
                false if is_pipe(about) => (NOT_OPENED, from.clone()),
                false => (if about.is_symlink() { NO_LINK } else { NOT_WRITTEN_TO }, to.into()),
            }));
        }
        if open::is_far(&job.folder) == Some(true) || can_be_taken_out(&job.folder) {
            return Err(Stop::Theirs);
        }
        let inside = job.folder.canonicalize().ok();
        // Folders are made before anything is copied.
        for thing in things.iter().filter(|t| !is_move && t.about.is_dir()) {
            job.check(thing)?;
        }
        let mut names: HashMap<PathBuf, (PathBuf, bool)> = HashMap::new();
        for thing in things {
            // The very same one again
            if may_replace && names.get(&thing.to).is_some_and(|(from, _)| *from == thing.from) {
                continue;
            }
            if is_move {
                if thing.from == thing.to {
                    continue;
                } else if thing.about.is_dir() && inside.as_ref().is_some_and(|f| thing.from.canonicalize().is_ok_and(|from| f.starts_with(from))) {
                    let is_closed = thing.to.symlink_metadata().is_err_and(|e| e.kind() == ErrorKind::PermissionDenied);
                    return Err(Stop::Because(if is_closed { (WRITE_DENIED, thing.to) } else { (NOT_RENAMED, thing.from) }));
                } else if thing.from.ancestors().skip(1).any(|f| job.sources.contains(f)) {
                    // It would be gone together with the folder that it is in.
                    return Err(Stop::Because((GONE, thing.from)));
                }
                job.sources.insert(thing.from.clone());
            }
            job.check(&thing)?;
            // Of two with the same name one would replace the other. KDE's does that, and then nobody has the first one anymore.
            if let Some((_, is_folder)) = names.insert(thing.to.clone(), (thing.from.clone(), thing.about.is_dir())) {
                return Err(Stop::Because((if is_folder { FOLDER_EXISTS } else { FILE_EXISTS }, thing.to)));
            }
            let is_free = thing.to.symlink_metadata().is_err();
            if is_move && is_near(&thing.about) && (is_free || !thing.about.is_dir()) {
                job.renames.push(thing);
            } else {
                // Where a folder gets a new name, windows may already wait for that one.
                job.signals.added.extend((!is_folder && thing.about.is_dir()).then(|| place.to_owned()));
                job.scan(thing)?;
            }
        }
        if !job.folders.is_empty() || !job.files.is_empty() {
            job.has_room(device)?;
        }
        Ok(job)
    }

    /// Whether this may go there. Says whether it is a folder that is there already.
    fn check(&self, Thing { from, to, about }: &Thing) -> Result<bool, Stop> {
        let Ok(there) = to.symlink_metadata() else { return Ok(false) };
        if !self.is_move && is_pipe(about) {
            return Err(Stop::Because((NOT_OPENED, from.clone())));
        }
        // Where capital letters make no difference, this may only be another way to write the name.
        let small = |path: &Path| path.to_string_lossy().to_lowercase();
        if self.is_move && from != to && is_same(about, &there) && small(from) == small(to) {
            return Err(Stop::Theirs);
        }
        // Through a link to a file, too: if the link took the place of the file, nobody would have the file anymore.
        if is_same(about, &there) && (self.is_move || !about.is_dir()) || about.is_symlink() && fs::metadata(from).is_ok_and(|m| is_same(&m, &there)) {
            return Err(Stop::Because((if self.is_move || !there.is_symlink() { SAME } else { FILE_EXISTS }, to.clone())));
        }
        match (about.is_dir(), there.is_dir()) {
            (false, true) if about.is_symlink() && self.may_replace => Err(Stop::Because((NOT_DELETED, to.clone()))),
            (is_folder, true) if !is_folder || !self.may_replace => Err(Stop::Because((FOLDER_EXISTS, to.clone()))),
            (_, false) if !self.may_replace => Err(Stop::Because((FILE_EXISTS, to.clone()))),
            // A file would have to go before the folder is there.
            (true, false) => Err(Stop::Theirs),
            (is_folder, _) => Ok(is_folder),
        }
    }

    /// This and everything in it is to be copied, or moved piece by piece.
    fn scan(&mut self, thing: Thing) -> Result<(), Stop> {
        let is_merged = self.check(&thing)?;
        if !thing.about.is_dir() {
            self.files.push(thing);
            return Ok(());
        }
        let (from, to) = (thing.from.clone(), thing.to.clone());
        if is_merged {
            self.merged.insert(to.clone());
        }
        self.folders.push(thing);
        match fs::read_dir(&from) {
            Ok(all) => {
                for entry in all {
                    let Ok(entry) = entry else {
                        self.problem.get_or_insert((NOT_ENTERED, from));
                        break;
                    };
                    if self.sources.contains(&entry.path()) {
                        continue;
                    }
                    match entry.metadata() {
                        Ok(about) => self.scan(Thing { from: entry.path(), to: to.join(entry.file_name()), about })?,
                        // What is gone by now doesn't matter.
                        Err(e) if e.kind() == ErrorKind::NotFound => {}
                        Err(_) => _ = self.problem.get_or_insert((DENIED, entry.path())),
                    }
                }
            }
            // KDE's leaves out what is in it, and says that all is well.
            Err(_) => _ = self.problem.get_or_insert((NOT_ENTERED, from)),
        }
        Ok(())
    }

    fn has_room(&self, device: Option<u64>) -> Result<(), Stop> {
        // Everything depends on files that have no name yet. Not all file systems have those.
        match unnamed(&self.folder) {
            Err(Errno::OPNOTSUPP | Errno::ISDIR | Errno::INVAL) => return Err(Stop::Theirs),
            Err(_) => return Ok(()),
            Ok(_) if !Path::new("/proc/self/fd").exists() => return Err(Stop::Theirs),
            // Nobody could make sure that something has arrived there.
            Ok(_) if self.is_move && fs::read_dir(&self.folder).is_err() => return Err(Stop::Theirs),
            Ok(_) => {}
        }
        let is_new = |t: &&Thing| !self.is_move || Some(t.about.dev()) != device;
        let size: u64 = self.files.iter().filter(is_new).map(|t| t.about.size()).sum();
        match statvfs(&self.folder) {
            Ok(disk) if disk.f_blocks > 0 && disk.f_bavail.saturating_mul(disk.f_frsize) < size => Err(Stop::Because((NO_ROOM, self.folder.clone()))),
            _ => Ok(()),
        }
    }

    /// The first problem is the one that is told. After some of them nothing else could go right.
    fn run(&mut self) {
        for thing in std::mem::take(&mut self.renames) {
            let is_new = thing.to.symlink_metadata().is_err();
            match rename(&thing, self.may_replace) {
                Ok(true) => {
                    self.signals.added.extend((!is_new).then(|| self.folder.clone()));
                    self.signals.removed.push(thing.from.clone());
                    self.signals.moved.extend((is_new || !thing.about.is_symlink()).then_some((thing.from, thing.to)));
                }
                // It was on another disk after all, and nothing is in its way there.
                Ok(false) => match self.scan(thing) {
                    Ok(()) => {}
                    Err(Stop::Because(problem)) => return self.fail(problem),
                    Err(Stop::Theirs) => return self.fail((NOT_WRITTEN_TO, self.folder.clone())),
                },
                Err(problem) => return self.fail(problem),
            }
        }
        if self.folders.is_empty() && self.files.is_empty() {
            return;
        }
        self.signals.added.insert(self.folder.clone());
        let (folders, files) = (std::mem::take(&mut self.folders), std::mem::take(&mut self.files));
        for thing in &folders {
            if self.merged.contains(&thing.to) {
                continue;
            }
            // What was private stays that until it gets its own rights.
            if let Err(e) = DirBuilder::new().mode(if self.is_move { 0o700 } else { 0o777 }).create(&thing.to) {
                let problem = if thing.to.symlink_metadata().is_ok() { exists(&thing.to) } else { (if is_full(&e) { NO_ROOM } else { NOT_MADE }, thing.to.clone()) };
                return self.fail(problem);
            }
            self.signals.added.extend(thing.to.parent().map(Into::into));
        }
        let mut copied = Vec::new();
        for thing in files {
            // Whoever moves something wants to find all of it in one of both places.
            let result = if self.is_move { rename(&thing, self.may_replace) } else { Ok(false) };
            match result.and_then(|is_done| if is_done { Ok(true) } else { copy(&thing, self.may_replace).map(|()| false) }) {
                Ok(is_done) => {
                    if self.is_move {
                        // A link that is made anew hasn't moved, KDE's says.
                        self.signals.moved.extend((!thing.about.is_symlink()).then(|| (thing.from.clone(), thing.to.clone())));
                        self.signals.removed.extend(is_done.then(|| thing.from.clone()));
                    }
                    if !is_done {
                        copied.push(thing);
                    }
                }
                Err(problem) => {
                    let is_fatal = [NO_ROOM, NOT_READ, NOT_WRITTEN].contains(&problem.0) || self.is_move;
                    self.fail(problem);
                    if is_fatal {
                        break;
                    }
                }
            }
        }
        for thing in folders.iter().rev().filter(|t| !self.merged.contains(&t.to)) {
            finish(thing, self.is_move);
        }
        if self.is_move && self.problem.is_none() {
            self.problem = write_out(copied.iter().chain(&folders)).and_then(|()| delete(&copied, &folders)).err();
            self.signals.removed.extend(copied.iter().chain(folders.iter().rev()).filter(|t| t.from.symlink_metadata().is_err()).map(|t| t.from.clone()));
        }
    }

    fn fail(&mut self, problem: Problem) { self.problem.get_or_insert(problem); }
}

/// Until then everything could be lost if the computer loses its power.
fn write_out<'a>(copied: impl Iterator<Item = &'a Thing>) -> Result<(), Problem> {
    let mut done = HashSet::new();
    for folder in copied.filter_map(|t| t.to.parent()) {
        let problem = |_| (NOT_WRITTEN_TO, folder.to_owned());
        // Another disk may begin somewhere in the new place.
        if done.insert(fs::metadata(folder).map_err(problem)?.dev()) {
            File::open(folder).and_then(|f| Ok(syncfs(f)?)).map_err(problem)?;
        }
    }
    Ok(())
}

/// Whether it worked. If not, it has to go to another disk.
fn rename(Thing { from, to, about }: &Thing, may_replace: bool) -> Result<bool, Problem> {
    let flags = if may_replace && !about.is_dir() { RenameFlags::empty() } else { RenameFlags::NOREPLACE };
    match renameat_with(CWD, from, CWD, to, flags) {
        Ok(()) => Ok(true),
        Err(Errno::XDEV) => Ok(false),
        Err(e) => Err(match e {
            // A file with a slash after its name
            Errno::EXIST if may_replace && to.symlink_metadata().is_err() => (NOT_MADE, to.clone()),
            Errno::EXIST | Errno::ISDIR => exists(to),
            Errno::NOENT => (GONE, from.clone()),
            Errno::ROFS => (NOT_DELETED, from.clone()),
            e if is_denied(e) => (WRITE_DENIED, to.clone()),
            _ => (NOT_RENAMED, from.clone()),
        }),
    }
}

/// A new file in this folder without any name. If this program ends, it is gone.
fn unnamed(folder: &Path) -> rustix::io::Result<OwnedFd> { open_file(folder, OFlags::TMPFILE | OFlags::WRONLY | OFlags::CLOEXEC, Mode::RUSR | Mode::WUSR) }

fn copy(thing: &Thing, may_replace: bool) -> Result<(), Problem> {
    let Thing { from, to, about } = thing;
    if about.is_symlink() {
        let target = fs::read_link(from).map_err(|_| (NOT_OPENED, from.clone()))?;
        return give_name(to, may_replace, NO_LINK, |name| symlinkat(&target, CWD, name));
    } else if !about.is_file() {
        // To open a pipe would wait for somebody else.
        return Err((NOT_OPENED, from.clone()));
    }
    // Something else may be there by now.
    let source = open_file(from, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).map(File::from);
    let source = source.ok().filter(|f| f.metadata().is_ok_and(|m| m.is_file())).ok_or_else(|| (NOT_OPENED, from.clone()))?;
    // It may have changed since we looked, and one of the others may have taken its place.
    let about = &source.metadata().map_err(|_| (NOT_READ, from.clone()))?;
    let folder = to.parent().unwrap_or(to);
    let new = unnamed(folder).map(File::from).map_err(|e| (not_writable(e, NOT_WRITTEN_TO), to.clone()))?;
    contents(&source, &new, about.size()).map_err(|(is_source, e)| if is_source { (NOT_READ, from.clone()) } else { (if is_full(&e) { NO_ROOM } else { NOT_WRITTEN }, to.clone()) })?;
    attributes(&source, &new, about, fs::metadata(folder).is_ok_and(|m| m.mode() & 0o2000 != 0));
    let own = format!("/proc/self/fd/{}", new.as_raw_fd());
    give_name(to, may_replace, NOT_WRITTEN_TO, |name| linkat(CWD, &own, CWD, name, AtFlags::SYMLINK_FOLLOW))
}

fn is_full(e: &io::Error) -> bool { matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded) }

fn not_writable(e: Errno, other: &'static str) -> &'static str { if is_denied(e) && other != NO_LINK { WRITE_DENIED } else if is_full(&e.into()) { NO_ROOM } else { other } }

/// `make` never replaces anything. If that is wanted, what is new gets another name first, and then takes the place of the old
/// one in a single step.
fn give_name(to: &Path, may_replace: bool, text: &'static str, make: impl Fn(&Path) -> rustix::io::Result<()>) -> Result<(), Problem> {
    let problem = |e| if e == Errno::EXIST || e == Errno::ISDIR { exists(to) } else { (not_writable(e, text), to.into()) };
    match make(to) {
        Err(Errno::EXIST) if may_replace => {}
        result => return result.map_err(problem),
    }
    let mut number = [0; 8];
    getrandom(&mut number, GetRandomFlags::empty()).map_err(problem)?;
    let name = to.with_file_name(format!(".{:016x}.part", u64::from_ne_bytes(number)));
    make(&name).map_err(problem)?;
    renameat_with(CWD, &name, CWD, to, RenameFlags::empty()).map_err(|e| {
        let _ = fs::remove_file(&name);
        problem(e)
    })
}

/// What is in a file, with its holes. If it goes wrong, whether that was the source.
fn contents(source: &File, new: &File, size: u64) -> Result<(), (bool, io::Error)> {
    // Some file systems let both share the same place until one of them changes.
    if size > 0 && ioctl_ficlone(new, source).is_ok() {
        return Ok(());
    }
    // Files of the kernel say that they are empty, and aren't.
    if size == 0 {
        return part(source, new, 0, u64::MAX).map(|_| ());
    }
    let mut at = 0;
    loop {
        let (start, end) = match seek(source, SeekFrom::Data(at)) {
            Ok(start) => (start, seek(source, SeekFrom::Hole(start)).unwrap_or(u64::MAX)),
            Err(Errno::NXIO) => break,
            // Then all the rest is read. To look for a hole here could find the same place for ever.
            Err(_) => (at, u64::MAX),
        };
        at = part(source, new, start, end)?;
        if at < end {
            break;
        }
    }
    // A hole at the end
    let end = source.metadata().map_err(|e| (true, e))?.len();
    if end > at { new.set_len(end).map_err(|e| (false, e)) } else { Ok(()) }
}

/// Says how far it has come, which is less than `end` if the file ends before that.
fn part(source: &File, new: &File, start: u64, end: u64) -> Result<u64, (bool, io::Error)> {
    let (mut from, mut to) = (start, start);
    // Whatever goes wrong here goes wrong again below, where it is clear whose fault it is.
    while from < end {
        let most = usize::try_from(end - from).unwrap_or(PART).min(1 << 30);
        if !matches!(copy_file_range(source, Some(&mut from), new, Some(&mut to), most), Ok(1..)) {
            break;
        }
    }
    let mut bytes = vec![0; PART];
    while from < end {
        let most = usize::try_from(end - from).unwrap_or(PART).min(PART);
        match source.read_at(&mut bytes[..most], from) {
            Ok(0) => break,
            Ok(count) => {
                new.write_all_at(&bytes[..count], from).map_err(|e| (false, e))?;
                from += count as u64;
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err((true, e)),
        }
    }
    Ok(from)
}

fn times(about: &Metadata) -> Timestamps {
    let time = |tv_sec, tv_nsec| Timespec { tv_sec, tv_nsec };
    Timestamps { last_access: time(about.atime(), about.atime_nsec()), last_modification: time(about.mtime(), about.mtime_nsec()) }
}

/// In KDE's order. What isn't allowed is left out. With a new owner the system takes away the right to run as that one.
fn attributes(source: &File, new: &File, about: &Metadata, has_group: bool) {
    let _ = fchmod(new, Mode::from_raw_mode(about.mode() & 0o7777));
    let _ = futimens(new, &times(about));
    give_owner(new, about, has_group);
    more_attributes(source, new, |_| true);
}

fn give_owner(new: &File, about: &Metadata, has_group: bool) {
    let Ok(now) = fstat(new) else { return };
    if !has_group && now.st_gid != about.gid() {
        let _ = fchown(new, None, Some(Gid::from_raw(about.gid())));
    }
    if now.st_uid != about.uid() {
        let _ = fchown(new, Some(Uid::from_raw(about.uid())), None);
    }
}

/// Those with names, like comments and lists of rights
fn more_attributes(source: &File, new: &File, is_wanted: impl Fn(&str) -> bool) {
    let mut names = vec![0; 1 << 16];
    let Ok(length) = flistxattr(source, &mut names[..]) else { return };
    let mut value = vec![0; 1 << 16];
    for name in names[..length].split(|b| *b == 0).filter_map(|n| str::from_utf8(n).ok()).filter(|n| !n.is_empty() && is_wanted(n)) {
        if let Ok(length) = fgetxattr(source, name, &mut value[..]) {
            let _ = fsetxattr(new, name, &value[..length], XattrFlags::empty());
        }
    }
}

/// A new folder gets the usual rights as with KDE's, but one that moves keeps its own. Only now, because it may not be
/// allowed to write there afterwards.
fn finish(Thing { from, to, about }: &Thing, is_move: bool) {
    let folder = |path: &Path| open_file(path, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty()).map(File::from);
    let (Ok(source), Ok(new)) = (folder(from), folder(to)) else { return };
    give_owner(&new, about, false);
    if is_move {
        let _ = fchmod(&new, Mode::from_raw_mode(about.mode() & 0o7777));
    }
    more_attributes(&source, &new, |n| is_move || n.starts_with("user."));
    let _ = futimens(&new, &times(about));
}

/// Only what has arrived elsewhere, and only if it is still what was copied
fn delete(files: &[Thing], folders: &[Thing]) -> Result<(), Problem> {
    for Thing { from, about, .. } in files {
        match from.symlink_metadata() {
            Ok(now) if is_unchanged(&now, about) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            _ => return Err((CHANGED, from.clone())),
        }
        fs::remove_file(from).map_err(|e| (if e.kind() == ErrorKind::PermissionDenied { DENIED } else { NOT_DELETED }, from.clone()))?;
    }
    // Those that are deep in others go first. This fails if somebody has put something new there.
    let mut order: Vec<_> = folders.iter().collect();
    order.sort_by_key(|t| Reverse(t.from.components().count()));
    for Thing { from, .. } in order {
        fs::remove_dir(from).map_err(|e| (if e.kind() == ErrorKind::PermissionDenied { DENIED } else { NOT_REMOVED }, from.clone()))?;
    }
    Ok(())
}

/// Whether the disk of a folder can be taken out. KDE's writes everything out before it says that it is done with one of those.
fn can_be_taken_out(folder: &Path) -> bool {
    fn is_loose(name: &str, depth: u8) -> bool {
        let place = Path::new("/sys/class/block").join(name);
        let below: Vec<_> = fs::read_dir(place.join("slaves")).into_iter().flatten().flatten().collect();
        if !below.is_empty() {
            // A locked disk, or one made of several
            return depth < 9 && below.iter().any(|d| d.file_name().to_str().is_some_and(|n| is_loose(n, depth + 1)));
        }
        let says = |folder: &Path, file: &str, text: &str| fs::read_to_string(folder.join(file)).is_ok_and(|t| t.trim() == text);
        // A part of a disk is in the folder of the disk, and that is in the one of what it is plugged into.
        place.canonicalize().is_ok_and(|place| place.ancestors().any(|f| says(f, "removable", "1") || says(f, "removable", "removable") || says(f, "type", "SD")))
    }
    let Ok(folder) = folder.canonicalize() else { return false };
    let mount = mounts::read().into_iter().rev().filter(|m| folder.starts_with(&m.place)).max_by_key(|m| m.place.components().count());
    // It may be a link with a long name.
    mount.filter(|m| m.device.starts_with("/dev/")).and_then(|m| Path::new(&m.device).canonicalize().ok()).and_then(|d| Some(is_loose(d.file_name()?.to_str()?, 0))).unwrap_or(false)
}

impl Signals {
    fn send(&mut self, folder: &Path) {
        // To give something another name in its folder isn't news for anybody else.
        if self.moved.iter().any(|(from, to)| from.parent() != to.parent()) {
            self.added.insert(folder.into());
        } else if self.added.is_empty() {
            self.removed.clear();
        }
        if self.moved.is_empty() && self.added.is_empty() {
            return;
        }
        let Ok(bus) = Connection::session() else { return };
        for (from, to) in &self.moved {
            let (is_near, from, to) = (from.parent() == to.parent(), link(from), link(to));
            let say = |what: &str| _ = bus.emit_signal(None::<&str>, "/", "org.kde.KDirNotify", what, &(&from, &to));
            if is_near {
                say("FileRenamed");
                let _ = bus.emit_signal(None::<&str>, "/", "org.kde.KDirNotify", "FileRenamedWithLocalPath", &(&from, &to, ""));
            }
            say("FileMoved");
        }
        for folder in &self.added {
            crate::files::added(Some(&bus), folder);
        }
        if !self.removed.is_empty() {
            tell(Some(&bus), "FilesRemoved", &self.removed.iter().map(|p| link(p)).collect::<Vec<_>>());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    /// A folder of its own for each test, on a disk that has files without names
    fn stage(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("saphirre-copy-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn at(folder: &Path, name: &str) -> String { folder.join(name).into_os_string().into_string().unwrap() }

    fn go(folder: &Path, names: &[&str], is_move: bool, may_replace: bool) -> Option<&'static str> {
        let all: Vec<_> = names.iter().map(|n| at(folder, n)).collect();
        let (to, from) = all.split_last().unwrap();
        match Job::plan(from, to, is_move, may_replace) {
            Ok(mut job) => {
                job.run();
                job.problem.map(|p| p.0)
            }
            Err(Stop::Because(problem)) => Some(problem.0),
            Err(Stop::Theirs) => Some("KDE's"),
        }
    }

    /// Everything below a folder, with what is in the files
    fn all(folder: &Path) -> Vec<String> {
        let mut out = Vec::new();
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let (path, name) = (entry.path(), entry.file_name().into_string().unwrap());
            if path.is_symlink() {
                out.push(format!("{name}>{}", fs::read_link(&path).unwrap().display()));
            } else if path.is_dir() {
                out.push(format!("{name}/"));
                out.extend(all(&path).into_iter().map(|n| format!("{name}/{n}")));
            } else {
                out.push(format!("{name}={}", fs::read_to_string(&path).unwrap()));
            }
        }
        out.sort();
        out
    }

    #[test]
    fn nothing_is_lost() {
        let folder = stage("lost");
        let reset = || {
            fs::remove_dir_all(&folder).unwrap();
            fs::create_dir_all(folder.join("d/e")).unwrap();
            fs::create_dir_all(folder.join("x/d/e")).unwrap();
            for (name, text) in [("a", "1"), ("b", "2"), ("d/a", "3"), ("d/e/f", "4"), ("x/a", "5"), ("x/d/e/f", "6"), ("x/d/e/g", "7")] {
                fs::write(folder.join(name), text).unwrap();
            }
            symlink("a", folder.join("l")).unwrap();
            fs::hard_link(folder.join("a"), folder.join("h")).unwrap();
            fs::hard_link(folder.join("a"), folder.join("H")).unwrap();
        };
        reset();
        let before = all(&folder);
        // None of these does anything.
        let refusals = [
            (&["a", "b"] as &[&str], false, false, FILE_EXISTS),
            (&["a", "b"], true, false, FILE_EXISTS),
            (&["a", "x"], false, false, FILE_EXISTS),
            (&["a", "b", "new"], true, true, GONE),
            (&["a", "b", "h"], true, true, FOLDER_WANTED),
            (&["a", "d/a", "x"], true, true, FILE_EXISTS),
            (&["a", "gone", "d/e"], true, false, GONE),
            (&["a", "a"], false, true, SAME),
            (&["a", "h"], true, true, SAME),
            (&["l", "a"], true, true, SAME),
            (&["l", "a"], false, true, SAME),
            (&["d", "d/e"], true, true, INTO_ITSELF),
            (&["d", "d"], true, true, NOT_RENAMED),
            (&["d", "x"], true, false, FOLDER_EXISTS),
            (&["d", "x"], false, false, FOLDER_EXISTS),
            (&["d", "a"], true, true, "KDE's"),
            (&["a", "new/"], false, false, NOT_WRITTEN_TO),
            (&["d", "a", "new"], false, false, "KDE's"),
            (&["d", "d/a", "x"], true, true, GONE),
            (&["h", "H"], true, false, "KDE's"),
        ];
        for (names, is_move, may_replace, text) in refusals {
            assert_eq!(go(&folder, names, is_move, may_replace), Some(text), "{names:?} {is_move} {may_replace}");
            assert_eq!(all(&folder), before, "{names:?} {is_move} {may_replace}");
        }
        assert_eq!(go(&folder, &["d", "x"], false, true), None);
        let merged = ["x/", "x/a=5", "x/d/", "x/d/a=3", "x/d/e/", "x/d/e/f=4", "x/d/e/g=7"];
        assert_eq!(all(&folder).iter().filter(|n| n.starts_with("x/")).cloned().collect::<Vec<_>>(), merged.map(str::to_owned).to_vec());
        assert!(all(&folder).contains(&"d/e/f=4".into()));
        reset();
        assert_eq!(go(&folder, &["d", "x"], true, true), None);
        assert_eq!(all(&folder), ["H=1", "a=1", "b=2", "h=1", "l>a", "x/", "x/a=5", "x/d/", "x/d/a=3", "x/d/e/", "x/d/e/f=4", "x/d/e/g=7"]);
        reset();
        assert_eq!(go(&folder, &["a", "l", "d/a", "d/e"], true, false), Some(FILE_EXISTS));
        assert_eq!(all(&folder), before);
        assert_eq!(go(&folder, &["b", "l", "d", "x"], false, true), None);
        assert!(["b=2", "l>a", "x/b=2", "x/l>a"].iter().all(|n| all(&folder).contains(&(*n).into())));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn copies_everything() {
        let folder = stage("everything");
        let file = File::create(folder.join("a")).unwrap();
        // With holes at the beginning, between and at the end
        file.write_all_at(b"one", 1 << 20).unwrap();
        file.write_all_at(b"two", 3 << 20).unwrap();
        file.set_len(5 << 20).unwrap();
        file.set_permissions(fs::Permissions::from_mode(0o640)).unwrap();
        futimens(&file, &Timestamps { last_access: Timespec { tv_sec: 5, tv_nsec: 6 }, last_modification: Timespec { tv_sec: 7, tv_nsec: 8 } }).unwrap();
        assert_eq!(go(&folder, &["a", "b"], false, false), None);
        let [a, b] = ["a", "b"].map(|n| fs::metadata(folder.join(n)).unwrap());
        assert_eq!((b.mode() & 0o7777, b.mtime(), b.mtime_nsec(), b.len()), (0o640, 7, 8, 5 << 20));
        assert!(b.blocks() <= a.blocks() && fs::read(folder.join("a")).unwrap() == fs::read(folder.join("b")).unwrap());
        assert_eq!(all(&folder).len(), 2);
        // The kernel says that this one is empty.
        assert!(go(Path::new("/"), &["proc/version", &at(&folder, "c")[1..]], false, false).is_none());
        assert_eq!(fs::read(folder.join("c")).unwrap(), fs::read("/proc/version").unwrap());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn deletes_only_what_was_copied() {
        let folder = stage("deletes");
        fs::create_dir_all(folder.join("d")).unwrap();
        for name in ["d/a", "d/b"] {
            fs::write(folder.join(name), "x").unwrap();
        }
        let thing = |name: &str| Thing { from: folder.join(name), to: PathBuf::new(), about: folder.join(name).symlink_metadata().unwrap() };
        let (files, folders) = ([thing("d/a"), thing("d/b")], [thing("d")]);
        fs::write(folder.join("d/b"), "something else").unwrap();
        fs::write(folder.join("d/c"), "new").unwrap();
        assert_eq!(delete(&files, &folders), Err((CHANGED, folder.join("d/b"))));
        assert_eq!(all(&folder), ["d/", "d/b=something else", "d/c=new"]);
        assert_eq!(delete(&[thing("d/b")], &folders), Err((NOT_REMOVED, folder.join("d"))));
        assert_eq!(all(&folder), ["d/", "d/c=new"]);
        fs::create_dir(folder.join("d/e")).unwrap();
        assert_eq!(delete(&[thing("d/c")], &[thing("d/e"), thing("d")]), Ok(()));
        assert_eq!(all(&folder), [""; 0]);
        fs::remove_dir_all(folder).unwrap();
    }
}
