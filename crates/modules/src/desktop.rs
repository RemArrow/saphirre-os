// SPDX-FileCopyrightText: 2008-2009 Fredrik Höglund <fredrik@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! Files on the desktop come and go, and the trash there is full or empty: its folder has another address than on the disk.
use crate::host::Ready;
use crate::shown;
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Timer;
use futures_lite::future;
use saphirre_kde::config::{Config, user_folder};
use saphirre_kde::service::Offer;
use saphirre_kde::watch::{Folders, Watch};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs};
use zbus::{Connection, interface};

/// Unpacking an archive makes many files.
const PAUSE: Duration = Duration::from_millis(50);

struct Desktop {
    wanted: Sender<PathBuf>,
}

#[interface(name = "org.kde.DesktopNotifier")]
impl Desktop {
    /// A folder on the desktop that somebody has opened
    #[zbus(name = "watchDir")]
    async fn watch_dir(&self, path: String) { let _ = self.wanted.send(path.into()).await; }
}

/// Where the desktop's files are. The user can move them.
fn place(dirs: &str, home: &Path) -> PathBuf {
    let line = dirs.lines().filter_map(|l| l.trim().strip_prefix("XDG_DESKTOP_DIR=")).next_back();
    let value = line.map(|v| v.trim_matches('"')).filter(|v| !v.is_empty());
    match value.map(|v| v.strip_prefix("$HOME").ok_or(v)) {
        Some(Ok(inside)) => home.join(inside.trim_matches('/')),
        Some(Err(other)) => other.into(),
        None => home.join("Desktop"),
    }
}

fn current(dirs: &Path) -> Option<PathBuf> { Some(place(&fs::read_to_string(dirs).unwrap_or_default(), &env::home_dir()?)) }

/// How file managers call a folder on the desktop
fn address(folder: &Path, desktop: &Path) -> Option<String> {
    let inside = folder.strip_prefix(desktop).ok()?.to_string_lossy();
    Some(format!("desktop:/{}", shown::encoded(&inside)))
}

/// The files on the desktop that show the trash
fn trash(desktop: &Path) -> Vec<String> {
    let files = fs::read_dir(desktop).into_iter().flatten().flatten().map(|f| f.file_name().to_string_lossy().into_owned());
    // Nobody reads anything else that lies there: it can be large.
    let links = files.filter(|name| name.ends_with(".desktop")).filter(|name| {
        let file = Config::at(name, desktop.into(), Vec::new(), false);
        let is = |key, value| file.text("Desktop Entry", key).is_some_and(|v| v == value);
        is("Type", "Link") && is("URL", "trash:/")
    });
    links.map(|name| format!("desktop:/{}", shown::encoded(&name))).collect()
}

pub async fn run(bus: Connection, ready: Ready) -> Result<()> {
    let (wanted, wishes) = async_channel::bounded(16);
    let _own = Offer::new(&bus, "/modules/desktopnotifier", Desktop { wanted }).await?;
    let dirs = user_folder().join("user-dirs.dirs");
    let files = Watch::new(&[user_folder().join("trashrc"), dirs.clone()])?;
    let mut desktop = current(&dirs).context("no home")?;
    let (mut watched, mut open) = (Folders::new()?, vec![desktop.clone()]);
    drop(ready);
    enum News {
        Folder,
        File(usize),
        Wish(PathBuf),
    }
    loop {
        let before = open.len();
        open.retain(|f| *f == desktop || f.starts_with(&desktop) && f.is_dir());
        if open.len() != before {
            // Their numbers are others now.
            watched = Folders::new()?;
        }
        for (number, folder) in open.iter().enumerate() {
            watched.add(folder, number);
        }
        let folder = async { watched.wait().await.map(|()| News::Folder) };
        let file = async { files.next().await.map(News::File) };
        let wish = async { Ok(News::Wish(wishes.recv().await?)) };
        match future::or(folder, future::or(file, wish)).await? {
            News::Folder => {
                Timer::after(PAUSE).await;
                for number in watched.read()? {
                    if let Some(folder) = address(&open[number], &desktop) {
                        shown::look_again(&bus, &folder).await?;
                    }
                }
            }
            News::File(0) => {
                let trash = trash(&desktop);
                if !trash.is_empty() {
                    shown::changed(&bus, &trash).await?;
                }
            }
            News::File(_) => {
                let now = current(&dirs).context("no home")?;
                if now != desktop {
                    open = vec![now.clone()];
                    watched = Folders::new()?;
                    desktop = now;
                    shown::changed(&bus, &["desktop:/"]).await?;
                }
            }
            News::Wish(folder) => {
                if !open.contains(&folder) {
                    open.push(folder);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever would read this one gets no further.
    #[test]
    fn only_links_are_read() {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name);
        fs::write(path("Trash.desktop"), "[Desktop Entry]\nType=Link\nURL=trash:/\n").unwrap();
        fs::write(path("other.desktop"), "[Desktop Entry]\nType=Link\nURL=file:/\n").unwrap();
        assert!(std::process::Command::new("mkfifo").arg(path("large.iso")).status().unwrap().success());
        assert_eq!(trash(folder.path()), ["desktop:/Trash.desktop"]);
    }

    #[test]
    fn places() {
        let of = |dirs: &str| place(dirs, Path::new("/home/sam")).display().to_string();
        assert_eq!(of("# a\nXDG_DESKTOP_DIR=\"$HOME/Arbeits fläche/\"\nXDG_MUSIC_DIR=\"/m\""), "/home/sam/Arbeits fläche");
        assert_eq!([of("XDG_DESKTOP_DIR=\"/srv/desk\""), of(""), of("XDG_DESKTOP_DIR=\"$HOME\"")], ["/srv/desk", "/home/sam/Desktop", "/home/sam/"]);
        let desk = Path::new("/home/sam/Desktop");
        assert_eq!([desk, &desk.join("a b#")].map(|p| address(p, desk)), [Some("desktop:/".into()), Some("desktop:/a b%23".into())]);
        assert_eq!(address(Path::new("/tmp"), desk), None);
    }
}
