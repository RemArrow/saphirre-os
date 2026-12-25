// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notice when a file changes.
use anyhow::Result;
use async_io::Async;
use rustix::fs::inotify;
use std::ffi::OsString;
use std::fs;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

/// Waits for files, also for those that don't exist yet.
pub struct Watch {
    inotify: Async<OwnedFd>,
    files: Vec<(i32, OsString)>,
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
        Ok(Self { inotify: Async::new(inotify)?, files: known })
    }

    /// The number of the file that changed.
    pub async fn next(&self) -> Result<usize> {
        loop {
            let mut buffer = [MaybeUninit::uninit(); 4096];
            let mut found = None;
            {
                let mut events = inotify::Reader::new(self.inotify.get_ref(), &mut buffer);
                loop {
                    match events.next() {
                        Ok(event) => {
                            let name = event.file_name().map(|n| OsString::from_vec(n.to_bytes().to_vec()));
                            found = found.or(self.files.iter().position(|(id, file)| *id == event.wd() && Some(file) == name.as_ref()));
                            if events.is_buffer_empty() && found.is_some() {
                                break;
                            }
                        }
                        Err(rustix::io::Errno::AGAIN) => break,
                        Err(e) => return Err(e.into()),
                    }
                }
            }
            match found {
                Some(found) => return Ok(found),
                None => self.inotify.readable().await?,
            }
        }
    }
}
