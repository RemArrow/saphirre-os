//! The login session: Saphirre's desktop, console mode, and changing between
//! them without logging in again.
//!
//! The login screen starts this program and waits for it. It starts the desktop
//! or console mode, and when that ends, whatever comes next. The desktop is
//! KDE's own start program; console mode is Steam inside gamescope.
mod console;
mod mode;
mod switch;

use anyhow::{Context, Result, bail};
use mode::{Mode, Next};
use rustix::process::{Pid, Signal, kill_process, kill_process_group};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

const HELP: &str = "\
saphirre-session: the desktop and console mode

  switch console   close the desktop and start console mode
  switch desktop   go back to the desktop
  ask              the same as 'switch console', but asks in a window first

Used by the login screen:
  desktop          start the desktop
  console          start console mode (Steam on the whole screen)";

/// Steam gets this long to close by itself, for example to finish a cloud save.
const STEAM_CLOSES: Duration = Duration::from_secs(25);
const TICK: Duration = Duration::from_millis(500);

pub enum Event {
    /// The desktop or console mode is over.
    Ended,
    /// Someone wants to change over. The answer goes back through the stream.
    Asked(Mode, UnixStream),
    /// The computer shuts down, or the login screen ends this session.
    Quit,
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["desktop"] => session(Mode::Desktop),
        ["console"] => session(Mode::Console),
        ["switch", to] => match Mode::from_name(to) {
            Some(mode) => switch::request(mode),
            None => bail!("switch to what? Either 'desktop' or 'console'"),
        },
        ["ask"] => switch::ask(),
        ["help" | "-h" | "--help"] | [] => {
            println!("{HELP}");
            Ok(())
        }
        _ => bail!("unknown command {}\n\n{HELP}", args.join(" ")),
    }
}

fn session(first: Mode) -> Result<()> {
    let (tx, events) = channel();
    // Without the socket there is no changing over, but there is still a session.
    let _socket = switch::listen(tx.clone()).inspect_err(|e| eprintln!("saphirre-session: {e:#}")).ok();
    listen_for_signals(tx.clone())?;
    let (mut mode, mut short) = (first, 0);
    loop {
        let from = Instant::now();
        let (wish, quit) = match start(mode) {
            Ok(child) => watch(mode, child, &tx, &events)?,
            Err(e) => {
                eprintln!("saphirre-session: {e:#}");
                (None, false)
            }
        };
        if quit || (mode == Mode::Console && console::power_off_if_asked()) {
            return Ok(());
        }
        match mode::next(mode, wish, from.elapsed(), &mut short) {
            Next::End => return Ok(()),
            Next::Start(m) => mode = m,
            Next::GiveUp => {
                mode = Mode::Desktop;
                thread::spawn(console::say_it_failed);
            }
        }
    }
}

fn start(mode: Mode) -> Result<Child> {
    use std::os::unix::process::CommandExt;
    let mut c = match mode {
        Mode::Desktop if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|a| !a.is_empty()) => Command::new("startplasma-wayland"),
        Mode::Desktop => {
            let mut c = Command::new("dbus-run-session");
            c.arg("startplasma-wayland");
            c
        }
        Mode::Console => {
            let mut c = console::command()?;
            // A group of its own, so that nothing of it can be left behind.
            c.process_group(0);
            c
        }
    };
    c.stdin(Stdio::null()).spawn().with_context(|| format!("could not start {}", mode.name()))
}

/// Wait until `mode` is over. Returns what to start next if someone asked for
/// it, and whether the whole session has to end.
fn watch(mode: Mode, mut child: Child, tx: &Sender<Event>, events: &Receiver<Event>) -> Result<(Option<Mode>, bool)> {
    let pid = Pid::from_child(&child);
    let done = tx.clone();
    thread::spawn(move || {
        let _ = child.wait();
        let _ = done.send(Event::Ended);
    });
    // What was asked for, and when.
    let mut wish: Option<(Mode, Instant)> = None;
    let mut quit: Option<Instant> = None;
    let mut logout = switch::Logout::default();
    loop {
        match events.recv_timeout(TICK) {
            Ok(Event::Ended) => break,
            Ok(Event::Quit) => {
                quit.get_or_insert_with(Instant::now);
                let _ = kill_process(pid, Signal::TERM);
            }
            Ok(Event::Asked(to, mut from)) => {
                let answer = if to == mode {
                    format!("this already is {}", mode.name())
                } else if wish.is_some() {
                    // The first one is still on its way.
                    "ok".into()
                } else if mode == Mode::Desktop
                    && let Err(e) = switch::log_out()
                {
                    format!("the desktop does not want to close: {e:#}")
                } else {
                    (wish, logout) = (Some((to, Instant::now())), switch::Logout::default());
                    "ok".into()
                };
                let _ = writeln!(from, "{answer}");
            }
            Err(RecvTimeoutError::Timeout) if quit.is_some_and(|q| q.elapsed() > Duration::from_secs(15)) => {
                let _ = kill_process(pid, Signal::KILL);
            }
            Err(RecvTimeoutError::Timeout) => {
                let Some((_, since)) = wish else { continue };
                match mode {
                    // Someone can say "cancel" when a program asks about unsaved work.
                    Mode::Desktop if logout.was_cancelled() => wish = None,
                    Mode::Desktop => {}
                    Mode::Console if since.elapsed() > STEAM_CLOSES + Duration::from_secs(5) => {
                        let _ = kill_process_group(pid, Signal::KILL);
                    }
                    Mode::Console if since.elapsed() > STEAM_CLOSES => {
                        let _ = kill_process(pid, Signal::TERM);
                    }
                    Mode::Console => {}
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if mode == Mode::Console {
        // Steam holds on to its files; a second one must not meet the first.
        let _ = kill_process_group(pid, Signal::TERM);
    }
    Ok((wish.map(|(m, _)| m), quit.is_some()))
}

fn listen_for_signals(tx: Sender<Event>) -> Result<()> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGINT, SIGHUP])?;
    thread::spawn(move || {
        for _ in signals.forever() {
            let _ = tx.send(Event::Quit);
        }
    });
    Ok(())
}
