// SPDX-FileCopyrightText: 2013 Abdurrahman AVCI <abdurrahmanavci@gmail.com>
// SPDX-FileCopyrightText: 2014-2015 Pier Luigi Fiorini <pierluigi.fiorini@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! One login screen, and the session that comes after it
use crate::logind;
use crate::person::Person;
use crate::settings::{Session, Settings};
use crate::terminal::{self, Terminal};
use crate::words::{Answer, Incoming, Kind, News, Order, Wish};
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender, unbounded};
use async_io::{Async, Timer};
use futures_lite::{AsyncReadExt, FutureExt, future};
use rustix::net::{SendFlags, send, sockopt::socket_peercred};
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{PermissionsExt, chown};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs, thread};
use zbus::Connection;
use zeroize::Zeroizing;

/// Everything of ours that nobody needs after a restart
pub const FOLDER: &str = "/run/plasmalogin";
/// The user of the login screen. Its PAM service lets it in without a password, so nobody may log in as this user.
const NOBODY: &str = "plasmalogin";
const LANGUAGE: [&str; 14] = [
    "LANG", "LANGUAGE", "LC_CTYPE", "LC_NUMERIC", "LC_TIME", "LC_COLLATE", "LC_MONETARY", "LC_MESSAGES", "LC_PAPER", "LC_NAME", "LC_ADDRESS", "LC_TELEPHONE", "LC_MEASUREMENT", "LC_IDENTIFICATION",
];
const PLACES: [&str; 4] = ["LD_LIBRARY_PATH", "QML2_IMPORT_PATH", "QT_PLUGIN_PATH", "XDG_DATA_DIRS"];
/// So long, the login screen stays behind the new session, which has nothing to show yet.
const FADE: Duration = Duration::from_secs(5);

pub struct Seat {
    pub bus: Connection,
    pub name: String,
    pub has_terminals: bool,
}

/// The path of a seat on the bus
pub fn path_of(seat: &str) -> String {
    let mut rest = String::new();
    for c in seat.strip_prefix("seat").unwrap_or(seat).bytes() {
        if c.is_ascii_alphanumeric() {
            rest.push(c as char);
        } else {
            rest.push_str(&format!("_{c:02x}"));
        }
    }
    format!("/org/freedesktop/DisplayManager/Seat{rest}")
}

/// Each session and each login screen has its own.
fn next_number() -> u32 {
    static LAST: AtomicU32 = AtomicU32::new(0);
    LAST.fetch_add(1, Ordering::Relaxed)
}

/// The system's language. It may be a new one since the computer has started.
fn language() -> BTreeMap<String, String> {
    let mut all: BTreeMap<_, _> = LANGUAGE.iter().filter_map(|&n| Some((n.to_owned(), env::var(n).ok()?))).collect();
    if let Ok(text) = fs::read_to_string("/etc/locale.conf") {
        let lines = text.lines().filter_map(|l| l.trim().split_once('='));
        all.extend(lines.filter(|(n, _)| LANGUAGE.contains(n)).map(|(n, v)| (n.to_owned(), v.trim_matches(['"', '\'']).to_owned())));
    }
    all
}

/// The process that opens a session. When it's gone, `news` is closed.
struct Helper {
    news: Receiver<News>,
    process: OwnedFd,
}

impl Helper {
    fn start(order: &Order) -> Result<Self> {
        let (ours, theirs) = UnixStream::pair()?;
        let mut child = Command::new(env::current_exe()?).arg("open").envs(language()).stdin(Stdio::from(OwnedFd::from(theirs))).spawn()?;
        let process = pidfd_open(Pid::from_child(&child), PidfdFlags::empty())?;
        let mut text = Zeroizing::new(serde_json::to_vec(order)?);
        text.push(b'\n');
        (&ours).write_all(&text)?;
        let (tell, news) = unbounded();
        thread::spawn(move || {
            for line in BufReader::new(ours).lines().map_while(Result::ok) {
                match serde_json::from_str(&line) {
                    Ok(one) => _ = tell.try_send(one),
                    Err(e) => eprintln!("saphirre-login: the helper says something odd: {e}"),
                }
            }
            match child.wait() {
                Ok(status) if status.success() => {}
                other => eprintln!("saphirre-login: the helper has failed: {other:?}"),
            }
        });
        Ok(Self { news, process })
    }

    /// Asks it to end. It closes the session first.
    fn stop(&self) { let _ = pidfd_send_signal(&self.process, Signal::TERM); }
}

/// Nobody waits for it any more.
impl Drop for Helper {
    fn drop(&mut self) { self.stop(); }
}

/// The window that somebody is typing in
#[derive(Clone)]
struct Guest(Arc<Async<UnixStream>>);

impl Guest {
    fn tell(&self, answer: Answer<&str>) {
        if let Err(e) = send(&*self.0, &answer.bytes(), SendFlags::DONTWAIT | SendFlags::NOSIGNAL) {
            eprintln!("saphirre-login: the login screen doesn't listen: {e}");
        }
    }
}

struct Screen {
    helper: Helper,
    wishes: Receiver<(Guest, Wish)>,
    socket: PathBuf,
}

impl Drop for Screen {
    fn drop(&mut self) { let _ = fs::remove_file(&self.socket); }
}

/// Passes on what the login screen says. There is only one.
async fn receive(from: Async<UnixListener>, user: u32, to: Sender<(Guest, Wish)>) {
    while let Ok((line, _)) = from.accept().await {
        if !socket_peercred(&line).is_ok_and(|who| who.uid.as_raw() == user) {
            eprintln!("saphirre-login: somebody else pretends to be the login screen");
            continue;
        }
        let guest = Guest(Arc::new(line));
        let (mut incoming, mut bytes) = (Incoming::default(), Zeroizing::new([0; 4096]));
        let result: Result<()> = async {
            loop {
                let count = (&*guest.0).read(&mut *bytes).await?;
                if count == 0 {
                    return Ok(());
                }
                incoming.add(&bytes[..count])?;
                while let Some(wish) = incoming.wish()? {
                    to.send((guest.clone(), wish)).await?;
                }
            }
        }.await;
        if to.is_closed() {
            return;
        }
        result.unwrap_or_else(|e| eprintln!("saphirre-login: {e:#}"));
    }
}

/// The variables that a session at this seat has in any case
fn variables(seat: &Seat, settings: &Settings, kind: &str, class: &str, terminal: Option<&Terminal>) -> (u32, BTreeMap<String, String>) {
    let number = next_number();
    let mut all: BTreeMap<_, _> = [
        ("PATH", settings.path()),
        ("XDG_SEAT", seat.name.clone()),
        ("XDG_SEAT_PATH", path_of(&seat.name)),
        ("XDG_SESSION_CLASS", class.into()),
        ("XDG_SESSION_PATH", format!("/org/freedesktop/DisplayManager/Session{number}")),
        ("XDG_SESSION_TYPE", kind.into()),
    ].map(|(k, v)| (k.to_owned(), v)).into();
    if let Some(terminal) = terminal {
        all.insert("XDG_VTNR".into(), terminal.number.to_string());
    }
    (number, all)
}

impl Screen {
    fn start(seat: &Seat, terminal: Option<&Terminal>) -> Result<Self> {
        let settings = Settings::now();
        let (number, mut variables) = variables(seat, &settings, "wayland", "greeter", terminal);
        let person = Person::find(NOBODY)?;
        let socket = PathBuf::from(format!("{FOLDER}/greeter-{number}"));
        fs::remove_file(&socket).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) })?;
        let listener = Async::<UnixListener>::bind(&socket).with_context(|| socket.display().to_string())?;
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;
        chown(&socket, Some(person.user), Some(person.group))?;
        let (to, wishes) = unbounded();
        seat.bus.executor().spawn(async move { future::or(receive(listener, person.user, to.clone()), async { to.closed().await }).await }, "login screen").detach();

        variables.extend(language());
        variables.extend(PLACES.iter().filter_map(|&n| Some((n.to_owned(), env::var(n).ok()?))));
        variables.insert("SDDM_SOCKET".into(), socket.to_string_lossy().into_owned());
        // Tests have another one.
        let command = env::var("PLASMALOGIN_GREETER_EXEC").unwrap_or_else(|_| "/usr/bin/saphirre-session login".into());
        let order = Order { kind: Kind::Screen, user: NOBODY.into(), password: String::new().into(), command: Some(command), variables, namespaces: Vec::new(), log: String::new() };
        Ok(Self { helper: Helper::start(&order)?, wishes, socket })
    }
}

/// Somebody who logs in, or has done that
struct Login {
    helper: Helper,
    user: String,
    guest: Option<Guest>,
    /// The session that they already have
    old: Option<logind::Session>,
    _terminal: Option<Terminal>,
    texts: Vec<String>,
    is_known: bool,
    opened: Option<Instant>,
}

/// When a login screen is over, and its session as well
#[derive(Default)]
pub struct End {
    /// Nobody could log in.
    pub has_failed: bool,
    pub session_time: Option<Duration>,
    /// What the next login screen should say
    pub texts: Vec<String>,
    /// Where the session is that somebody went back to
    pub next: Option<u32>,
}

enum Event {
    Quit,
    Leave,
    Wish(Guest, Wish),
    Login(Option<News>),
    Screen(Option<News>),
}

/// The first terminal if nobody has it, then the one on the screen, then any other
async fn terminal_for_screen(bus: &Connection) -> Result<Terminal> {
    let used: Vec<_> = logind::sessions(bus).await?.iter().filter(|s| s.state != "closing").filter_map(|s| s.terminal).collect();
    match [1, terminal::active()?].into_iter().find(|n| !used.contains(n)) {
        Some(number) => Terminal::open(number),
        None => Terminal::unused(),
    }
}

pub struct Display<'a> {
    pub seat: &'a Seat,
    /// Closes when we have to end.
    pub quit: Receiver<()>,
    /// The terminal that shows us, or 0
    pub place: &'a AtomicU32,
}

impl Display<'_> {
    async fn login(&self, kind: Kind, user: String, password: Zeroizing<String>, session: &Session, terminal: Option<Terminal>, guest: Option<Guest>) -> Result<Login> {
        let seat = self.seat;
        // Whoever has a session goes back to it. Only the password is of interest then.
        let sessions = logind::sessions(&seat.bus).await?;
        let old = sessions.into_iter().find(|s| s.user == user && s.seat == seat.name && s.service.starts_with(NOBODY) && s.state == "online");
        let settings = Settings::now();
        let (_, mut variables) = variables(seat, &settings, if session.is_x11 { "x11" } else { "wayland" }, "user", terminal.as_ref());
        variables.insert("DESKTOP_SESSION".into(), session.file.to_string_lossy().into_owned());
        if !session.desktops.is_empty() {
            for name in ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP"] {
                variables.insert(name.into(), session.desktops.clone());
            }
        }
        let command = old.is_none().then(|| session.command.clone());
        let order = Order { kind, user, password, command, variables, namespaces: settings.namespaces(), log: settings.log(session.is_x11) };
        let helper = Helper::start(&order)?;
        if let Some(terminal) = terminal.as_ref().filter(|_| old.is_none()) {
            self.place.store(terminal.number, Ordering::Relaxed);
        }
        Ok(Login { helper, user: order.user, guest, old, _terminal: terminal, texts: Vec::new(), is_known: false, opened: None })
    }

    /// Shows the login screen until somebody logs in, and waits for the end of their session. With `automatic`, that is the
    /// user who doesn't need a password.
    pub async fn run(self, automatic: Option<(String, Session)>, mut texts: Vec<String>) -> Result<End> {
        let seat = self.seat;
        let own = if seat.has_terminals { Some(terminal_for_screen(&seat.bus).await?) } else { None };
        let place = own.as_ref().map_or(0, |t| t.number);
        self.place.store(place, Ordering::Relaxed);
        let (mut end, mut screen, mut login, mut leave) = (End::default(), None, None, None);
        if let Some((user, session)) = automatic {
            let terminal = own.as_ref().map(|t| Terminal::open(t.number)).transpose()?;
            login = Some(self.login(Kind::Automatic, user, String::new().into(), &session, terminal, None).await?);
        }
        loop {
            if screen.is_none() && login.is_none() {
                screen = Some(Screen::start(seat, own.as_ref())?);
            }
            let news = async |from: Option<&Helper>| match from {
                Some(helper) => helper.news.recv().await.ok(),
                None => future::pending().await,
            };
            let quit = async {
                let _ = self.quit.recv().await;
                Event::Quit
            };
            let late = async {
                match leave {
                    Some(at) => _ = Timer::at(at).await,
                    None => future::pending().await,
                }
                Event::Leave
            };
            let wish = async {
                if let Some(Screen { wishes, .. }) = &screen
                    && let Ok((guest, wish)) = wishes.recv().await
                {
                    return Event::Wish(guest, wish);
                }
                future::pending().await
            };
            let from_login = async { Event::Login(news(login.as_ref().map(|l: &Login| &l.helper)).await) };
            let from_screen = async { Event::Screen(news(screen.as_ref().map(|s| &s.helper)).await) };
            match quit.or(late).or(wish).or(from_login).or(from_screen).await {
                Event::Quit => break,
                Event::Leave => {
                    leave = None;
                    screen.iter().for_each(|s| s.helper.stop());
                }
                Event::Wish(guest, Wish::Hello) => texts.drain(..).for_each(|t| guest.tell(Answer::Says(&t))),
                Event::Wish(guest, Wish::Login { user, password, is_x11, session }) => {
                    let found = Session::find(&session, is_x11);
                    if login.is_some() || user.is_empty() || user == NOBODY || found.is_none() {
                        eprintln!("saphirre-login: {user} can't log in to {session:?} now");
                        guest.tell(Answer::Refused);
                        continue;
                    }
                    let terminal = if seat.has_terminals { Some(Terminal::unused()?) } else { None };
                    let found = found.expect("just looked");
                    login = Some(self.login(Kind::Password, user, password, &found, terminal, Some(guest)).await?);
                }
                Event::Login(Some(news)) => {
                    let Some(login) = &mut login else { continue };
                    match news {
                        News::Says(text) => {
                            // The login screen fades away once it knows that the password is right.
                            if let Some(guest) = login.guest.as_ref().filter(|_| !login.is_known) {
                                guest.tell(Answer::Says(&text));
                            }
                            login.texts.push(text);
                        }
                        // We say so when the helper is gone, together with the reason.
                        News::Refused => {}
                        News::Known => {
                            login.is_known = true;
                            login.texts.clear();
                            if let Some(old) = &login.old {
                                logind::go_back_to(&seat.bus, &old.id).await.unwrap_or_else(|e| eprintln!("saphirre-login: {} can't go back to their session: {e:#}", login.user));
                            }
                            login.guest.iter().for_each(|g| g.tell(Answer::Welcome));
                        }
                        News::Open => {
                            println!("saphirre-login: {} has a session", login.user);
                            login.opened = Some(Instant::now());
                            leave = Some(Instant::now() + FADE);
                        }
                    }
                }
                Event::Login(None) => {
                    let Some(over) = login.take() else { continue };
                    if over.is_known {
                        end.session_time = Some(over.opened.map_or(Duration::ZERO, |start| start.elapsed()));
                        end.next = over.old.as_ref().and_then(|o| o.terminal);
                        if over.opened.is_none() {
                            end.texts = over.texts;
                        }
                        break;
                    }
                    self.place.store(place, Ordering::Relaxed);
                    match &over.guest {
                        // The login screen shows what comes last. Without this, nobody finds out why.
                        Some(guest) => {
                            guest.tell(Answer::Refused);
                            over.texts.iter().for_each(|t| guest.tell(Answer::Says(t)));
                        }
                        None => texts = over.texts,
                    }
                }
                Event::Screen(Some(News::Says(text))) => eprintln!("saphirre-login: the login screen: {text}"),
                Event::Screen(Some(_)) => {}
                Event::Screen(None) => {
                    screen = None;
                    leave = None;
                    if login.is_none() {
                        end.has_failed = true;
                        break;
                    }
                }
            }
        }
        // Both at the same time
        let all = [login.as_ref().map(|l| &l.helper), screen.as_ref().map(|s| &s.helper)];
        all.iter().flatten().for_each(|h| h.stop());
        for helper in all.into_iter().flatten() {
            while helper.news.recv().await.is_ok() {}
        }
        Ok(end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(path_of("seat0"), "/org/freedesktop/DisplayManager/Seat0");
        assert_eq!(path_of("seat-usb-1.2"), "/org/freedesktop/DisplayManager/Seat_2dusb_2d1_2e2");
        assert_ne!(path_of("seat-usb-1"), path_of("seat_usb_1"));
        assert!(zbus::zvariant::ObjectPath::try_from(path_of("seat-usb-1.2")).is_ok());
    }
}
