// SPDX-FileCopyrightText: 2004 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2008 Tobias Koenig <tokoe@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Tells file managers when something else changed the trash or the list of network folders. They show both under names
//! of their own, `trash:/` and `remote:/`, so they can't watch them like other folders.
use anyhow::{Context, Result, bail};
use async_channel::Receiver;
use async_io::Timer;
use futures_lite::future;
use rustix::event::{PollFd, PollFlags, poll};
use rustix::fs::Access;
use saphirre_kde::mime::data_folders;
use saphirre_kde::watch;
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File};
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use zbus::Connection;

const MOUNTS: &str = "/proc/self/mountinfo";
const STICKY: u32 = 0o1000;
/// Emptying the trash is thousands of changes. Once each time is enough.
const PAUSE: Duration = Duration::from_millis(200);
/// Encrypted folders that people open. Other file systems of this kind can be on another computer.
const ENCRYPTED: [&str; 3] = ["fuse.gocryptfs", "fuse.encfs", "fuse.cryfs"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Trash,
    Network,
}

/// Where local disks are in the folder tree.
fn local_disks(mounts: &[u8]) -> Vec<PathBuf> {
    let one = |line: &[u8]| {
        let mut parts = line.split(|b| *b == b' ');
        let place = parts.nth(4)?;
        let mut after = parts.skip_while(|p| *p != b"-").skip(1);
        let (kind, device) = (after.next()?, after.next()?);
        let local = device.starts_with(b"/dev/") || kind == b"zfs" || ENCRYPTED.iter().any(|e| e.as_bytes() == kind);
        local.then(|| PathBuf::from(OsString::from_vec(unescape(place))))
    };
    mounts.split(|b| *b == b'\n').filter_map(one).collect()
}

/// Spaces and a few others are written as three octal digits.
fn unescape(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = text;
    while let [first, after @ ..] = rest {
        let code = after.get(..3).filter(|_| *first == b'\\').and_then(|c| u8::from_str_radix(str::from_utf8(c).ok()?, 8).ok());
        out.push(code.unwrap_or(*first));
        rest = if code.is_some() { &after[3..] } else { after };
    }
    out
}

/// Whether this is a folder, and not a link to one, in which people may delete.
fn is_ours(folder: &Path) -> bool { folder.symlink_metadata().is_ok_and(|m| m.is_dir()) && rustix::fs::access(folder, Access::WRITE_OK | Access::EXEC_OK).is_ok() }

/// Where the trash of a disk is, if it has one.
fn trash_of(disk: &Path, person: u32, home: Option<u64>) -> Option<PathBuf> {
    // One for everybody, if whoever looks after the computer made it.
    let shared = disk.join(".Trash");
    let safe = shared.symlink_metadata().is_ok_and(|m| m.is_dir() && m.mode() & STICKY != 0);
    let trash = safe.then(|| shared.join(person.to_string())).into_iter().chain([disk.join(format!(".Trash-{person}"))]).find(|t| is_ours(t))?;
    // The disk with people's own folders has the trash there, even if it is in the tree twice.
    let elsewhere = trash.metadata().is_ok_and(|m| Some(m.dev()) != home);
    Some(trash.join("files")).filter(|f| elsewhere && f.is_dir())
}

struct Folders {
    what: What,
    watched: watch::Folders<()>,
    data: PathBuf,
    person: u32,
    home: Option<u64>,
    there: Vec<PathBuf>,
}

impl Folders {
    fn new(what: What) -> Result<Self> {
        let data = data_folders().into_iter().next().context("no folder for data")?;
        if what == What::Trash {
            for folder in ["Trash/info", "Trash/files"] {
                DirBuilder::new().recursive(true).mode(0o700).create(data.join(folder)).with_context(|| format!("no trash in {}", data.display()))?;
            }
        }
        let home = std::env::home_dir().and_then(|h| Some(h.metadata().ok()?.dev()));
        Ok(Self { what, watched: watch::Folders::new()?, data, person: rustix::process::getuid().as_raw(), home, there: Vec::new() })
    }

    /// Looks which folders there are now. Says whether that is new.
    fn look(&mut self) -> bool {
        let mut folders = vec![self.data.join(if self.what == What::Trash { "Trash/files" } else { "remoteview" })];
        if self.what == What::Trash {
            for disk in local_disks(&fs::read(MOUNTS).unwrap_or_default()) {
                folders.extend(trash_of(&disk, self.person, self.home).filter(|t| !folders.contains(t)));
            }
        }
        folders.retain(|f| self.watched.add(f, ()));
        let is_new = folders != self.there;
        self.there = folders;
        is_new
    }
}

async fn tell(bus: &Connection, what: What) -> zbus::Result<()> {
    match what {
        What::Trash => bus.emit_signal(None::<&str>, "/", "org.kde.KDirNotify", "FilesChanged", &(["trash:/"].as_slice(),)).await,
        What::Network => bus.emit_signal(None::<&str>, "/", "org.kde.KDirNotify", "FilesAdded", &"remote:/").await,
    }
}

/// Something every time a disk comes or goes. It ends without the other thing.
fn disks() -> io::Result<(Receiver<()>, UnixStream)> {
    let file = File::open(MOUNTS)?;
    let ((sender, changes), (here, there)) = (async_channel::bounded(1), UnixStream::pair()?);
    thread::Builder::new().name("disks".into()).stack_size(64 * 1024).spawn(move || {
        loop {
            // Linux says it as something urgent about this file.
            let mut both = [PollFd::new(&file, PollFlags::PRI), PollFd::new(&there, PollFlags::IN)];
            match poll(&mut both, None) {
                Err(rustix::io::Errno::INTR) => {}
                Ok(_) if both[1].revents().is_empty() => _ = sender.try_send(()),
                _ => return,
            }
        }
    })?;
    Ok((changes, here))
}

async fn report(bus: Connection, what: What) -> Result<()> {
    let (disks, _here) = disks()?;
    let mut folders = Folders::new(what)?;
    folders.look();
    if what == What::Trash {
        tell(&bus, what).await?;
    }
    loop {
        let other = async { Ok::<_, anyhow::Error>(disks.recv().await?) };
        if let Err(e) = future::or(folders.watched.wait(), other).await {
            bail!("nothing to watch: {e:#}");
        }
        Timer::after(PAUSE).await;
        let has_changed = !folders.watched.read()?.is_empty();
        if folders.look() || has_changed {
            tell(&bus, what).await?;
        }
    }
}

pub fn trash(bus: Connection) -> impl Future<Output = Result<()>> { report(bus, What::Trash) }

pub fn network(bus: Connection) -> impl Future<Output = Result<()>> { report(bus, What::Network) }

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn disks() {
        let mounts = b"22 1 0:20 / /proc rw - proc proc rw\n\
            30 1 0:26 /@ / rw,noatime shared:1 - btrfs /dev/nvme0n1p2 rw\n\
            31 30 8:1 / /run/media/sam/My\\040Stick\\134 rw master:2 shared:9 - vfat /dev/sda1 rw\n\
            32 30 0:50 / /mnt/work rw - nfs4 server:/work rw\n\
            33 30 0:51 / /home/sam/Vault rw - fuse.gocryptfs /home/sam/.vault rw\n\
            34 30 0:52 / /tmp rw - tmpfs tmpfs rw\n";
        assert_eq!(local_disks(mounts), ["/", "/run/media/sam/My Stick\\", "/home/sam/Vault"].map(PathBuf::from));
        assert!(local_disks(b"30 1 0:26\n\n - x").is_empty());
    }

    #[test]
    fn trash() -> Result<()> {
        let disk = std::env::temp_dir().join(format!("saphirre-trash-{}", std::process::id()));
        let make = |folder: &str| fs::create_dir_all(disk.join(folder));
        let find = |home| trash_of(&disk, 7, home).map(|t| t.strip_prefix(&disk).map(Path::to_path_buf).unwrap_or_default());
        make(".Trash-7")?;
        assert_eq!(find(None), None);
        make(".Trash-7/files")?;
        assert_eq!(find(None), Some(".Trash-7/files".into()));
        assert_eq!(find(Some(disk.metadata()?.dev())), None);
        make(".Trash/7/files")?;
        assert_eq!(find(None), Some(".Trash-7/files".into()));
        fs::set_permissions(disk.join(".Trash"), fs::Permissions::from_mode(0o1777))?;
        assert_eq!(find(None), Some(".Trash/7/files".into()));
        // Somebody could lead people elsewhere with a link.
        fs::rename(disk.join(".Trash"), disk.join("other"))?;
        symlink("other", disk.join(".Trash"))?;
        assert_eq!(find(None), Some(".Trash-7/files".into()));
        fs::rename(disk.join(".Trash-7"), disk.join("own"))?;
        symlink("own", disk.join(".Trash-7"))?;
        assert_eq!(find(None), None);
        Ok(fs::remove_dir_all(&disk)?)
    }
}
