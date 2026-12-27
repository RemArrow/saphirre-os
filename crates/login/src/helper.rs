// SPDX-FileCopyrightText: 2013 Abdurrahman AVCI <abdurrahmanavci@gmail.com>
// SPDX-FileCopyrightText: 2013 Martin Bříza <mbriza@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Opens one session and stays until it's over. It's a process of its own, because systemd takes whoever opens a session
//! into it, and because whatever PAM loads can crash.
use saphirre_login::pam::{Line, Pam, Verdict};
use crate::person::Person;
use crate::terminal::{self, Terminal};
use crate::words::{Kind, News, Order};
use anyhow::{Context, Result, bail};
use rustix::fs::Mode;
use rustix::io::fcntl_dupfd_cloexec;
use rustix::process::{Pid, Signal, ioctl_tiocsctty, kill_process, setsid};
use rustix::stdio::{dup2_stderr, dup2_stdin, stdin};
use rustix::thread::{self as rights, Gid, Uid};
use signal_hook::consts::{SIGCHLD, SIGHUP, SIGTERM};
use signal_hook::iterator::Signals;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const SCRIPTS: &str = "/usr/share/plasmalogin/scripts";
/// Starts an X server first. KDE's own, because Saphirre has no sessions with X11.
const X11: &str = "/usr/lib/plasmalogin-helper-start-x11user";

/// The daemon at the other end. If it isn't there any more, the session goes on without it.
struct Daemon(RefCell<UnixStream>);

impl Daemon {
    fn tell(&self, news: &News) {
        let line = serde_json::to_string(news).expect("plain text") + "\n";
        let _ = self.0.borrow_mut().write_all(line.as_bytes());
    }

    fn say(&self, text: &str) { self.tell(&News::Says(text.into())); }
}

fn answer(daemon: &Daemon, order: &Order, line: Line) -> Option<Zeroizing<String>> {
    match line {
        Line::Secret(_) => Some(order.password.clone()),
        Line::Question(_) => Some(order.user.clone().into()),
        Line::Delay(_) => None,
        Line::Info(text) | Line::Trouble(text) => {
            eprintln!("saphirre-login: PAM says: {text}");
            daemon.say(text);
            None
        }
    }
}

pub fn run() -> Result<()> {
    // PAM starts programs. They don't need this connection, and it has to close when we end.
    let line = fcntl_dupfd_cloexec(stdin(), 3)?;
    dup2_stdin(File::open("/dev/null")?)?;
    let line = UnixStream::from(line);
    let mut text = Zeroizing::new(String::new());
    BufReader::new(line.try_clone()?).read_line(&mut text)?;
    let order: Order = serde_json::from_str(&text).context("only saphirre-login starts this")?;
    drop(text);
    let daemon = Daemon(RefCell::new(line));

    let service = match order.kind {
        Kind::Password => "plasmalogin",
        Kind::Automatic => "plasmalogin-autologin",
        Kind::Screen => "plasmalogin-greeter",
    };
    let mut pam = Pam::start(service, &order.user, |line| answer(&daemon, &order, line))?;
    if let Some(number) = order.variables.get("XDG_VTNR") {
        pam.set_terminal(&terminal::path(number.parse()?))?;
    }
    match pam.verdict() {
        Verdict::Fine => {}
        verdict => {
            daemon.tell(&News::Refused);
            match verdict {
                Verdict::Expired => daemon.say("This password has expired. Press Ctrl+Alt+F3 and log in there to choose a new one."),
                Verdict::Wrong(why) => eprintln!("saphirre-login: {} may not log in: {why}", order.user),
                Verdict::Fine => {}
            }
            return Ok(());
        }
    }
    daemon.tell(&News::Known);
    let Some(command) = &order.command else { return Ok(()) };
    let result = pam.user().and_then(|user| session(&mut pam, &order, command, &user, || daemon.tell(&News::Open)));
    if let Err(e) = &result {
        daemon.say(&format!("The session doesn't start: {e:#}"));
    }
    result
}

/// Opens the session and waits for its end.
fn session(pam: &mut Pam, order: &Order, command: &str, user: &str, opened: impl FnOnce()) -> Result<()> {
    let terminal = order.variables.get("XDG_VTNR").map(|n| Terminal::open(n.parse()?)).transpose()?;
    let person = Person::find(user)?;
    // PAM expects them to be there already, and can add some. The new process gets what is there then.
    let groups: Vec<_> = person.groups()?.into_iter().map(Gid::from_raw).collect();
    rights::set_thread_groups(&groups)?;
    let mut signals = Signals::new([SIGCHLD, SIGHUP, SIGTERM])?;
    pam.prepare()?;
    pam.open(&order.variables)?;

    let mut variables = order.variables.clone();
    variables.extend(pam.variables());
    let home = person.home.to_string_lossy().into_owned();
    for (name, value) in [("HOME", &*home), ("PWD", &home), ("SHELL", &person.shell.to_string_lossy()), ("USER", &person.name), ("LOGNAME", &person.name)] {
        variables.insert(name.into(), value.into());
    }
    if order.kind == Kind::Screen {
        variables.insert("QT_NO_XDG_DESKTOP_PORTAL".into(), "1".into());
    }
    let mut child = start(order, command, person, &variables, terminal)?;
    opened();

    let id = Pid::from_child(&child);
    for signal in signals.forever() {
        if signal != SIGCHLD {
            kill_process(id, Signal::TERM)?;
            let patience = Duration::from_secs(if order.kind == Kind::Screen { 5 } else { 60 });
            if !has_ended(&mut child, patience)? {
                kill_process(id, Signal::KILL)?;
            }
        } else if child.try_wait()?.is_none() {
            // Somebody else's
            continue;
        }
        break;
    }
    let status = child.wait()?;
    if !status.success() {
        eprintln!("saphirre-login: the session of {user} has ended with {status}");
    }
    Ok(())
}

fn has_ended(child: &mut Child, patience: Duration) -> io::Result<bool> {
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > patience {
            return Ok(false);
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(true)
}

/// KDE's scripts end with an `exec $@` that knows no quotes. They still load the user's profile, but then they start us, and
/// we take the command apart.
const COMMAND: &str = "SAPHIRRE_SESSION_COMMAND";

pub fn execute() -> Result<()> {
    let words = shlex::split(&std::env::var(COMMAND)?).context("unfinished session command")?;
    let (program, args) = words.split_first().context("empty session command")?;
    Err(Command::new(program).args(args).env_remove(COMMAND).exec().into())
}

fn start(order: &Order, command: &str, person: Person, variables: &BTreeMap<String, String>, terminal: Option<Terminal>) -> Result<Child> {
    let quoted = command.contains(['"', '\'', '\\', '*', '?', '[']);
    let wrapper;
    let start = if quoted {
        wrapper = format!("{} exec", std::env::current_exe()?.display());
        &wrapper
    } else {
        command
    };
    let mut program = match variables.get("XDG_SESSION_TYPE").map(String::as_str) {
        Some("wayland") => {
            let mut c = Command::new(format!("{SCRIPTS}/wayland-session"));
            c.arg(start);
            c
        }
        Some("x11") => {
            let mut c = Command::new(X11);
            c.arg(format!("{SCRIPTS}/Xsession \"{start}\""));
            c
        }
        other => bail!("unknown kind of session: {other:?}"),
    };
    let input = terminal.as_ref().map_or_else(|| Ok(Stdio::null()), |t| t.file.try_clone().map(Stdio::from))?;
    let is_screen = order.kind == Kind::Screen;
    program.env_clear().envs(variables).stdin(input).stdout(if is_screen { Stdio::inherit() } else { Stdio::null() });
    if quoted {
        program.env(COMMAND, command);
    }
    let log = (!is_screen).then(|| person.home.join(&order.log));
    let spaces = order.namespaces.clone();
    // Safety: we have only one thread, so the new process may do everything that we may.
    unsafe {
        program.pre_exec(move || {
            enter(terminal.as_ref(), &spaces, &person).inspect_err(|e| eprintln!("saphirre-login: {} can't have a session: {e}", person.name))?;
            // With the user's rights
            if let Some(log) = &log {
                redirect(log).unwrap_or_else(|e| eprintln!("saphirre-login: no messages in {}: {e}", log.display()));
            }
            Ok(())
        });
    }
    close_files(&mut program);
    Ok(program.spawn()?)
}

/// PAM's modules can leave files open. They stay until the program starts, like the pipe that tells us about mistakes.
fn close_files(command: &mut Command) {
    // Safety: close_range only changes flags in the child.
    unsafe {
        command.pre_exec(|| {
            if libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Becomes the user, in the new process.
fn enter(terminal: Option<&Terminal>, spaces: &[String], person: &Person) -> io::Result<()> {
    setsid()?;
    if let Some(terminal) = terminal {
        ioctl_tiocsctty(stdin())?;
        terminal::show(terminal).unwrap_or_else(|e| eprintln!("saphirre-login: {e:#}"));
    }
    for space in spaces {
        rights::move_into_link_name_space(std::os::fd::AsFd::as_fd(&File::open(space)?), None)?;
    }
    // The user comes last. After that, nothing of this is allowed any more.
    rights::set_thread_gid(Gid::from_raw(person.group))?;
    rights::set_thread_uid(Uid::from_raw(person.user))?;
    std::env::set_current_dir(&person.home)
}

fn redirect(log: &std::path::Path) -> io::Result<()> {
    if let Some(folder) = log.parent() {
        fs::create_dir_all(folder)?;
    }
    let mode = (Mode::RUSR | Mode::WUSR).as_raw_mode();
    Ok(dup2_stderr(File::options().write(true).create(true).truncate(true).mode(mode).open(log)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_files() {
        // A session only needs standard input, output and errors. PAM can leave other files open.
        let extra = fcntl_dupfd_cloexec(File::open("/dev/null").unwrap(), 64).unwrap();
        let number = std::os::fd::AsRawFd::as_raw_fd(&extra);
        let mut command = Command::new("/bin/sh");
        command.args(["-c", &format!("test ! -e /proc/self/fd/{number}")]);
        // Safety: only touches the copy in this child, before exec.
        unsafe {
            command.pre_exec(move || {
                rustix::io::fcntl_setfd(&extra, rustix::io::FdFlags::empty())?;
                Ok(())
            });
        }
        close_files(&mut command);
        assert!(command.status().unwrap().success());
    }
}
