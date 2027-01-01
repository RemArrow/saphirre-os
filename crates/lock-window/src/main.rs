// SPDX-FileCopyrightText: 2011 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2023 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

mod auth;

use anyhow::{Context, Result, ensure};
use cxx_qt_lib::QGuiApplication;
use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use rustix::stdio::{dup2_stdout, stderr, stdout};
use saphirre_kde::config::Config;
use std::env;
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, AsRawFd, FromRawFd};
use std::time::{SystemTime, UNIX_EPOCH};
use auth::{select, start, stop, drop_answer, answer, received, unlocked, expired};

#[cxx_qt::bridge]
mod qt {
    enum Change { Chosen, State, Busy, Ready, Secret, Question, Info, Error, Delay, Failed, Success, Absent, Types, Clear, Answered }

    struct Order {
        shell: QString,
        wallpaper: QString,
        testing: bool,
        /// See `Options::delay`.
        grace: i32,
        signal_file: i32,
        /// One bit for each way to unlock
        enabled: u32,
        selected: i32,
        shows_prompt: bool,
    }

    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("saphirre-lock-window/src/kde.h");
        fn prepare();
        fn setup(order: &Order);
        fn changed(kind: i32, change: Change, value: u32, text: &QString);
        fn watch(kind: i32, fd: i32);
        fn retry(kind: i32, generation: u64, millis: i32);
    }

    extern "Rust" {
        fn select(kind: i32);
        fn start();
        fn stop(kind: i32);
        fn drop_answer();
        fn answer(kind: i32, bytes: &[u8]);
        fn received(kind: i32);
        fn expired(kind: i32, generation: u64);
        fn unlocked() -> bool;
    }
}

#[derive(Default, Debug)]
struct Options {
    testing: bool,
    shell: String,
    immediate: bool,
    grace: i32,
    no_lock: bool,
}

impl Options {
    fn parse(args: impl Iterator<Item = String>) -> Self {
        let mut options = Options::default();
        let mut args = args.peekable();
        while let Some(arg) = args.next() {
            let (key, value) = arg.split_once('=').map_or((arg.as_str(), None), |(k, v)| (k, Some(v)));
            let mut value = || value.map(String::from).or_else(|| args.next_if(|s| !s.starts_with("--"))).unwrap_or_default();
            match key {
                "--testing" => options.testing = true,
                "--shell" => options.shell = value(),
                "--immediateLock" => options.immediate = true,
                "--graceTime" => options.grace = value().trim().parse().unwrap_or(-1),
                "--nolock" => options.no_lock = true,
                "--" => break,
                _ => (),
            }
        }
        options
    }

    /// Zero locks now, negative means that the compositor handles user activity.
    fn delay(&self) -> i32 {
        if self.testing || self.immediate { 0 } else if self.no_lock { -1 } else { self.grace.max(0) }
    }

    fn shell(&self) -> String {
        if self.testing && !self.shell.is_empty() { return self.shell.clone(); }
        Config::open("plasmashellrc").text("Shell", "ShellPackage").filter(|s| !s.is_empty())
            .or_else(|| env::var("PLASMA_DEFAULT_SHELL").ok()).unwrap_or_else(|| "org.kde.plasma.desktop".into())
    }
}

fn asked_again(signals: &File) -> bool {
    use std::io::Read;
    let mut one = [0u8; size_of::<libc::signalfd_siginfo>()];
    let mut signals: &File = signals;
    // The descriptor does not block: an empty one says so at once.
    signals.read(&mut one).is_ok_and(|n| n == one.len())
}

fn signals() -> Result<File> {
    // Safety: block before Qt creates threads. A signal that arrives during setup waits in the descriptor.
    unsafe {
        let mut mask = std::mem::zeroed();
        libc::sigemptyset(&mut mask);
        libc::sigaddset(&mut mask, libc::SIGTERM);
        libc::sigaddset(&mut mask, libc::SIGUSR1);
        ensure!(libc::pthread_sigmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut()) == 0, "cannot block signals");
        let fd = libc::signalfd(-1, &mask, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK);
        ensure!(fd >= 0, "cannot receive signals");
        Ok(File::from_raw_fd(fd))
    }
}

// Even exit(0) from a library during startup would mean 'unlocked' to the compositor.
extern "C" fn still_locked() {
    // Safety: stop immediately, without calling exit handlers again.
    unsafe { libc::_exit(1) }
}

fn run() -> Result<()> {
    set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    let signals = signals()?;
    // Only this writer may speak to the compositor. KDE's also unlocks when it reads "Unlocked" there.
    let mut output = File::from(stdout().as_fd().try_clone_to_owned()?);
    dup2_stdout(stderr())?;
    // Safety: no other threads yet, and the exit handler stays until the program ends.
    unsafe {
        ensure!(libc::atexit(still_locked) == 0, "cannot guard exit");
        env::set_var("KDE_HOME_READONLY", "1");
        env::set_var("QML_DISABLE_DISK_CACHE", "1");
        env::remove_var("QT_WAYLAND_RECONNECT");
    }
    let options = Options::parse(env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()));
    qt::prepare();
    let mut app = QGuiApplication::new();
    let config = Config::open("kscreenlockerrc");
    let (enabled, selected) = auth::setup(&config)?;
    qt::setup(&qt::Order {
        shell: options.shell().into(),
        wallpaper: config.text("Greeter", "WallpaperPlugin").unwrap_or_else(|| "org.kde.image".into()).into(),
        testing: options.testing,
        grace: options.delay(),
        signal_file: signals.as_raw_fd(),
        enabled,
        selected,
        shows_prompt: config.get("UI", "ShowPromptInRegularAuthenticator", false),
    });
    let _ = writeln!(output, "Locked at {}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs());
    let code = app.as_mut().context("no application")?.exec();
    ensure!(code == 0 && unlocked(), "lock screen ended");
    auth::remember();
    // A lock request that came since the yes counts more than the yes.
    ensure!(!asked_again(&signals), "locked again");
    // Safety: a successful PAM exchange is the only way here. No plugin can delay the unlock.
    unsafe { libc::_exit(0) }
}

fn main() {
    if let Err(error) = run() { eprintln!("lock-window: {error:#}"); }
    still_locked();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_and_old_compositors() {
        let delay = |s: &str| Options::parse(s.split_whitespace().map(String::from)).delay();
        assert_eq!(delay("--other --graceTime 250"), 250);
        assert_eq!(delay("--graceTime=500 --nolock"), -1);
        assert_eq!(delay("--nolock --immediateLock"), 0);
        assert_eq!(delay("--graceTime --immediateLock"), 0);
        assert_eq!(delay("--graceTime=-5"), 0);
        let test = Options::parse(["--testing", "--shell=x", "--nolock"].into_iter().map(String::from));
        assert_eq!((test.delay(), test.shell().as_str()), (0, "x"));
    }
}
