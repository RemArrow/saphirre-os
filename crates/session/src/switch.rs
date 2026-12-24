//! Asking the running session to change over.
use crate::Event;
use crate::mode::Mode;
use anyhow::{Context, Result, bail};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

pub const ASK_WINDOW: &str = "/usr/share/saphirre/console/Ask.qml";
const SHUTDOWN: &str = "org.kde.Shutdown";

/// The folder only this user can open.
pub fn runtime_dir() -> Result<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(PathBuf::from).context("there is no XDG_RUNTIME_DIR")
}

fn socket() -> Result<PathBuf> {
    Ok(runtime_dir()?.join("saphirre-session"))
}

/// Removes the socket at the end of the session.
pub struct Socket(PathBuf);

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn listen(tx: Sender<Event>) -> Result<Socket> {
    let path = socket()?;
    if UnixStream::connect(&path).is_ok() {
        bail!("this user is logged in twice; only the first session can change over");
    }
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).with_context(|| format!("could not make {}", path.display()))?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // One that says nothing must not block the others.
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_ok()
                && let Some(mode) = Mode::from_name(line.trim())
            {
                let _ = tx.send(Event::Asked(mode, stream));
            }
        }
    });
    Ok(Socket(path))
}

/// Is this program on the path?
fn have(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

pub fn request(to: Mode) -> Result<()> {
    if to == Mode::Console && !(have("gamescope") && have("steam")) {
        bail!("console mode needs Steam and gamescope. Get them with: sudo saphirre-bundle add console");
    }
    let mut s = UnixStream::connect(socket()?).context("this session cannot change over; log out and pick another one on the login screen")?;
    writeln!(s, "{}", if to == Mode::Console { "console" } else { "desktop" })?;
    let mut answer = String::new();
    BufReader::new(&s).read_line(&mut answer)?;
    match answer.trim() {
        "ok" => {}
        "" => bail!("the session did not answer"),
        no => bail!("{no}"),
    }
    if to == Mode::Desktop {
        // We were started by Steam, so this reaches the right one. If it does not
        // close, the session ends it after a while.
        let _ = Command::new("steam").arg("-shutdown").stdin(Stdio::null()).status();
    }
    Ok(())
}

/// Ask in a window first: changing over closes every open program.
pub fn ask() -> Result<()> {
    let yes = Command::new("/usr/lib/qt6/bin/qml").args(["--apptype", "widget", ASK_WINDOW]).status().context("could not open the window")?;
    if !yes.success() {
        return Ok(());
    }
    request(Mode::Console).inspect_err(|e| notify("Console mode", &format!("{e:#}")))
}

fn busctl(args: &[&str]) -> Result<()> {
    let out = Command::new("busctl").arg("--user").args(args).stdin(Stdio::null()).output().context("could not start busctl")?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

pub fn log_out() -> Result<()> {
    busctl(&["call", SHUTDOWN, "/Shutdown", SHUTDOWN, "logout"])
}

fn on_the_bus(name: &str) -> bool {
    busctl(&["--auto-start=no", "status", name]).is_ok()
}

/// Finds out when someone cancels a logout. KDE's helper for it runs until the
/// desktop starts to close, or until the logout is cancelled.
#[derive(Default)]
pub struct Logout {
    since: Option<Instant>,
}

impl Logout {
    pub fn was_cancelled(&mut self) -> bool {
        let desktop_stays = || Command::new("systemctl").args(["--user", "--quiet", "is-active", "graphical-session.target"]).status().is_ok_and(|s| s.success());
        if on_the_bus(SHUTDOWN) || !desktop_stays() {
            self.since = None;
            return false;
        }
        // Not at once: the helper itself also needs a moment to start.
        self.since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(3)
    }
}

pub fn notify(title: &str, text: &str) {
    let _ = busctl(&[
        "call", "org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify",
        "susssasa{sv}i", "Saphirre", "0", "input-gaming", title, text, "0", "0", "0",
    ]);
}

pub fn notifications_ready() -> bool {
    on_the_bus("org.freedesktop.Notifications")
}
