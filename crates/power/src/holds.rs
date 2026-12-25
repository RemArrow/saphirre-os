// SPDX-FileCopyrightText: 2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2012 Lukáš Tinkl <ltinkl@redhat.com>
// SPDX-FileCopyrightText: 2023 Natalie Clarius <natalie.clarius@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Programs that keep the computer awake: a film keeps the screens on, a download only stops it from sleeping.
use std::collections::{BTreeMap, BTreeSet};
use std::ops::BitOr;
use std::time::{Duration, Instant};

/// Some programs ask for a moment only, for example when a message comes in. That doesn't count.
pub const DELAY: Duration = Duration::from_secs(5);

/// What must not happen. These are the numbers that programs send.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct What(pub u32);

impl What {
    pub const NOTHING: Self = Self(0);
    pub const SLEEP: Self = Self(1);
    /// Dimming the screens, turning them off and locking them.
    pub const SCREENS: Self = Self(4);

    pub fn has(self, other: Self) -> bool { self.0 & other.0 != 0 }

    fn only(self, other: Self) -> Self { Self(self.0 & other.0) }

    /// From the words that logind uses.
    pub fn read(words: &str) -> Self {
        words.split(':').fold(Self::NOTHING, |all, w| match w {
            "sleep" => all | Self::SLEEP,
            "idle" => all | Self::SCREENS,
            _ => all,
        })
    }

    fn words(self) -> String { [(Self::SLEEP, "sleep"), (Self::SCREENS, "idle")].into_iter().filter(|(w, _)| self.has(*w)).map(|(_, t)| t).collect::<Vec<_>>().join(":") }
}

impl BitOr for What {
    type Output = Self;
    fn bitor(self, other: Self) -> Self { Self(self.0 | other.0) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Waiting(Instant),
    /// The user doesn't let this program.
    Refused,
    Active,
}

#[derive(Clone, Debug)]
struct Hold {
    what: What,
    who: String,
    why: String,
    /// Its name on the bus. When that goes away, the program has ended without saying goodbye.
    owner: Option<String>,
    state: State,
}

/// `what`, `who`, `why`, `mode`, and whether it's active (1) and allowed (2)
pub type Listed = (String, String, String, String, u32);

/// One of logind's: `what`, `who`, `why`, `mode`, user and process
pub type Foreign = (String, String, String, String, u32, u32);

/// What others want to hear about, in this order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// Something else than before must not happen.
    Now(What),
    /// The list of all, and maybe the one of those that are active
    Lists { active: bool },
    Added { who: String, why: String },
    Removed { who: String },
}

#[derive(Debug, Default)]
pub struct Holds {
    last: u32,
    all: BTreeMap<u32, Hold>,
    refused: BTreeSet<(String, String)>,
    foreign: BTreeMap<u32, Foreign>,
    locked: bool,
}

impl Holds {
    pub fn new(refused: impl IntoIterator<Item = (String, String)>) -> Self { Self { refused: refused.into_iter().collect(), ..Self::default() } }

    pub fn refused(&self) -> Vec<(String, String)> { self.refused.iter().cloned().collect() }

    /// The number is for giving it back.
    pub fn add(&mut self, what: What, who: &str, why: &str, owner: Option<&str>, now: Instant) -> u32 {
        self.last = self.last.wrapping_add(1);
        self.all.insert(self.last, Hold { what, who: who.into(), why: why.into(), owner: owner.map(Into::into), state: State::Waiting(now + DELAY) });
        self.last
    }

    /// When the next one starts to count.
    pub fn due(&self) -> Option<Instant> {
        self.all.values().filter_map(|h| if let State::Waiting(at) = h.state { Some(at) } else { None }).min()
    }

    pub fn start(&mut self, now: Instant) -> Vec<News> {
        let due: Vec<_> = self.all.iter().filter(|(_, h)| matches!(h.state, State::Waiting(at) if at <= now)).map(|(id, h)| (*id, (h.who.clone(), h.why.clone()))).collect();
        let mut news = Vec::new();
        for (id, name) in due {
            if self.refused.contains(&name) {
                self.set(id, State::Refused);
                news.push(News::Lists { active: false });
            } else {
                self.activate(id, &mut news);
            }
        }
        news
    }

    fn set(&mut self, id: u32, state: State) { self.all.entry(id).and_modify(|h| h.state = state); }

    /// What the active ones forbid, whether or not the screen is locked.
    fn held(&self) -> What {
        self.all.values().filter(|h| h.state == State::Active).fold(What::NOTHING, |all, h| {
            // With the screens on, it can't sleep either.
            all | h.what.only(What::SLEEP | What::SCREENS) | if h.what.has(What::SCREENS) { What::SLEEP } else { What::NOTHING }
        })
    }

    /// What must not happen now. Nobody needs a locked screen to stay on.
    pub fn now(&self) -> What { self.held().only(if self.locked { What::SLEEP } else { What::SLEEP | What::SCREENS }) }

    /// Which part of this must not happen. A film behind a locked screen counts here.
    pub fn forbids(&self, what: What) -> What { self.held().only(what) }

    fn activate(&mut self, id: u32, news: &mut Vec<News>) {
        let before = self.held();
        self.set(id, State::Active);
        let Some(Hold { who, why, .. }) = self.all.get(&id).cloned() else { return };
        if self.held() != before {
            news.push(News::Now(self.now()));
        }
        news.extend([News::Lists { active: true }, News::Added { who, why }]);
    }

    /// `then` is what becomes of it: nothing, or it's refused from now on.
    fn end(&mut self, id: u32, then: Option<State>) -> Vec<News> {
        let before = self.held();
        let Some(hold) = self.all.get(&id).cloned() else { return Vec::new() };
        match then {
            Some(state) => self.set(id, state),
            None => _ = self.all.remove(&id),
        }
        match hold.state {
            State::Waiting(_) => Vec::new(),
            State::Refused => vec![News::Lists { active: false }],
            State::Active => {
                let mut news = vec![News::Lists { active: true }, News::Removed { who: hold.who }];
                if self.held() != before {
                    news.push(News::Now(self.now()));
                }
                news
            }
        }
    }

    /// As KDE's program does, it even says so if nobody has held anything with this number.
    pub fn release(&mut self, id: u32) -> Vec<News> { if self.all.contains_key(&id) { self.end(id, None) } else { vec![News::Lists { active: false }] } }

    fn release_where(&mut self, which: impl Fn(&Hold) -> bool) -> Vec<News> {
        let ids: Vec<_> = self.all.iter().filter(|(_, h)| which(h)).map(|(id, _)| *id).collect();
        ids.into_iter().flat_map(|id| self.release(id)).collect()
    }

    /// A program has left the bus.
    pub fn gone(&mut self, owner: &str) -> Vec<News> { self.release_where(|h| h.owner.as_deref() == Some(owner)) }

    /// The programs on the bus that still hold something
    pub fn owners(&self) -> BTreeSet<&str> { self.all.values().filter_map(|h| h.owner.as_deref()).collect() }

    /// Nothing if that's how it was already, so that nobody has to write it down.
    pub fn allow(&mut self, who: &str, why: &str, allowed: bool) -> Option<Vec<News>> {
        let name = (who.to_owned(), why.to_owned());
        if !(if allowed { self.refused.remove(&name) } else { self.refused.insert(name) }) {
            return None;
        }
        let from = if allowed { State::Refused } else { State::Active };
        let ids: Vec<_> = self.all.iter().filter(|(_, h)| h.who == who && h.why == why && h.state == from).map(|(id, _)| *id).collect();
        let mut news = Vec::new();
        for id in ids {
            if allowed {
                self.activate(id, &mut news);
            } else {
                news.extend(self.end(id, Some(State::Refused)));
            }
        }
        Some(news)
    }

    pub fn lock(&mut self, locked: bool) -> Option<News> {
        let before = self.now();
        self.locked = locked;
        let now = self.now();
        (now != before).then_some(News::Now(now))
    }

    pub fn locked(&self) -> bool { self.locked }

    /// logind has a list of its own. `me` is this process: it holds the lid and the buttons.
    pub fn follow(&mut self, list: &[Foreign], me: u32, now: Instant) -> Vec<News> {
        for foreign in list {
            let (what, who, why, mode, _, process) = foreign;
            let what = What::read(what);
            if mode == "block" && *process != me && what != What::NOTHING && !self.foreign.values().any(|f| f == foreign) {
                let id = self.add(what, who, why, None, now);
                self.foreign.insert(id, foreign.clone());
            }
        }
        let gone: Vec<_> = self.foreign.extract_if(.., |_, f| !list.contains(f)).map(|(id, _)| id).collect();
        gone.into_iter().flat_map(|id| self.release(id)).collect()
    }

    pub fn list(&self, only_active: bool) -> Vec<Listed> {
        let flags = |h: &Hold| match h.state {
            State::Active => Some(3),
            State::Refused if !only_active => Some(0),
            _ => None,
        };
        self.all.values().filter_map(|h| Some((h.what.words(), h.who.clone(), h.why.clone(), "block".into(), flags(h)?))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn later(holds: &mut Holds, now: Instant) -> Vec<News> { holds.start(now + DELAY) }

    #[test]
    fn a_film_and_a_download() {
        let (mut holds, now) = (Holds::default(), Instant::now());
        let film = holds.add(What::SCREENS, "Player", "Film", Some(":1.5"), now);
        assert_eq!((holds.now(), holds.start(now), holds.list(false)), (What::NOTHING, vec![], vec![]), "doesn't count yet");
        let both = What::SLEEP | What::SCREENS;
        assert_eq!(later(&mut holds, now), [News::Now(both), News::Lists { active: true }, News::Added { who: "Player".into(), why: "Film".into() }]);
        let download = holds.add(What::SLEEP, "Browser", "Download", Some(":1.6"), now);
        assert_eq!(later(&mut holds, now).len(), 2, "nothing else is forbidden");
        assert_eq!(holds.lock(true), Some(News::Now(What::SLEEP)));
        assert_eq!(holds.forbids(What::SCREENS), What::SCREENS);
        assert_eq!(holds.lock(false), Some(News::Now(both)));
        assert_eq!(holds.gone(":1.5"), [News::Lists { active: true }, News::Removed { who: "Player".into() }, News::Now(What::SLEEP)]);
        assert_eq!(holds.release(film), [News::Lists { active: false }]);
        assert_eq!(holds.owners().into_iter().collect::<Vec<_>>(), [":1.6"]);
        assert_eq!(holds.release(download).last(), Some(&News::Now(What::NOTHING)));
    }

    #[test]
    fn given_back_at_once() {
        let (mut holds, now) = (Holds::default(), Instant::now());
        let id = holds.add(What::SCREENS, "Chat", "Message", None, now);
        assert_eq!(holds.due(), Some(now + DELAY));
        assert_eq!(holds.release(id), []);
        assert_eq!((holds.due(), later(&mut holds, now)), (None, vec![]));
    }

    #[test]
    fn the_user_says_no() {
        let name = ("Player".to_owned(), "Film".to_owned());
        let (mut holds, now) = (Holds::new([name.clone()]), Instant::now());
        holds.add(What::SCREENS, "Player", "Film", Some(":1.5"), now);
        assert_eq!(later(&mut holds, now), [News::Lists { active: false }]);
        assert_eq!((holds.now(), holds.list(true), holds.list(false)[0].4), (What::NOTHING, vec![], 0));
        assert_eq!(holds.allow("Player", "Film", false), None);
        assert_eq!(holds.allow("Player", "Film", true).unwrap().len(), 3);
        assert_eq!((holds.list(true)[0].4, holds.refused()), (3, vec![]));
        assert_eq!(holds.allow("Player", "Film", false).unwrap().len(), 3);
        assert_eq!((holds.now(), holds.refused()), (What::NOTHING, vec![name]));
        // It can still end by itself.
        assert_eq!(holds.gone(":1.5"), [News::Lists { active: false }]);
        assert_eq!(holds.list(false), []);
    }

    #[test]
    fn logind_has_its_own() {
        let (mut holds, now) = (Holds::default(), Instant::now());
        let one = |what: &str, mode: &str, process| (what.to_owned(), "pacman".to_owned(), "Update".to_owned(), mode.to_owned(), 0, process);
        let list = [one("shutdown:sleep:idle", "block", 7), one("sleep", "delay", 8), one("handle-lid-switch", "block", 9), one("sleep", "block", 10)];
        assert_eq!(holds.follow(&list, 10, now), []);
        assert_eq!(holds.follow(&list, 10, now), []);
        later(&mut holds, now);
        assert_eq!(holds.list(true), [("sleep:idle".into(), "pacman".into(), "Update".into(), "block".into(), 3)]);
        assert_eq!(holds.follow(&list[1..], 10, now).len(), 3);
        assert_eq!(holds.now(), What::NOTHING);
    }
}
