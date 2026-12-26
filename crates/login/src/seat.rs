// SPDX-FileCopyrightText: 2013 Abdurrahman AVCI <abdurrahmanavci@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! A seat is a screen with a keyboard. There is always a login screen or a session at it, and there can be more than one.
use crate::logind;
use crate::screen::{Display, End, FOLDER, Seat};
use crate::settings::{Session, Settings};
use crate::terminal::{self, Terminal};
use anyhow::{Result, bail};
use async_channel::{Receiver, Sender, bounded, unbounded};
use async_io::Timer;
use futures_lite::FutureExt;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::ErrorKind;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// A login screen that ends earlier than this has never been one.
const SHORT: Duration = Duration::from_secs(20);
/// So often, it may fail in a row.
const TRIES: u32 = 5;

const NO_SCREEN: &str = "\
The login screen doesn't start.

Press Ctrl+Alt+F2 for a console. After you have logged in there:
  journalctl -b -u plasmalogin    shows what went wrong
  sudo saphirre-snapshot          can bring back an earlier state of the system";

struct Shown {
    seat: Arc<Seat>,
    quit: Receiver<()>,
    over: Sender<(u32, Instant, Result<End>)>,
    /// Those that there are now, and which terminal shows them
    places: BTreeMap<u32, Arc<AtomicU32>>,
    last: u32,
}

impl Shown {
    fn add(&mut self, automatic: Option<(String, Session)>, texts: Vec<String>) {
        self.last += 1;
        let (number, place) = (self.last, Arc::new(AtomicU32::new(0)));
        self.places.insert(number, place.clone());
        let (seat, quit, over) = (self.seat.clone(), self.quit.clone(), self.over.clone());
        let task = async move {
            let start = Instant::now();
            let result = Display { seat: &seat, quit, place: &place }.run(automatic, texts).await;
            let _ = over.send((number, start, result)).await;
        };
        self.seat.bus.executor().spawn(task, "display").detach();
    }
}

/// Whoever logs in without a password does so once after the start of the computer. `/run` knows whether that has been.
fn is_first(seat: &str) -> bool {
    match File::create_new(format!("{FOLDER}/{seat}")) {
        Ok(_) => true,
        Err(e) => {
            if e.kind() != ErrorKind::AlreadyExists {
                eprintln!("saphirre-login: nobody logs in without a password: {e}");
            }
            false
        }
    }
}

fn automatic(seat: &str, is_first: bool) -> Option<(String, Session)> {
    let (user, name) = Settings::now().automatic(seat, is_first)?;
    let session = Session::any(&name);
    if session.is_none() {
        eprintln!("saphirre-login: {user} can't log in without a password: there is no session {name:?}");
    }
    Some((user, session?))
}

/// Somebody wants to log in next to the session that is here.
async fn show_login_screen(shown: &mut Shown) -> Result<()> {
    let seat = &shown.seat;
    let sessions = logind::sessions(&seat.bus).await?;
    match sessions.iter().find(|s| s.service == "plasmalogin-greeter" && s.seat == seat.name && s.state != "closing") {
        Some(old) => logind::show(&seat.bus, &old.id).await,
        None => {
            shown.add(None, Vec::new());
            Ok(())
        }
    }
}

/// Looks after a seat until nobody has the other end of `wishes`. Fails if there is no way to get a login screen.
pub async fn run(seat: Seat, wishes: Receiver<()>) -> Result<()> {
    let (over, ends) = unbounded();
    let (quit_all, quit) = bounded(1);
    let mut quit_all = Some(quit_all);
    let first = automatic(&seat.name, is_first(&seat.name));
    let mut shown = Shown { seat: Arc::new(seat), quit, over, places: BTreeMap::new(), last: 0 };
    let seat = shown.seat.clone();
    shown.add(first, Vec::new());
    let mut failures = 0;
    loop {
        // Once we have to end, nobody has wishes any more.
        let wish = async { if quit_all.is_some() { Ok(wishes.recv().await) } else { std::future::pending().await } };
        let (number, start, result) = match wish.or(async { Err(ends.recv().await) }).await {
            Ok(Ok(())) => {
                show_login_screen(&mut shown).await.unwrap_or_else(|e| eprintln!("saphirre-login: no login screen at {}: {e:#}", seat.name));
                continue;
            }
            Ok(Err(_)) => {
                quit_all = None;
                if shown.places.is_empty() {
                    return Ok(());
                }
                continue;
            }
            Err(end) => end?,
        };
        shown.places.remove(&number);
        if quit_all.is_none() {
            if shown.places.is_empty() {
                return Ok(());
            }
            continue;
        }
        let end = result.unwrap_or_else(|e| {
            eprintln!("saphirre-login: {}: {e:#}", seat.name);
            End { has_failed: true, ..End::default() }
        });
        let was_short = start.elapsed() < SHORT;
        failures = if end.has_failed && was_short { failures + 1 } else { 0 };
        // Nobody else is here, or they are at another terminal.
        let next = end.next.or_else(|| shown.places.values().next_back().map(|p| p.load(Ordering::Relaxed))).filter(|&n| n > 0 && seat.has_terminals);
        if let Some(next) = next {
            Terminal::open(next).and_then(|t| terminal::show(&t)).unwrap_or_else(|e| eprintln!("saphirre-login: {e:#}"));
        }
        if !shown.places.is_empty() {
            continue;
        }
        // Shutdown can be cancelled while we are waiting.
        while logind::is_shutting_down(&seat.bus).await {
            if wishes.recv().or(async { Timer::after(Duration::from_secs(1)).await; Ok(()) }).await.is_err() {
                return Ok(());
            }
        }
        if failures >= TRIES {
            if seat.has_terminals {
                let _ = Terminal::open(1).and_then(|mut t| Ok(t.say(NO_SCREEN)?));
            }
            bail!("the login screen at {} doesn't start", seat.name);
        }
        Timer::after(Duration::from_secs(failures.into())).await;
        // Otherwise a session that doesn't start would start all the time.
        let again = if end.session_time.is_some_and(|time| time < SHORT) { None } else { automatic(&seat.name, false) };
        shown.add(again, end.texts);
    }
}
