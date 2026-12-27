// SPDX-FileCopyrightText: 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2026 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One PAM conversation. No address to find, no core dump or tracing even in tests,
//! and SIGKILL if the window dies while PAM is waiting for a device or an answer.
use anyhow::{Context, Result, ensure};
use rustix::io::fcntl_dupfd_cloexec;
use rustix::process::{self, DumpableBehavior, Signal};
use rustix::stdio::{dup2_stdin, stdin};
use saphirre_lock_worker::{FINGER, SERVICES, read, tell};
use saphirre_login::pam::{Line, Pam};
use std::ffi::{CStr, CString};
use std::fs::File;
use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

fn converse(fd: &OwnedFd, line: Line) -> Result<Option<Zeroizing<String>>> {
    let message = match line {
        Line::Secret(text) => format!("s{text}"),
        Line::Question(text) => format!("q{text}"),
        Line::Trouble(text) => format!("e{text}"),
        Line::Info(text) => format!("i{text}"),
        Line::Delay(micros) => format!("d{micros}"),
    };
    // Not even a window that is busy may miss anything.
    tell(fd, message.as_bytes(), true)?;
    if !matches!(line, Line::Secret(_) | Line::Question(_)) { return Ok(None); }
    let data = read(fd, true)?;
    let answer = data.strip_prefix(b"a").context("missing answer")?;
    Ok(Some(Zeroizing::new(std::str::from_utf8(answer)?.to_owned())))
}

fn authenticate(fd: &OwnedFd, service: &str, user: &str) -> Result<&'static [u8]> {
    let mut pam = Pam::start(service, user, |line| converse(fd, line).ok().flatten())?;
    let start = Instant::now();
    if pam.unlock().is_err() {
        let timeout = service == SERVICES[FINGER] && pam.no_information() && start.elapsed() > Duration::from_millis(250);
        return Ok(if pam.unavailable() && !timeout { b"absent" } else { b"no" });
    }
    Ok(b"yes")
}

/// Two people can share a number and still have a password each. KDE's asks for the name in the same order.
fn user() -> Result<String> {
    let id = process::getuid().as_raw();
    // Safety: no other threads. The name is copied before the next call.
    let name = |entry: *const libc::passwd| unsafe {
        entry.as_ref().filter(|e| e.pw_uid == id).map(|e| CStr::from_ptr(e.pw_name).to_string_lossy().into_owned())
    };
    let said = ["LOGNAME", "USER"].iter().filter_map(|v| CString::new(std::env::var(v).ok()?).ok());
    let user = said.filter_map(|n| name(unsafe { libc::getpwnam(n.as_ptr()) })).next().or_else(|| name(unsafe { libc::getpwuid(id) }));
    user.filter(|u| !u.is_empty()).context("no user")
}

fn main() -> Result<()> {
    process::set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    process::set_parent_process_death_signal(Some(Signal::KILL))?;
    let mut args = std::env::args().skip(1);
    let parent = args.next().context("missing parent")?.parse::<i32>()?;
    ensure!(process::getppid().is_some_and(|p| p.as_raw_nonzero().get() == parent), "window is gone");
    let service = args.next().context("missing service")?;
    ensure!(SERVICES.contains(&service.as_str()), "unknown service");
    let fd = fcntl_dupfd_cloexec(stdin(), 3)?;
    dup2_stdin(File::open("/dev/null")?)?;
    // Safety: no other threads, use the user's language for the prompts.
    unsafe { libc::setlocale(libc::LC_ALL, c"".as_ptr()); }
    tell(&fd, authenticate(&fd, &service, &user()?)?, true)
}
