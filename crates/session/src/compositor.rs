// SPDX-FileCopyrightText: 2008 Kristian Høgsberg
// SPDX-FileCopyrightText: 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Keeps the compositor alive, in place of KDE's `kwin_wayland_wrapper`. The sockets that programs connect to are ours, so
//! those that know how to do that wait for the next compositor if this one crashes.
use crate::desktop;
use crate::environment::Environment;
use anyhow::{Context, Result, bail, ensure};
use rustix::fd::{AsRawFd, OwnedFd};
use rustix::fs::{FlockOperation, Mode, OFlags};
use rustix::io::Errno;
use rustix::net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use rustix::process::{Pid, PidfdFlags, Signal};
use saphirre_kde::service;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

const PROGRAM: &str = "kwin_wayland";
const NAME: &str = "org.kde.KWinWrapper";
/// It ends like this if somebody wants another one, for example after an update.
const AGAIN: i32 = 133;
/// Then something is wrong for good.
const CRASHES: u32 = 10;
/// Whoever has worked this long has nothing to do with the crashes before.
const STEADY: Duration = Duration::from_secs(10 * 60);
/// How long it can take to end, and again how long after that is certain to work
const PATIENCE: Duration = Duration::from_secs(15);
const X_SOCKETS: &str = "/tmp/.X11-unix";

/// Files that go away with us
#[derive(Default)]
struct Files(Vec<PathBuf>);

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
struct Wayland {
    name: String,
    socket: OwnedFd,
    /// Whoever has the lock has the name.
    _lock: OwnedFd,
    _files: Files,
}

impl Wayland {
    fn new(folder: &Path) -> Result<Self> {
        for number in 1..=32 {
            let name = format!("wayland-{number}");
            let (path, lock_path) = (folder.join(&name), folder.join(format!("{name}.lock")));
            let open = || {
                let lock = rustix::fs::open(&lock_path, OFlags::CREATE | OFlags::CLOEXEC | OFlags::RDWR, Mode::from_raw_mode(0o660))?;
                rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
                Ok::<_, Errno>(lock)
            };
            let Ok(lock) = open().inspect_err(|e| eprintln!("{name} isn't free: {e}")) else { continue };
            // Left over from somebody who couldn't tidy up
            let _ = fs::remove_file(&path);
            let files = Files(vec![path.clone(), lock_path]);
            let socket = listen(&SocketAddrUnix::new(&path)?, 128).with_context(|| format!("can't listen at {}", path.display()))?;
            return Ok(Self { name, socket, _lock: lock, _files: files });
        }
        bail!("there are too many compositors")
    }
}

/// Where programs for X connect to. Xwayland only starts when there is one.
struct X {
    number: u32,
    sockets: [OwnedFd; 2],
    _files: Files,
}

/// Whether nobody else can have put something into the folder in place of ours
fn check_folder() -> Result<()> {
    let folder = fs::symlink_metadata(X_SOCKETS).with_context(|| format!("there is no {X_SOCKETS}"))?;
    ensure!(folder.is_dir(), "{X_SOCKETS} isn't a folder");
    ensure!(folder.uid() == 0 || folder.uid() == rustix::process::getuid().as_raw(), "{X_SOCKETS} belongs to somebody else");
    ensure!(folder.mode() & 0o1000 != 0, "anybody can change what's in {X_SOCKETS}");
    Ok(())
}

/// The lock of an X server has the number of its process inside.
fn lock(path: &Path) -> bool {
    for _ in 0..3 {
        if let Ok(mut file) = OpenOptions::new().write(true).create_new(true).open(path) {
            if writeln!(file, "{:10}", std::process::id()).is_ok() {
                return true;
            }
            let _ = fs::remove_file(path);
            return false;
        }
        let owner = fs::read_to_string(path).ok().and_then(|t| Pid::from_raw(t.trim().parse().ok()?));
        match owner.map(rustix::process::test_kill_process) {
            Some(Err(Errno::SRCH)) => _ = fs::remove_file(path),
            _ => return false,
        }
    }
    false
}

impl X {
    fn new() -> Result<Self> {
        check_folder()?;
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

    fn name(&self) -> String { format!(":{}", self.number) }
}

/// Only who knows what's in this file may connect: the same secret for both of our X servers.
fn secret(folder: &Path, servers: &[X; 2]) -> Result<PathBuf> {
    let mut cookie = [0; 16];
    rustix::rand::getrandom(&mut cookie, rustix::rand::GetRandomFlags::empty())?;
    let host = rustix::system::uname().nodename().to_bytes().to_owned();
    let mut all = Vec::new();
    for x in servers {
        // This computer, and any
        for (family, address) in [(256u16, &*host), (65535, &[])] {
            all.extend(family.to_be_bytes());
            for part in [address, x.number.to_string().as_bytes(), b"MIT-MAGIC-COOKIE-1", &cookie] {
                all.extend(u16::try_from(part.len())?.to_be_bytes());
                all.extend(part);
            }
        }
    }
    let name: String = {
        let mut random = [0; 6];
        rustix::rand::getrandom(&mut random, rustix::rand::GetRandomFlags::empty())?;
        random.iter().map(|b: &u8| char::from(b"abcdefghijklmnopqrstuvwxyzABCDEF"[usize::from(b % 32)])).collect()
    };
    let path = folder.join(format!("xauth_{name}"));
    OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?.write_all(&all)?;
    Ok(path)
}

enum Event {
    /// The compositor with this number has ended.
    Over(u32, ExitStatus),
    Quit,
    /// It hangs, says systemd.
    Restart,
}

/// The compositor that runs now
struct Running {
    number: u32,
    process: OwnedFd,
    since: Instant,
}

struct Keeper {
    arguments: Vec<String>,
    crashes: u32,
    events: Receiver<Event>,
    tx: Sender<Event>,
}

impl Keeper {
    fn start(&self, number: u32) -> Result<Running> {
        let mut command = Command::new(PROGRAM);
        command.args(&self.arguments).stdin(Stdio::null());
        if number > 0 {
            command.env("KWIN_RESTART_COUNT", self.crashes.to_string());
        }
        let mut child = command.spawn().context("there is no compositor")?;
        let process = rustix::process::pidfd_open(Pid::from_child(&child), PidfdFlags::empty())?;
        let tx = self.tx.clone();
        thread::spawn(move || {
            if let Ok(status) = child.wait() {
                let _ = tx.send(Event::Over(number, status));
            }
        });
        Ok(Running { number, process, since: Instant::now() })
    }

    /// Ends the compositor. Whatever else happens in the meantime isn't important.
    fn end(&self, running: &Running) {
        for signal in [Signal::TERM, Signal::KILL] {
            let _ = rustix::process::pidfd_send_signal(&running.process, signal);
            let start = Instant::now();
            while let Ok(event) = self.events.recv_timeout(PATIENCE.saturating_sub(start.elapsed())) {
                if matches!(event, Event::Over(number, _) if number == running.number) {
                    return;
                }
            }
        }
    }

    /// Until it ends by itself. If somebody wants it to end, it's still there.
    fn keep(&mut self) -> Result<Option<Running>> {
        let mut running = self.start(0)?;
        loop {
            match self.events.recv()? {
                Event::Over(number, _) if number != running.number => continue,
                Event::Over(_, status) => {
                    match status.code() {
                        Some(0) => return Ok(None),
                        Some(AGAIN) => self.crashes = 0,
                        _ if running.since.elapsed() > STEADY => self.crashes = 1,
                        _ => self.crashes += 1,
                    }
                    eprintln!("saphirre-session: the compositor has ended: {status}");
                    ensure!(self.crashes <= CRASHES, "the compositor doesn't work");
                }
                Event::Quit => return Ok(Some(running)),
                Event::Restart => self.end(&running),
            }
            running = self.start(running.number + 1)?;
        }
    }
}

/// Everybody who starts programs hears where the compositor is. With that, we have our name, and the desktop goes on.
fn tell(all: &Environment) -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, async {
            desktop::tell(&bus, all).await?;
            // Nobody can ask us for anything, but everybody gets an answer.
            bus.object_server();
            bus.request_name(NAME).await?;
            // The name goes away with us.
            std::future::pending().await
        }).await
    })
}

pub fn run(arguments: &[&str]) -> Result<()> {
    use signal_hook::consts::{SIGHUP, SIGTERM};
    let (tx, events) = channel();
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGHUP])?;
    let signal = tx.clone();
    thread::spawn(move || signals.forever().for_each(|s| _ = signal.send(if s == SIGHUP { Event::Restart } else { Event::Quit })));

    let folder = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).context("there is no folder for sockets")?;
    let wayland = Wayland::new(&folder)?;
    let mut all = Environment::default();
    all.set("WAYLAND_DISPLAY", &wayland.name);
    let mut to_program = vec!["--wayland-fd".to_owned(), wayland.socket.as_raw_fd().to_string(), "--socket".into(), wayland.name.clone()];
    // The second one is only for programs that prepare the first one.
    let servers = arguments.contains(&"--xwayland").then(|| Ok([X::new()?, X::new()?]));
    let servers = servers.transpose().unwrap_or_else(|e: anyhow::Error| {
        eprintln!("saphirre-session: programs for X don't work: {e:#}");
        None
    });
    let mut files = Files::default();
    if let Some(both @ [x, first]) = &servers {
        let mut add = |name: &str, value: String| to_program.extend([name.to_owned(), value]);
        x.sockets.iter().for_each(|s| add("--xwayland-fd", s.as_raw_fd().to_string()));
        add("--xwayland-display", x.name());
        add("--xwayland-initfd", first.sockets[1].as_raw_fd().to_string());
        add("--xwayland-init-display", first.name());
        all.set("DISPLAY", x.name());
        if std::env::var_os("KWIN_WAYLAND_NO_XAUTHORITY").is_none() {
            match secret(&folder, both) {
                Ok(path) => {
                    add("--xwayland-xauthority", path.to_string_lossy().into());
                    all.set("XAUTHORITY", path.to_string_lossy());
                    files.0.push(path);
                }
                Err(e) => eprintln!("saphirre-session: every user can connect to X: {e:#}"),
            }
        }
    }
    to_program.extend(arguments.iter().map(|&a| a.to_owned()));

    thread::spawn(move || tell(&all).inspect_err(|e| eprintln!("saphirre-session: nobody knows about the compositor: {e:#}")));
    let mut keeper = Keeper { arguments: to_program, crashes: 0, events, tx };
    if let Some(last) = keeper.keep()? {
        // Programs would wait for the next one.
        drop(wayland);
        keeper.end(&last);
    }
    Ok(())
}
