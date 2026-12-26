//! The login session: Saphirre's desktop, console mode, and changing between
//! them without logging in again.
//!
//! The login screen starts this program and waits for it. It starts the desktop
//! or console mode, and when that ends, whatever comes next. systemd starts the
//! programs of the desktop; console mode is Steam inside gamescope.
mod compositor;
mod console;
mod defaults;
mod desktop;
mod environment;
mod login;
mod mode;
mod switch;

use anyhow::{Context, Result, bail};
use mode::{Mode, Next};
use rustix::process::{Pid, Signal, kill_process, kill_process_group};
use saphirre_kde::config::Config;
use saphirre_kde::notify::Event;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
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
  console          start console mode (Steam on the whole screen)
  login            start the login screen itself

Used by the desktop:
  compositor       start the compositor, and start it again if it crashes
  sound            play the sound for a new session, if there is one
  wait NAME        wait until somebody has this name on the bus, which keeps messages for them meanwhile";

/// Steam gets this long to close by itself, for example to finish a cloud save.
const STEAM_CLOSES: Duration = Duration::from_secs(25);
/// The bus doesn't keep messages for longer than this.
const PATIENCE: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_millis(500);

pub enum News {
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
        ["login"] => {
            let (quit, asked) = async_channel::bounded(1);
            on_signals(move || _ = quit.try_send(()))?;
            login::run(&asked)
        }
        ["switch", to] => match Mode::from_name(to) {
            Some(mode) => switch::request(mode),
            None => bail!("switch to what? Either 'desktop' or 'console'"),
        },
        ["ask"] => switch::ask(),
        ["compositor", ref more @ ..] => compositor::run(more),
        ["wait", name] => wait(name),
        ["sound"] => {
            // Until it's over: systemd ends what is left of a unit.
            if let Some(over) = Event::new("plasma_workspace", "startkde").sound() {
                let _ = over.recv_blocking();
            }
            Ok(())
        }
        ["help" | "-h" | "--help"] | [] => {
            println!("{HELP}");
            Ok(())
        }
        _ => bail!("unknown command {}\n\n{HELP}", args.join(" ")),
    }
}

fn session(first: Mode) -> Result<()> {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none_or(|a| a.is_empty()) {
        use std::os::unix::process::CommandExt;
        let own = std::env::current_exe()?;
        return Err(Command::new("dbus-run-session").arg("--").arg(own).arg(if first == Mode::Desktop { "desktop" } else { "console" }).exec()).context("there is no bus");
    }
    let (tx, events) = channel();
    // Without the socket there is no changing over, but there is still a session.
    let _socket = switch::listen(tx.clone()).inspect_err(|e| eprintln!("saphirre-session: {e:#}")).ok();
    let quit = tx.clone();
    on_signals(move || _ = quit.send(News::Quit))?;
    let (mut mode, mut short) = (first, 0);
    loop {
        let from = Instant::now();
        let (wish, quit) = match start(mode, &tx) {
            Ok(program) => watch(mode, &program, &events)?,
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

/// What runs now, for whoever wants it to end
enum Program {
    Desktop(async_channel::Sender<()>),
    Other(Pid),
}

impl Program {
    fn close(&self) {
        match self {
            Self::Desktop(quit) => _ = quit.try_send(()),
            Self::Other(pid) => _ = kill_process(*pid, Signal::TERM),
        }
    }

    /// Everything that console mode has started
    fn kill_all(&self, how: Signal) {
        if let Self::Other(pid) = self {
            let _ = kill_process_group(*pid, how);
        }
    }
}

/// KDE can start the desktop without systemd. We can't.
fn wants_kde() -> bool { Config::without_globals("startkderc").get("General", "systemdBoot", "true".to_owned()).eq_ignore_ascii_case("false") }

fn wait(name: &str) -> Result<()> {
    let bus = zbus::blocking::Connection::session()?;
    let names = zbus::blocking::fdo::DBusProxy::new(&bus)?;
    let mut news = names.receive_name_owner_changed_with_args(&[(0, name)])?;
    if names.name_has_owner(name.try_into()?)? {
        return Ok(());
    }
    thread::spawn(|| {
        thread::sleep(PATIENCE);
        std::process::exit(1);
    });
    news.find(|n| n.args().is_ok_and(|a| a.new_owner().is_some())).map(drop).context("the bus is gone")
}

/// Starts it, and says when it's over.
fn start(mode: Mode, tx: &Sender<News>) -> Result<Program> {
    use std::os::unix::process::CommandExt;
    let done = tx.clone();
    let mut command = match mode {
        Mode::Desktop if !wants_kde() => {
            let (quit, asked) = async_channel::bounded(1);
            thread::spawn(move || {
                if let Err(e) = desktop::run(&asked) {
                    eprintln!("saphirre-session: {e:#}");
                }
                let _ = done.send(News::Ended);
            });
            return Ok(Program::Desktop(quit));
        }
        Mode::Desktop => Command::new("startplasma-wayland"),
        Mode::Console => {
            let mut c = console::command()?;
            // A group of its own, so that nothing of it can be left behind.
            c.process_group(0);
            c
        }
    };
    let mut child = command.stdin(Stdio::null()).spawn().with_context(|| format!("could not start {}", mode.name()))?;
    let pid = Pid::from_child(&child);
    thread::spawn(move || {
        let _ = child.wait();
        let _ = done.send(News::Ended);
    });
    Ok(Program::Other(pid))
}

/// Wait until `mode` is over. Returns what to start next if someone asked for
/// it, and whether the whole session has to end.
fn watch(mode: Mode, program: &Program, events: &Receiver<News>) -> Result<(Option<Mode>, bool)> {
    // What was asked for, and when.
    let mut wish: Option<(Mode, Instant)> = None;
    let mut quit: Option<Instant> = None;
    let mut logout = switch::Logout::default();
    loop {
        match events.recv_timeout(TICK) {
            Ok(News::Ended) => break,
            Ok(News::Quit) => {
                quit.get_or_insert_with(Instant::now);
                program.close();
            }
            Ok(News::Asked(to, mut from)) => {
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
            Err(RecvTimeoutError::Timeout) if quit.is_some_and(|q| q.elapsed() > Duration::from_secs(15)) => match program {
                Program::Desktop(_) => break,
                Program::Other(pid) => _ = kill_process(*pid, Signal::KILL),
            },
            Err(RecvTimeoutError::Timeout) => {
                let Some((_, since)) = wish else { continue };
                match mode {
                    // Someone can say "cancel" when a program asks about unsaved work.
                    Mode::Desktop if logout.was_cancelled() => wish = None,
                    Mode::Desktop => {}
                    Mode::Console if since.elapsed() > STEAM_CLOSES + Duration::from_secs(5) => {
                        program.kill_all(Signal::KILL);
                    }
                    Mode::Console if since.elapsed() > STEAM_CLOSES => {
                        program.close();
                    }
                    Mode::Console => {}
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if mode == Mode::Console {
        // Steam holds on to its files; a second one must not meet the first.
        program.kill_all(Signal::TERM);
    }
    Ok((wish.map(|(m, _)| m), quit.is_some()))
}

/// Whoever has started us wants us to end.
fn on_signals(mut then: impl FnMut() + Send + 'static) -> Result<()> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGINT, SIGHUP])?;
    thread::spawn(move || {
        for _ in signals.forever() {
            then();
        }
    });
    Ok(())
}
