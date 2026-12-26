// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notice when a file or a folder changes.
use anyhow::Result;
use async_io::Async;
use rustix::fs::inotify;
use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Waits for files, also for those that don't exist yet.
pub struct Watch {
    inotify: Async<OwnedFd>,
    files: Vec<(i32, OsString)>,
    /// Those that changed, and that nobody has heard about.
    changed: Mutex<BTreeSet<usize>>,
}

impl Watch {
    /// Notices when somebody has finished writing.
    pub fn new(files: &[PathBuf]) -> Result<Self> { Self::with(files, inotify::WatchFlags::CLOSE_WRITE | inotify::WatchFlags::MOVED_TO) }

    /// Nobody writes into a link. It is made anew.
    pub fn links(files: &[PathBuf]) -> Result<Self> { Self::with(files, inotify::WatchFlags::CREATE | inotify::WatchFlags::DELETE | inotify::WatchFlags::MOVED_TO) }

    fn with(files: &[PathBuf], what: inotify::WatchFlags) -> Result<Self> {
        let inotify = inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)?;
        let mut known = Vec::new();
        for file in files {
            if let (Some(folder), Some(name)) = (file.parent(), file.file_name()) {
                fs::create_dir_all(folder)?;
                known.push((inotify::add_watch(&inotify, folder, what)?, name.to_owned()));
            }
        }
        Ok(Self { inotify: Async::new(inotify)?, files: known, changed: Mutex::default() })
    }

    /// The number of the file that changed.
    pub async fn next(&self) -> Result<usize> {
        loop {
            let first = self.changed.lock().unwrap_or_else(PoisonError::into_inner).pop_first();
            if let Some(first) = first {
                return Ok(first);
            }
            let mut buffer = [MaybeUninit::uninit(); 4096];
            let mut found = BTreeSet::new();
            {
                let mut events = inotify::Reader::new(self.inotify.get_ref(), &mut buffer);
                loop {
                    match events.next() {
                        Ok(event) => {
                            let name = event.file_name().map(|n| OsString::from_vec(n.to_bytes().to_vec()));
                            found.extend(self.files.iter().position(|(id, file)| *id == event.wd() && Some(file) == name.as_ref()));
                            if events.is_buffer_empty() && !found.is_empty() {
                                break;
                            }
                        }
                        Err(rustix::io::Errno::AGAIN) => break,
                        Err(e) => return Err(e.into()),
                    }
                }
            }
            if found.is_empty() {
                self.inotify.readable().await?;
            }
            self.changed.lock().unwrap_or_else(PoisonError::into_inner).extend(found);
        }
    }
}

/// Folders in which something can change, also those that don't exist yet. `T` says what each of them is for.
pub struct Folders<T> {
    inotify: Async<OwnedFd>,
    /// What each number stands for. Without anything, it is a folder above one that doesn't exist yet.
    known: HashMap<i32, Option<T>>,
}

impl<T: Copy + PartialEq> Folders<T> {
    pub fn new() -> Result<Self> {
        let inotify = Async::new(inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)?)?;
        Ok(Self { inotify, known: HashMap::new() })
    }

    /// Watches this folder, or the closest one above it that exists. Says whether it's there.
    pub fn add(&mut self, folder: &Path, what: T) -> bool {
        use inotify::WatchFlags as W;
        let coming = W::CREATE | W::MOVED_TO | W::DELETE_SELF | W::MOVE_SELF | W::ONLYDIR;
        // Once a file is written is enough.
        let inside = W::DELETE | W::MOVED_FROM | W::ATTRIB | W::CLOSE_WRITE;
        for (above, place) in folder.ancestors().enumerate() {
            // One folder can be above several. Don't forget what is waited for already.
            let flags = if above == 0 { coming | inside } else { coming | W::MASK_ADD };
            if let Ok(id) = inotify::add_watch(self.inotify.get_ref(), place, flags) {
                let entry = self.known.entry(id).or_default();
                if above == 0 {
                    *entry = Some(what);
                }
                return above == 0;
            }
        }
        false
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
        let mut found = Vec::new();
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut events = inotify::Reader::new(self.inotify.get_ref(), &mut buffer);
        loop {
            match events.next() {
                Ok(event) => {
                    let what = if event.events().contains(inotify::ReadFlags::IGNORED) { self.known.remove(&event.wd()).flatten() } else { self.known.get(&event.wd()).copied().flatten() };
                    found.extend(what.filter(|w| !found.contains(w)));
                }
                Err(rustix::io::Errno::AGAIN) => return Ok(found),
                Err(e) => return Err(e.into()),
            }
        }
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
        fs::remove_dir_all(folder).unwrap();
    }
}
