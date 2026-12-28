// SPDX-FileCopyrightText: 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Starts the compositor, and starts it again after a crash.
use crate::say;
use anyhow::{Result, ensure};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fd::{AsFd, OwnedFd};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use signal_hook::consts::{SIGHUP, SIGTERM};
use signal_hook::low_level::pipe;
use std::ffi::OsString;
use std::io::{self, Read};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// It ends like this if somebody wants another one, for example after an update.
const AGAIN: i32 = 133;
/// Then something is wrong for good.
const CRASHES: u32 = 10;
/// Whoever has worked this long has nothing to do with the crashes before.
const STEADY: Duration = Duration::from_secs(10 * 60);
/// How long it can take to end, and again how long after that is certain to work
pub const PATIENCE: Duration = Duration::from_secs(15);
/// If it can't even start, there may be no memory for it right now.
const PAUSE: Duration = Duration::from_millis(500);

/// What others want from us, from the moment this is made
pub struct Wishes {
    /// There is something to read once we have to end, and it stays there: nothing that we do meanwhile makes us forget it.
    quit: UnixStream,
    /// The compositor hangs, says systemd.
    restart: UnixStream,
}

impl Wishes {
    pub fn new() -> io::Result<Self> {
        let on = |signal| {
            let (ours, theirs) = UnixStream::pair()?;
            ours.set_nonblocking(true)?;
            pipe::register(signal, theirs)?;
            Ok::<_, io::Error>(ours)
        };
        Ok(Self { quit: on(SIGTERM)?, restart: on(SIGHUP)? })
    }
}

/// Which of these have something to say. After the limit, none have.
fn wait<const N: usize>(all: [&dyn AsFd; N], limit: Option<Duration>) -> [bool; N] {
    let end = limit.map(|l| Instant::now() + l);
    let mut fds = all.map(|f| PollFd::from_borrowed_fd(f.as_fd(), PollFlags::IN));
    loop {
        let rest = end.and_then(|e| Timespec::try_from(e.saturating_duration_since(Instant::now())).ok());
        match poll(&mut fds, rest.as_ref()) {
            Ok(_) => return fds.map(|f| !f.revents().is_empty()),
            Err(Errno::INTR) => {}
            // No memory. It's no reason to leave the compositor alone.
            Err(_) => thread::sleep(PAUSE),
        }
    }
}

/// The compositor that runs now
pub struct Running {
    child: Child,
    process: OwnedFd,
    since: Instant,
}

impl Running {
    /// Asks it to end, and makes it end if it doesn't. Gives it back if it's still there: a driver of the graphics card that
    /// hangs doesn't let it go.
    pub fn end(mut self, patience: Duration) -> Option<Self> {
        for signal in [Signal::TERM, Signal::KILL] {
            let _ = pidfd_send_signal(&self.process, signal);
            if wait([&self.process], Some(patience)) == [true] {
                let _ = self.child.wait();
                return None;
            }
        }
        say("the compositor doesn't end");
        Some(self)
    }
}

enum Event {
    Over(io::Result<ExitStatus>),
    Quit,
    Restart,
}

pub struct Keeper {
    program: OsString,
    arguments: Vec<OsString>,
    wishes: Wishes,
    /// For one that hangs
    patience: Duration,
    crashes: u32,
    has_ended: bool,
}

impl Keeper {
    pub fn new(program: &str, arguments: Vec<OsString>, wishes: Wishes, patience: Duration) -> Self {
        Self { program: program.into(), arguments, wishes, patience, crashes: 0, has_ended: false }
    }

    fn start(&self) -> io::Result<Running> {
        let mut command = Command::new(&self.program);
        command.args(&self.arguments).stdin(Stdio::null());
        if self.has_ended {
            command.env("KWIN_RESTART_COUNT", self.crashes.to_string());
        }
        let mut child = command.spawn()?;
        match pidfd_open(Pid::from_child(&child), PidfdFlags::empty()) {
            Ok(process) => Ok(Running { child, process, since: Instant::now() }),
            Err(e) => {
                // Nobody could look after it.
                let _ = child.kill();
                let _ = child.wait();
                Err(e.into())
            }
        }
    }

    fn next(&self, running: &mut Running) -> Event {
        match wait([&self.wishes.quit, &self.wishes.restart, &running.process], None) {
            [true, ..] => Event::Quit,
            [_, true, _] => Event::Restart,
            _ => Event::Over(running.child.wait()),
        }
    }

    /// Until it ends by itself. If somebody wants us to end, it's still there.
    pub fn keep(&mut self) -> Result<Option<Running>> {
        // It still has the screen, so the next one can't start before it's gone.
        let mut stuck: Option<Running> = None;
        loop {
            let is_stuck = stuck.is_some();
            let one = match stuck.take() {
                Some(running) => Ok(running),
                None if wait([&self.wishes.quit], Some(Duration::ZERO)) == [true] => return Ok(None),
                None => self.start(),
            };
            match one {
                Ok(mut running) => match self.next(&mut running) {
                    Event::Quit => return Ok(Some(running)),
                    Event::Restart => {
                        say("the compositor has to start again");
                        stuck = running.end(self.patience);
                        // Whoever has said that more than once meant this one.
                        while (&self.wishes.restart).read(&mut [0; 64]).is_ok_and(|n| n > 0) {}
                    }
                    // That's what we wanted.
                    Event::Over(_) if is_stuck => {}
                    Event::Over(status) => {
                        match status.as_ref().ok().and_then(ExitStatus::code) {
                            Some(0) => return Ok(None),
                            Some(AGAIN) => self.crashes = 0,
                            _ if running.since.elapsed() > STEADY => self.crashes = 1,
                            _ => self.crashes += 1,
                        }
                        self.has_ended = true;
                        say(format_args!("the compositor has ended: {}", status.map_or_else(|e| e.to_string(), |s| s.to_string())));
                    }
                },
                Err(e) => {
                    (self.crashes, self.has_ended) = (self.crashes + 1, true);
                    say(format_args!("the compositor can't start: {e}"));
                    if wait([&self.wishes.quit], Some(PAUSE)) == [true] {
                        return Ok(None);
                    }
                }
            }
            ensure!(self.crashes <= CRASHES, "the compositor doesn't work");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::path::PathBuf;

    /// A keeper whose compositor is a script. It writes a line each time, with the count that it gets. The two others are
    /// for what signals do.
    fn keeper(name: &str, script: &str) -> (PathBuf, Keeper, UnixStream, UnixStream) {
        saphirre_kde::testing::limit(Duration::from_mins(2));
        let seen = std::env::temp_dir().join(format!("facet-wrapper-{name}-{}", std::process::id()));
        fs::write(&seen, "").unwrap();
        let script = script.replace("{}", &seen.to_string_lossy());
        let script = format!("echo \"$1 ${{KWIN_RESTART_COUNT-none}}\" >> {0}; times=$(wc -l < {0}); {script}", seen.display());
        let [(quit, ends), (restart, again)] = [(); 2].map(|()| UnixStream::pair().unwrap());
        restart.set_nonblocking(true).unwrap();
        let keeper = Keeper::new("/bin/sh", ["-c", &script, "sh", "word"].map(OsString::from).into(), Wishes { quit, restart }, Duration::from_millis(100));
        (seen, keeper, ends, again)
    }

    fn lines(seen: &PathBuf) -> Vec<String> { fs::read_to_string(seen).unwrap().lines().map(ToOwned::to_owned).collect() }

    fn until(seen: &PathBuf, count: usize) {
        while lines(seen).len() < count {
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn it_counts_crashes() {
        let (seen, mut keeper, _ends, _again) = keeper("counts", "case $times in 1) exit 1;; 2) kill -9 $$;; 3) exit 133;; 4) exit 255;; *) exit 0;; esac");
        assert!(keeper.keep().unwrap().is_none());
        assert_eq!(lines(&seen), ["word none", "word 1", "word 2", "word 0", "word 1"]);
        fs::remove_file(seen).unwrap();
    }

    #[test]
    fn it_gives_up() {
        let (seen, mut keeper, _ends, _again) = keeper("gives-up", "exit 1");
        assert!(keeper.keep().is_err());
        assert_eq!(lines(&seen).len(), 11);
        fs::remove_file(seen).unwrap();
        let (seen, mut keeper, mut ends, _again) = self::keeper("nothing", "");
        keeper.program = "/no/such/program".into();
        let other = thread::spawn(move || {
            thread::sleep(PAUSE * 3 / 2);
            ends.write_all(b"x").unwrap();
            ends
        });
        assert!(keeper.keep().unwrap().is_none(), "it's asked to end");
        assert!((1..5).contains(&keeper.crashes), "{}", keeper.crashes);
        let _ends = other.join().unwrap();
        keeper.crashes = 0;
        assert!(keeper.keep().unwrap().is_none() && keeper.crashes == 0, "it doesn't even try");
        fs::remove_file(seen).unwrap();
    }

    #[test]
    fn one_that_hangs() {
        let (seen, mut keeper, mut ends, mut again) = keeper("hangs", "trap '' TERM; while :; do sleep 0.05; done");
        let watch = seen.clone();
        let other = thread::spawn(move || {
            until(&watch, 1);
            thread::sleep(Duration::from_millis(50));
            // It's meant once.
            again.write_all(b"xxx").unwrap();
            until(&watch, 2);
            thread::sleep(Duration::from_millis(50));
            // While the next one is on its way out, somebody wants all of us to end.
            again.write_all(b"x").unwrap();
            thread::sleep(Duration::from_millis(50));
            ends.write_all(b"x").unwrap();
            (ends, again)
        });
        let start = Instant::now();
        assert!(keeper.keep().unwrap().is_none(), "nobody wants a third one");
        other.join().unwrap();
        assert!(start.elapsed() >= Duration::from_millis(200), "it had time to end");
        assert_eq!(lines(&seen), ["word none", "word none"]);
        fs::remove_file(seen).unwrap();
    }

    /// Nothing can end one whose driver hangs. It's the same with one that has no time to end.
    #[test]
    fn never_two() {
        let (seen, mut keeper, mut ends, mut again) = keeper("two", "echo $$ > {}-$times; while :; do sleep 0.05; done");
        keeper.patience = Duration::ZERO;
        let watch = seen.clone();
        let process = move |times| {
            let id = PathBuf::from(format!("{}-{times}", watch.display()));
            while fs::read_to_string(&id).map_or(true, |t| !t.ends_with('\n')) {
                thread::sleep(Duration::from_millis(1));
            }
            let place = PathBuf::from(format!("/proc/{}", fs::read_to_string(&id).unwrap().trim()));
            fs::remove_file(id).unwrap();
            place
        };
        let other = thread::spawn(move || {
            let mut last = process(1);
            for times in 2..9 {
                again.write_all(b"x").unwrap();
                let next = process(times);
                assert!(!last.exists() && next.exists(), "{times}");
                last = next;
            }
            ends.write_all(b"x").unwrap();
            (last, ends, again)
        });
        let running = keeper.keep().unwrap().expect("one that runs");
        let (last, ..) = other.join().unwrap();
        assert!(last.exists());
        assert!(running.end(PATIENCE).is_none());
        assert!(!last.exists());
        fs::remove_file(seen).unwrap();
    }
}
