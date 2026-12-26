// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notice when a file or a folder changes.
use anyhow::Result;
use async_io::Async;
use rustix::fs::inotify::{self, ReadFlags, WatchFlags as W};
use std::collections::{BTreeSet, HashMap};
use std::ffi::OsStr;
use std::fs;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// What a folder says about itself, and about folders that come
const PLACE: W = W::CREATE.union(W::MOVED_TO).union(W::DELETE_SELF).union(W::MOVE_SELF).union(W::ONLYDIR);

fn is(event: ReadFlags, what: W) -> bool { event.bits() & what.bits() != 0 }

fn new_inotify() -> Result<Async<OwnedFd>> { Ok(Async::new(inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)?)?) }

/// Watches this folder, or the closest one above it that exists.
fn watch(inotify: &Async<OwnedFd>, folder: &Path, inside: W) -> Option<(i32, PathBuf)> {
    // One folder can be above several. Don't forget what is waited for already.
    folder.ancestors().find_map(|place| Some((inotify::add_watch(inotify.get_ref(), place, if place == folder { PLACE | inside } else { PLACE } | W::MASK_ADD).ok()?, place.to_owned())))
}

/// Waits for files, also for those that don't exist yet.
pub struct Watch {
    inotify: Async<OwnedFd>,
    files: Vec<PathBuf>,
    what: W,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Folders with files, and those above folders that don't exist
    folders: HashMap<i32, PathBuf>,
    /// Files that changed, and that nobody has heard about
    changed: BTreeSet<usize>,
}

impl Watch {
    /// Notices when somebody has finished writing.
    pub fn new(files: &[PathBuf]) -> Result<Self> { Self::with(files, W::CLOSE_WRITE | W::MOVED_TO | W::DELETE | W::MOVED_FROM) }

    /// Nobody writes into a link. It is made anew.
    pub fn links(files: &[PathBuf]) -> Result<Self> { Self::with(files, W::CREATE | W::DELETE | W::MOVED_TO | W::MOVED_FROM) }

    fn with(files: &[PathBuf], what: W) -> Result<Self> {
        for folder in files.iter().filter_map(|f| f.parent()) {
            fs::create_dir_all(folder)?;
        }
        let new = Self { inotify: new_inotify()?, files: files.to_vec(), what, state: Mutex::default() };
        new.look(&mut new.state());
        Ok(new)
    }

    fn state(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(PoisonError::into_inner) }

    /// Watches all folders that are there now. Gives those that weren't watched before.
    fn look(&self, state: &mut State) -> Vec<PathBuf> {
        let all: BTreeSet<_> = self.files.iter().filter_map(|f| f.parent()).collect();
        all.into_iter().filter(|folder| {
            let found = watch(&self.inotify, folder, self.what);
            found.is_some_and(|(id, place)| place == *folder && state.folders.insert(id, place).is_none_or(|old| old != *folder))
        }).map(Path::to_owned).collect()
    }

    fn read(&self) -> Result<()> {
        let mut state = self.state();
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut events = inotify::Reader::new(self.inotify.get_ref(), &mut buffer);
        let mut is_new = false;
        loop {
            let event = match events.next() {
                Ok(event) => event,
                Err(rustix::io::Errno::AGAIN) => break,
                Err(e) => return Err(e.into()),
            };
            let (id, what) = (event.wd(), event.events());
            if what.contains(ReadFlags::QUEUE_OVERFLOW) {
                state.changed.extend(0..self.files.len());
            }
            if is(what, W::MOVE_SELF) {
                // It's still watched, wherever it is now.
                let _ = inotify::remove_watch(self.inotify.get_ref(), id);
            }
            is_new |= is(what, PLACE);
            let Some(folder) = (if is(what, W::MOVE_SELF | W::DELETE_SELF) { state.folders.remove(&id) } else { state.folders.get(&id).cloned() }) else { continue };
            if is(what, self.what) && let Some(name) = event.file_name() {
                let file = folder.join(OsStr::from_bytes(name.to_bytes()));
                state.changed.extend(self.files.iter().position(|f| *f == file));
            }
        }
        if is_new {
            for folder in self.look(&mut state) {
                state.changed.extend((0..).zip(&self.files).filter(|(_, f)| f.parent() == Some(&folder)).map(|(i, _)| i));
            }
        }
        Ok(())
    }

    /// The number of the file that changed.
    pub async fn next(&self) -> Result<usize> {
        loop {
            if self.state().changed.is_empty() {
                self.read()?;
            }
            let first = self.state().changed.pop_first();
            if let Some(first) = first {
                return Ok(first);
            }
            self.inotify.readable().await?;
        }
    }
}

/// Folders in which something can change, also those that don't exist yet. `T` says what each of them is for.
pub struct Folders<T> {
    inotify: Async<OwnedFd>,
    /// Without anything, it is a folder above one that doesn't exist yet.
    known: HashMap<i32, (PathBuf, Option<T>)>,
}

impl<T: Copy + PartialEq> Folders<T> {
    pub fn new() -> Result<Self> {
        Ok(Self { inotify: new_inotify()?, known: HashMap::new() })
    }

    /// Watches this folder, or the closest one above it that exists. Says whether it's there.
    pub fn add(&mut self, folder: &Path, what: T) -> bool {
        // Once a file is written is enough.
        let Some((id, place)) = watch(&self.inotify, folder, W::DELETE | W::MOVED_FROM | W::ATTRIB | W::CLOSE_WRITE) else { return false };
        let is_there = place == folder;
        let entry = self.known.entry(id).or_insert((place, None));
        if is_there {
            *entry = (folder.into(), Some(what));
        }
        is_there
    }

    /// What was here is somewhere else now, with everything inside. Something else can already be in its place.
    fn forget(&mut self, place: &Path) {
        let inside: Vec<_> = self.known.iter().filter(|(_, (p, _))| p.starts_with(place)).map(|(id, (p, _))| (*id, p.clone())).collect();
        for (id, place) in inside {
            let now = inotify::add_watch(self.inotify.get_ref(), &place, PLACE | W::MASK_ADD).ok();
            if now == Some(id) {
                continue;
            }
            let _ = inotify::remove_watch(self.inotify.get_ref(), id);
            if let Some((place, Some(what))) = self.known.remove(&id) && now.is_some() {
                self.add(&place, what);
            }
        }
    }

    /// Also everything inside. False if it isn't there.
    pub fn add_all(&mut self, folder: &Path, what: T) -> bool {
        let is_there = self.add(folder, what);
        for inside in fs::read_dir(folder).into_iter().flatten().flatten() {
            if inside.file_type().is_ok_and(|t| t.is_dir()) {
                self.add_all(&inside.path(), what);
            }
        }
        is_there
    }

    /// Waits until something has happened. It may be that only a folder has come that was waited for: `read` says.
    pub async fn wait(&self) -> Result<()> { Ok(self.inotify.readable().await?) }

    /// Everything that happened so far, as what it means.
    pub fn read(&mut self) -> Result<Vec<T>> {
        let (mut found, mut moved) = (Vec::new(), Vec::new());
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut events = inotify::Reader::new(self.inotify.get_ref(), &mut buffer);
        loop {
            match events.next() {
                Ok(event) => {
                    let known = if event.events().contains(ReadFlags::IGNORED) { self.known.remove(&event.wd()) } else { self.known.get(&event.wd()).cloned() };
                    let Some((place, what)) = known else { continue };
                    found.extend(what.filter(|w| !found.contains(w)));
                    if is(event.events(), W::MOVE_SELF) {
                        moved.push(place);
                    }
                }
                Err(rustix::io::Errno::AGAIN) => break,
                Err(e) => return Err(e.into()),
            }
        }
        for place in moved {
            self.forget(&place);
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::{block_on, poll_once};

    #[test]
    fn nothing_gets_lost() {
        let folder = std::env::temp_dir().join(format!("watch-{}", std::process::id()));
        let files = ["a", "b", "c"].map(|f| folder.join(f));
        let watch = Watch::new(&files).unwrap();
        // All before anybody looks
        for file in ["c", "other", "a", "c", "b"] {
            fs::write(folder.join(file), "x").unwrap();
        }
        let next = || block_on(poll_once(watch.next())).map(Result::unwrap);
        assert_eq!([next(), next(), next(), next()], [Some(0), Some(1), Some(2), None]);
        fs::write(&files[1], "y").unwrap();
        assert_eq!([next(), next()], [Some(1), None]);
        fs::remove_file(&files[1]).unwrap();
        assert_eq!(next(), Some(1));
        let old = folder.with_extension("old");
        fs::rename(&folder, &old).unwrap();
        fs::create_dir(&folder).unwrap();
        while next().is_some() {}
        fs::write(&files[2], "z").unwrap();
        assert_eq!(next(), Some(2));
        fs::remove_dir_all(old).unwrap();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn moved_away() -> Result<()> {
        let folder = std::env::temp_dir().join(format!("moved-{}", std::process::id()));
        let old = folder.with_extension("old");
        fs::create_dir_all(folder.join("inside"))?;
        let mut folders = Folders::new()?;
        folders.add_all(&folder, 1);
        fs::rename(&folder, &old)?;
        // What comes in its place before anybody has heard of that is watched.
        fs::create_dir(&folder)?;
        folders.add_all(&folder, 1);
        folders.read()?;
        fs::write(old.join("inside/file"), "x")?;
        assert!(folders.read()?.is_empty());
        fs::write(folder.join("file"), "x")?;
        assert_eq!(folders.read()?, [1]);
        fs::remove_dir_all(old)?;
        fs::remove_dir_all(folder)?;
        Ok(())
    }
}
