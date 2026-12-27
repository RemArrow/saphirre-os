// SPDX-FileCopyrightText: 2008 Kristian Høgsberg
// SPDX-FileCopyrightText: 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Where programs connect to. The sockets are ours and not the compositor's, so they stay when it crashes.
use crate::files::{Directory, authority, directory, lock_text};
use crate::say;
use anyhow::{Context, Result, bail};
use rustix::fd::OwnedFd;
use rustix::fs::{FlockOperation, Mode, OFlags};
use rustix::io::Errno;
use rustix::net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use rustix::process::Pid;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const X_SOCKETS: &str = "/tmp/.X11-unix";

/// Files that go away with us
#[derive(Default)]
pub struct Files(pub Vec<PathBuf>);

impl Drop for Files {
    fn drop(&mut self) { self.0.iter().for_each(|f| _ = fs::remove_file(f)); }
}

/// The compositor gets it, so it stays open when that starts.
fn listen(address: &SocketAddrUnix, waiting: i32) -> rustix::io::Result<OwnedFd> {
    let socket = rustix::net::socket_with(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::empty(), None)?;
    rustix::net::bind(&socket, address)?;
    rustix::net::listen(&socket, waiting)?;
    Ok(socket)
}

/// Where programs of the desktop connect to
pub struct Wayland {
    pub name: String,
    /// They go before the lock does. After that, somebody else can have files with the same names.
    _files: Files,
    pub socket: OwnedFd,
    /// Whoever has the lock has the name.
    _lock: OwnedFd,
}

impl Wayland {
    pub fn new(folder: &Path) -> Result<Self> {
        for number in 1..=32 {
            let name = format!("wayland-{number}");
            let (path, lock_path) = (folder.join(&name), folder.join(format!("{name}.lock")));
            let open = || {
                let lock = rustix::fs::open(&lock_path, OFlags::CREATE | OFlags::CLOEXEC | OFlags::RDWR, Mode::from_raw_mode(0o660))?;
                rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
                Ok::<_, Errno>(lock)
            };
            let lock = match open() {
                Ok(lock) => lock,
                Err(e) => {
                    say(format_args!("{name} isn't free: {e}"));
                    continue;
                }
            };
            // Left over from somebody who couldn't tidy up
            let _ = fs::remove_file(&path);
            let files = Files(vec![path.clone(), lock_path]);
            let socket = listen(&SocketAddrUnix::new(&path)?, 128).with_context(|| format!("can't listen at {}", path.display()))?;
            return Ok(Self { name, _files: files, socket, _lock: lock });
        }
        bail!("no name for a socket is free in {}", folder.display())
    }
}

/// Where programs for X connect to. Xwayland only starts when there is one.
pub struct X {
    number: i32,
    pub sockets: [OwnedFd; 2],
    _files: Files,
}

/// Whether nobody else can have put something into the folder in place of ours
fn check(folder: &str) -> Result<()> {
    let about = fs::symlink_metadata(folder).with_context(|| format!("there is no {folder}"))?;
    match directory(about.mode(), about.uid(), rustix::process::getuid().as_raw()) {
        Directory::Fine => Ok(()),
        Directory::NoDirectory => bail!("{folder} isn't a folder"),
        Directory::Foreign => bail!("{folder} belongs to somebody else"),
        Directory::NotSticky => bail!("anybody can change what's in {folder}"),
    }
}

/// The lock of an X server has the number of its process inside.
fn lock(path: &Path) -> bool {
    for _ in 0..3 {
        if let Ok(mut file) = OpenOptions::new().write(true).create_new(true).open(path) {
            if file.write_all(&lock_text(std::process::id().into())).is_ok() {
                return true;
            }
            let _ = fs::remove_file(path);
            return false;
        }
        let owner = fs::read_to_string(path).ok().and_then(|t| t.trim().parse().ok()).filter(|p| *p > 0).and_then(Pid::from_raw);
        match owner.map(rustix::process::test_kill_process) {
            Some(Err(Errno::SRCH)) => _ = fs::remove_file(path),
            _ => return false,
        }
    }
    false
}

impl X {
    pub fn new() -> Result<Self> {
        check(X_SOCKETS)?;
        for number in 0..100 {
            let (path, lock_path) = (format!("{X_SOCKETS}/X{number}"), PathBuf::from(format!("/tmp/.X{number}-lock")));
            if !lock(&lock_path) {
                continue;
            }
            let files = Files(vec![path.clone().into(), lock_path]);
            // The lock says that it's ours.
            let _ = fs::remove_file(&path);
            // Programs in some sandboxes only see the one without a file.
            let open = || Ok::<_, Errno>([listen(&SocketAddrUnix::new(&path)?, 1)?, listen(&SocketAddrUnix::new_abstract_name(path.as_bytes())?, 1)?]);
            if let Ok(sockets) = open() {
                return Ok(Self { number, sockets, _files: files });
            }
        }
        bail!("no X server is free")
    }

    pub fn name(&self) -> String { format!(":{}", self.number) }
}

fn random<const N: usize>() -> rustix::io::Result<[u8; N]> {
    let mut all = [0; N];
    rustix::rand::getrandom(&mut all, rustix::rand::GetRandomFlags::empty())?;
    Ok(all)
}

/// Only who knows what's in this file may connect: the same secret for both of our X servers.
pub fn secret(folder: &Path, servers: &[X; 2]) -> Result<Files> {
    let host = rustix::system::uname().nodename().to_bytes().to_owned();
    let all = authority(&[servers[0].number, servers[1].number], &host, &random()?);
    let name: String = random::<6>()?.iter().map(|b| char::from(b"abcdefghijklmnopqrstuvwxyzABCDEF"[usize::from(b % 32)])).collect();
    let path = folder.join(format!("xauth_{name}"));
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
    let files = Files(vec![path]);
    file.write_all(&all)?;
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("facet-wrapper-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_first_free_name() {
        let folder = folder("names");
        // Somebody has crashed.
        fs::write(folder.join("wayland-1"), "").unwrap();
        fs::write(folder.join("wayland-1.lock"), "").unwrap();
        let [first, second] = [(); 2].map(|()| Wayland::new(&folder).unwrap());
        assert_eq!([&*first.name, &*second.name], ["wayland-1", "wayland-2"]);
        std::os::unix::net::UnixStream::connect(folder.join("wayland-1")).unwrap();
        drop(first);
        assert!(!folder.join("wayland-1").exists() && !folder.join("wayland-1.lock").exists() && folder.join("wayland-2").exists());
        assert_eq!(Wayland::new(&folder).unwrap().name, "wayland-1");
        drop(second);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        assert!(Wayland::new(&folder.join("nowhere")).is_err());
        assert!(Wayland::new(&folder.join("x".repeat(120))).is_err());
        fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn who_has_an_x_server() {
        let folder = folder("locks");
        let path = folder.join(".X7-lock");
        assert!(lock(&path));
        assert_eq!(fs::read_to_string(&path).unwrap(), format!("{:10}\n", std::process::id()));
        assert!(!lock(&path), "we have it");
        for (text, is_free) in [("  99999999\n", true), ("1\n", false), ("nonsense", false), ("", false), ("0", false), ("-99999999", false)] {
            fs::write(&path, text).unwrap();
            assert_eq!(lock(&path), is_free, "{text}");
        }
        assert!(!lock(&folder.join("nowhere/.X7-lock")));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_folder_for_x() {
        use std::os::unix::fs::PermissionsExt;
        let folder = folder("sticky");
        let name = folder.to_str().unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(check(name).is_err());
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o1777)).unwrap();
        assert!(check(name).is_ok());
        let link = folder.join("link");
        std::os::unix::fs::symlink(&folder, &link).unwrap();
        assert!(check(link.to_str().unwrap()).is_err());
        fs::remove_dir_all(&folder).unwrap();
        assert!(check(name).is_err());
    }

    #[test]
    fn the_same_secret_for_both() {
        let all = authority(&[0, 12], b"pc", &[7; 16]);
        let one = |family: [u8; 2], host: &[u8], number: &[u8]| {
            let mut all = family.to_vec();
            for part in [host, number, b"MIT-MAGIC-COOKIE-1", &[7; 16]] {
                all.extend([0, part.len() as u8]);
                all.extend(part);
            }
            all
        };
        assert_eq!(all, [one([1, 0], b"pc", b"0"), one([255, 255], b"", b"0"), one([1, 0], b"pc", b"12"), one([255, 255], b"", b"12")].concat());
    }
}
