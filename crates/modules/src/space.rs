// SPDX-FileCopyrightText: 2006 Lukas Tinkl <ltinkl@suse.cz>
// SPDX-FileCopyrightText: 2008 Lubos Lunak <l.lunak@suse.cz>
// SPDX-FileCopyrightText: 2009 Ivo Anjo <knuckles@gmail.com>
// SPDX-FileCopyrightText: 2020 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Says so when a disk is almost full, and offers to look at what is on it.
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use futures_lite::future;
use saphirre_kde::bus::Objects;
use saphirre_kde::config::Config;
use saphirre_kde::disks::{self, Names, Object};
use saphirre_kde::notify::{Answer, Event, Shown, Words};
use saphirre_kde::text::{self, Texts};
use saphirre_kde::{menu, service};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{env, fs};
use zbus::Connection;

const NAME: &str = "freespacenotifier";
const MAP: &str = "org.kde.filelight";
const OFTEN: Duration = Duration::from_secs(60);

/// After somebody has closed the message, and it hasn't got better
const AGAIN: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Room {
    /// In MiB
    all: i64,
    free: i64,
    percent: i64,
}

impl Room {
    /// In bytes
    fn new(all: u64, free: u64) -> Self {
        let whole = |n: u128| i64::try_from(n).unwrap_or(i64::MAX);
        Self { all: whole((all >> 20).into()), free: whole((free >> 20).into()), percent: whole(100 * u128::from(free) / u128::from(all.max(1))) }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Nothing,
    Show,
    /// The message is still there, with new numbers.
    Change,
    Close,
}

/// What the user knows about one disk
#[derive(Debug, Default)]
struct Space {
    /// What was free when we said something, or more since then, in MiB
    last: Option<i64>,
    is_open: bool,
    /// When the same warning is allowed again
    again: Option<Instant>,
}

impl Space {
    /// To be asked again and again. It has to be less than `least` MiB, and less than so many percent.
    fn look(&mut self, room: Room, least: i64, percent: i64, now: Instant) -> Step {
        if self.again.is_some_and(|at| at <= now) {
            self.again = None;
            self.last = Some(least);
        }
        let limit = least.min(room.all.saturating_mul(percent) / 100);
        let before = self.last;
        if room.free >= limit {
            self.last = Some(room.free);
            if self.is_open {
                self.closed(now, false);
                return Step::Close;
            }
            return Step::Nothing;
        }
        let step = if self.is_open { Step::Change } else { Step::Nothing };
        // Somebody is making room.
        if before.is_some_and(|b| room.free > b) {
            self.last = Some(room.free);
            return step;
        }
        // It's the first time, or only half of what it was.
        if before.is_some_and(|b| b < limit && room.free >= b / 2) {
            return step;
        }
        self.last = Some(room.free);
        if self.is_open {
            return step;
        }
        self.is_open = true;
        Step::Show
    }

    /// Nobody sees the message any more. `unread` if that wasn't the user.
    fn closed(&mut self, now: Instant, unread: bool) {
        self.is_open = false;
        self.again = Some(if unread { now } else { now + AGAIN });
    }
}

/// Where each file system is, and what it's called. An encrypted disk is only there once, as what is inside.
fn places(all: &Objects, names: &Names, mounts: &str) -> BTreeMap<String, String> {
    disks::blocks(all).filter_map(|path| {
        let block = Object::new(all, Some(path));
        if !block.is("Filesystem") || block.yes("ReadOnly") {
            return None;
        }
        let drive = block.path("Drive");
        Some((block.place(mounts)?, names.name(&block, &Object::new(all, drive.as_deref()))))
    }).collect()
}

struct Teller {
    bus: Connection,
    texts: Texts,
    /// What the user's country puts between thousands
    group: String,
    place: String,
    name: String,
}

impl Teller {
    fn words(&self, room: Room) -> Words {
        let get = |text| self.texts.get("", text);
        let [free, percent] = [room.free, room.percent].map(|n| text::number(n, &self.group));
        let is_home = env::var("HOME").is_ok_and(|h| h.trim_end_matches('/') == self.place);
        let text = if self.place == "/" {
            text::fill(&get("Your Root partition is running out of disk space; %1 MiB of space remaining (%2%)."), &[&free, &percent])
        } else if is_home {
            text::fill(&get("Your Home folder is running out of disk space; %1 MiB of space remaining (%2%)."), &[&free, &percent])
        } else {
            text::fill(&get("Your %1 partition is running out of disk space; %2 MiB of space remaining (%3%)."), &[&self.name, &free, &percent])
        };
        let open = if menu::entry(MAP).is_some() { "Open in Filelight" } else { "Open in File Manager" };
        Words { text, buttons: vec![get(open), get("Configure Warning…")], ..Words::default() }
    }

    fn answer(&self, answer: Answer) -> Result<()> {
        match answer {
            Answer::Button(1, token) if menu::entry(MAP).is_some() => crate::start("kstart", &["--application", MAP, "--url", &self.place], token),
            Answer::Button(1, token) => crate::start("kde-open", &[&self.place], token),
            Answer::Button(_, token) => {
                let window = env::current_exe()?.with_file_name("space-window");
                crate::start(window.to_str().context("a strange folder")?, &[], token)
            }
            Answer::Click(_) | Answer::Closed | Answer::Gone => Ok(()),
        }
    }
}

enum News {
    /// It's time to look again.
    Time,
    Answer(Answer),
    /// It isn't there any more.
    Gone,
}

/// The panel may be gone for a while. This goes on without it.
fn lost(told: Result<()>) {
    if let Err(e) = told {
        eprintln!("nobody hears about a disk: {e:#}");
    }
}

async fn watch(teller: Teller, there: Receiver<()>) -> Result<()> {
    // Those that say so are full of things that can be made again. See https://bford.info/cachedir
    let tag = Path::new(&teller.place).join("CACHEDIR.TAG");
    if blocking::unblock(move || tag.exists()).await {
        return Ok(());
    }
    let event = Event::new(NAME, "freespacenotif");
    let (mut space, mut shown, mut next) = (Space::default(), None::<Shown>, Instant::now());
    let mut said = String::new();
    loop {
        let place = teller.place.clone();
        // A disk that hangs must not stop everything else.
        let room = blocking::unblock(move || rustix::fs::statvfs(&*place)).await.ok().map(|s| Room::new(s.f_blocks * s.f_frsize, s.f_bavail * s.f_frsize));
        let settings = Config::open("freespacenotifierrc");
        let step = match room {
            Some(room) if settings.get("General", "enableNotification", true) => {
                let least = settings.get("General", "minimumSpace", 200i32).clamp(1, 100_000);
                space.look(room, least.into(), settings.get("General", "minimumSpacePercentage", 5i32).clamp(1, 30).into(), Instant::now())
            }
            _ => Step::Nothing,
        };
        match (step, &shown, room) {
            (Step::Show, _, Some(room)) => {
                let words = teller.words(room);
                said.clone_from(&words.text);
                shown = Shown::new(&teller.bus, &event, words).await.unwrap_or_else(|e| {
                    eprintln!("nobody shows that {} is full: {e:#}", teller.place);
                    None
                });
                // Nobody sees it, perhaps because the user has switched such messages off. They can switch them on again.
                if shown.is_none() {
                    space.closed(Instant::now(), true);
                }
            }
            (Step::Change, Some(shown), Some(room)) => {
                let words = teller.words(room);
                if words.text != said {
                    said.clone_from(&words.text);
                    lost(shown.change(&event, words).await);
                }
            }
            (Step::Close, Some(_), _) => {
                if let Some(shown) = shown.take() {
                    lost(shown.close().await);
                }
            }
            _ => {}
        }
        next += OFTEN;
        loop {
            let time = async {
                Timer::at(next).await;
                News::Time
            };
            let answer = async {
                match &mut shown {
                    Some(shown) => News::Answer(shown.answer().await),
                    None => future::pending().await,
                }
            };
            let gone = async {
                // Nobody ever sends anything.
                _ = there.recv().await;
                News::Gone
            };
            match future::or(gone, future::or(answer, time)).await {
                News::Time => break,
                News::Answer(answer) => {
                    shown = None;
                    // Without a panel, nobody has read it.
                    space.closed(Instant::now(), answer == Answer::Gone);
                    if let Err(e) = teller.answer(answer) {
                        eprintln!("can't open {}: {e:#}", teller.place);
                    }
                }
                News::Gone => {
                    if let Some(shown) = shown.take() {
                        lost(shown.close().await);
                    }
                    return Ok(());
                }
            }
        }
    }
}

pub async fn run(bus: Connection) -> Result<()> {
    let system = service::system().await?;
    service::drive(&system, async {
        let mut changes = disks::changes(&system).await?;
        let (names, group) = (Names::new(), text::separators().1);
        // What is dropped here stops the one who watches.
        let mut watched: BTreeMap<String, Sender<()>> = BTreeMap::new();
        loop {
            let mut again = None;
            match disks::objects(&system).await {
                Ok(all) => {
                    let places = places(&all, &names, &fs::read_to_string("/proc/self/mountinfo").unwrap_or_default());
                    watched.retain(|place, _| places.contains_key(place));
                    for (place, name) in places {
                        if watched.contains_key(&place) {
                            continue;
                        }
                        let (here, there) = async_channel::bounded(1);
                        watched.insert(place.clone(), here);
                        let teller = Teller { bus: bus.clone(), texts: Texts::load(NAME), group: group.clone(), place: place.clone(), name };
                        crate::begin(&bus, "space", async move { watch(teller, there).await.with_context(|| place) });
                    }
                }
                Err(e) => {
                    eprintln!("nobody knows the disks: {e:#}");
                    again = Some(OFTEN);
                }
            }
            let again = async { match again { Some(time) => _ = Timer::after(time).await, None => future::pending().await } };
            future::or(changes.next(), again).await;
        }
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Duration = Duration::from_secs(60);

    /// Of 10,000 MiB
    fn free(free: i64) -> Room { Room { all: 10_000, free, percent: free / 100 } }

    #[test]
    fn numbers() {
        assert_eq!(Room::new(100 << 30, (5 << 30) + 1), Room { all: 102_400, free: 5120, percent: 5 });
        assert_eq!((Room::new(0, 0).percent, Room::new(u64::MAX, u64::MAX).percent), (0, 100));
    }

    #[test]
    fn it_gets_worse() {
        let (mut space, now) = (Space::default(), Instant::now());
        let mut look = |room, at| space.look(free(room), 200, 5, now + at * M);
        assert_eq!([look(5000, 0), look(200, 1), look(199, 2), look(198, 3), look(150, 4)], [Step::Nothing, Step::Nothing, Step::Show, Step::Change, Step::Change]);
        space.closed(now + 4 * M, false);
        let mut look = |room, at| space.look(free(room), 200, 5, now + at * M);
        assert_eq!([look(150, 5), look(99, 6), look(98, 7)], [Step::Nothing, Step::Nothing, Step::Show], "half of 199 is 99");
        assert_eq!([look(150, 8), look(200, 9), look(180, 10)], [Step::Change, Step::Close, Step::Show]);
    }

    #[test]
    fn full_from_the_start() {
        let (mut space, now) = (Space::default(), Instant::now());
        assert_eq!(space.look(free(100), 200, 5, now), Step::Show);
        space.closed(now, false);
        assert_eq!(space.look(free(100), 200, 5, now + AGAIN - M), Step::Nothing);
        assert_eq!(space.look(free(100), 200, 5, now + AGAIN), Step::Show, "after an hour");
        space.closed(now + AGAIN, true);
        assert_eq!(space.look(free(100), 200, 5, now + AGAIN + M), Step::Show, "nobody has read it");
    }

    #[test]
    fn small_ones() {
        let mut space = Space::default();
        let room = |free| Room { all: 1000, free, percent: free / 10 };
        assert_eq!([space.look(room(50), 200, 5, Instant::now()), space.look(room(49), 200, 5, Instant::now())], [Step::Nothing, Step::Show]);
    }
}
