// SPDX-FileCopyrightText: 2017 Elvis Angelaccio <elvis.angelaccio@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! Files from the network that are open in a program that only knows local ones. KDE's `kioexec` has made a copy. When the
//! program saves that, it goes back to where it came from, if the user wants that.
use saphirre_kde::plain::plain;
use anyhow::{Result, ensure};
use async_io::Timer;
use futures_lite::future;
use saphirre_kde::ask::{Ask, Window};
use saphirre_kde::service;
use saphirre_kde::text::Texts;
use saphirre_kde::watch::Folders;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use zbus::{Connection, interface};

pub const PATH: &str = "/modules/kioexecd";
pub const NAME: &str = "org.kde.kioexecd6";
/// Many programs write a file in several steps, or put a new one in its place.
const CALM: Duration = Duration::from_millis(500);
/// How long a file can be away before nobody needs it any more
const AWAY: Duration = Duration::from_secs(30);
const LONG: Duration = Duration::from_secs(24 * 60 * 60);

/// When it was written last, how large it is, and which one it is
type Look = Option<(i64, i64, u64, u64)>;

fn look(file: &Path) -> Look { fs::metadata(file).ok().map(|m| (m.mtime(), m.mtime_nsec(), m.size(), m.ino())) }

#[derive(Clone)]
pub struct Uploads {
    bus: Connection,
    /// How each copy looks if there is nothing to do: as on the other computer, or as the user doesn't want it there
    copies: Arc<Mutex<BTreeMap<PathBuf, Look>>>,
}

/// Anybody can name any file, but only copies that `kioexec` has made can go away.
fn is_copy(file: &Path) -> bool {
    let mut above = file.ancestors().skip(2).filter_map(|p| p.file_name());
    file.is_absolute() && above.next().is_some_and(|n| n == "krun") && above.next().is_some_and(|n| n == "kioexec")
}

fn remove(file: &Path) {
    if is_copy(file) {
        let _ = fs::remove_file(file);
        // Only if there is nothing else in it
        let _ = file.parent().map(fs::remove_dir);
    }
}

/// An address without the password that may be in it
fn shown(address: &str) -> String {
    let Some((scheme, rest)) = address.split_once("://") else { return address.into() };
    let end = rest.find('/').unwrap_or(rest.len());
    match rest[..end].rsplit_once('@') {
        Some((user, host)) => format!("{scheme}://{}@{host}{}", user.split(':').next().unwrap_or_default(), &rest[end..]),
        None => address.into(),
    }
}

impl Uploads {
    pub fn new(bus: &Connection) -> Self { Self { bus: bus.clone(), copies: Arc::default() } }

    fn copies(&self) -> MutexGuard<'_, BTreeMap<PathBuf, Look>> { self.copies.lock().unwrap_or_else(PoisonError::into_inner) }

    fn settle(&self, file: &Path, look: Look) {
        if let Some(settled) = self.copies().get_mut(file) {
            *settled = look;
        }
    }

    /// True if there is nothing more to do for this one.
    async fn offer(&self, file: &Path, to: &str) -> Result<bool> {
        let texts = Texts::load("kio6");
        let ask = Ask {
            title: texts.get("", "File Changed"),
            text: plain(&texts.get("@info", "The file <filename>%1</filename><nl/>has been modified. Do you want to upload the changes?")).replace("%1", &shown(to)),
            icon: "document-save".into(),
            yes: texts.get("", "Upload"),
            no: texts.get("", "Do Not Upload"),
            ..Ask::default()
        };
        if Window::open(&ask, None).await?.reply().await.is_none() {
            return Ok(true);
        }
        let mut command = Command::new("kioclient");
        // It shows how far it is, and what goes wrong. The user has said that the old one can go.
        command.args(["--overwrite", "copy"]).arg(format!("file://{}", encoded(file))).arg(to);
        Ok(service::wait(command, LONG).await?.success())
    }

    async fn follow(&self, file: &Path, to: &str) -> Result<()> {
        let mut folders = Folders::new()?;
        ensure!(file.parent().is_some_and(|f| folders.add(f, ())), "the folder isn't there");
        let mut seen = self.copies().get(file).copied().flatten();
        loop {
            let now = look(file);
            if now.is_none() {
                // Until it's back, or for good
                let late = async { Timer::after(AWAY).await; false };
                let back = async { folders.wait().await.is_ok() };
                if !future::or(back, late).await {
                    return Ok(());
                }
                folders.read()?;
                continue;
            }
            if now == seen {
                folders.wait().await?;
                folders.read()?;
                continue;
            }
            Timer::after(CALM).await;
            folders.read()?;
            if look(file) != now {
                continue;
            }
            seen = now;
            if self.offer(file, to).await? {
                self.settle(file, now);
            }
        }
    }

    /// At the end, only copies stay that have something in them that isn't anywhere else.
    pub fn end(&self) {
        for (file, settled) in std::mem::take(&mut *self.copies()) {
            if look(&file) == settled {
                remove(&file);
            }
        }
    }
}

fn encoded(file: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    file.as_os_str().as_bytes().iter().map(|b| if b.is_ascii_alphanumeric() || b"/-._~".contains(b) { char::from(*b).to_string() } else { format!("%{b:02X}") }).collect()
}

#[interface(name = "org.kde.KIOExecd")]
impl Uploads {
    #[zbus(name = "watch")]
    fn watch(&self, path: String, dest_url: String) {
        let file = PathBuf::from(path);
        if self.copies().contains_key(&file) {
            return;
        }
        self.copies().insert(file.clone(), look(&file));
        let me = self.clone();
        self.bus.executor().spawn(async move {
            if let Err(e) = me.follow(&file, &dest_url).await {
                eprintln!("nobody looks after {}: {e:#}", file.display());
            }
            // The file has gone, or something doesn't work. Then what is there stays.
            if me.copies().remove(&file).is_some() && look(&file).is_none() {
                remove(&file);
            }
        }, "a copy of a file").detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_copies_go() {
        assert!(is_copy(Path::new("/home/a/.cache/kioexec/krun/12_0/a.txt")));
        for other in ["/home/a/a.txt", "/home/a/.cache/kioexec/krun/a.txt", "krun/1/a", "/a", "/home/a/krun/1/a.txt"] {
            assert!(!is_copy(Path::new(other)), "{other}");
        }
    }

    #[test]
    fn addresses() {
        assert_eq!(shown("sftp://a:secret@host/x@y"), "sftp://a@host/x@y");
        assert_eq!(shown("ftp://host/a"), "ftp://host/a");
        assert_eq!(encoded(Path::new("/a b/ü#?")), "/a%20b/%C3%BC%23%3F");
    }
}
