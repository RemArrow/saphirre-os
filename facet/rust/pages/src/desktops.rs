// SPDX-FileCopyrightText: 2018 Eike Hein <hein@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The virtual desktops on their page. The running window manager has the real ones. As long as nobody changes anything on
//! the page, it shows those. After that it shows what somebody wants, and [`Desktops::sync`] makes the window manager have
//! the same, one call after the other: each answer is a change that it tells everybody about, and that leads to the next
//! call. Texts are in UTF-16 as Qt has them.

use std::collections::{BTreeMap, VecDeque};

pub type Text = Vec<u16>;

/// What there is to tell about a desktop.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Name,
    Id,
    Row,
}

/// A call for the window manager
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// A desktop at a place, with the name of the one that is there on the page
    Create,
    /// The one with this number among those of the window manager
    Remove,
    /// The name of the one with this number among all names, see [`Desktops::named`]
    Rename,
    Rows,
}

/// What the page has to do after something has happened, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Everything is different.
    ResetBegins,
    ResetEnds,
    /// One more, at this place
    Added(usize),
    Removed(usize),
    /// All have this part anew, or the one at a place.
    Changed(Part),
    ChangedAt(Part, usize),
    Rows,
    Count,
    Ready,
    UserModified,
    ServerModified,
    /// The window manager didn't answer. If it says true, that was when it got something.
    Failed(bool),
    Call(Call, usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct State {
    ids: Vec<Text>,
    names: BTreeMap<Text, Text>,
    rows: i32,
}

impl State {
    fn name(&self, id: &[u16]) -> &[u16] { self.names.get(id).map_or(&[], Vec::as_slice) }
    fn place(&self, id: &[u16]) -> Option<usize> { self.ids.iter().position(|other| other == id) }
}

#[derive(Clone, Debug)]
pub struct Desktops {
    page: State,
    server: State,
    user_modified: bool,
    server_modified: bool,
    /// Calls without an answer
    pending: usize,
    /// The new one that the window manager was asked for last: the id that the page made up, and the name and place that were
    /// sent
    wanted: Option<(Text, Text, usize)>,
    news: VecDeque<News>,
}

impl Default for Desktops {
    fn default() -> Desktops {
        let nothing = State { rows: -1, ..State::default() };
        Desktops { page: nothing.clone(), server: nothing, user_modified: false, server_modified: false, pending: 0, wanted: None, news: VecDeque::new() }
    }
}

impl Desktops {
    pub fn news(&mut self) -> Option<News> { self.news.pop_front() }

    pub fn len(&self) -> usize { self.page.ids.len() }
    pub fn is_empty(&self) -> bool { self.page.ids.is_empty() }
    pub fn id(&self, place: usize) -> &[u16] { self.page.ids.get(place).map_or(&[], Vec::as_slice) }
    pub fn name(&self, place: usize) -> &[u16] { self.page.name(self.id(place)) }
    pub fn server_id(&self, place: usize) -> &[u16] { self.server.ids.get(place).map_or(&[], Vec::as_slice) }
    /// One of the names, with the desktop that it's for
    pub fn named(&self, number: usize) -> (&[u16], &[u16]) { self.page.names.iter().nth(number).map_or((&[], &[]), |(id, name)| (id, name)) }
    pub fn has_name(&self, name: &[u16]) -> bool { self.page.names.values().any(|other| other == name) }
    pub fn rows(&self) -> i32 { self.page.rows }
    /// The row that a desktop is in, from 1 on
    pub fn row(&self, place: usize) -> i32 {
        let rows = usize::try_from(self.page.rows).unwrap_or(1).max(1);
        (place / self.len().div_ceil(rows).max(1)) as i32 + 1
    }
    pub fn user_modified(&self) -> bool { self.user_modified }
    pub fn server_modified(&self) -> bool { self.server_modified }
    /// One desktop, but room for two rows, as the window manager starts.
    pub fn is_default(&self) -> bool { self.page.rows == 2 && self.len() == 1 }

    fn tell(&mut self, news: News) { self.news.push_back(news); }
    fn set_server_modified(&mut self, modified: bool) {
        self.server_modified = modified;
        self.tell(News::ServerModified);
    }

    pub fn set_rows(&mut self, rows: i32) {
        if self.is_empty() || self.page.rows == rows {
            return;
        }
        self.page.rows = rows;
        self.tell(News::Rows);
        self.tell(News::Changed(Part::Row));
        self.update(false);
    }

    pub fn create(&mut self, id: &[u16], name: &[u16]) {
        if self.is_empty() {
            return;
        }
        self.tell(News::Added(self.len()));
        self.page.ids.push(id.to_vec());
        self.page.names.insert(id.to_vec(), name.to_vec());
        self.tell(News::Count);
        self.update(false);
    }

    pub fn remove(&mut self, id: &[u16]) {
        let Some(place) = self.page.place(id) else { return };
        self.tell(News::Removed(place));
        self.page.ids.remove(place);
        self.page.names.remove(id);
        self.tell(News::Count);
        self.update(false);
    }

    pub fn rename(&mut self, id: &[u16], name: &[u16]) {
        let Some(place) = self.page.place(id) else { return };
        self.page.names.insert(id.to_vec(), name.to_vec());
        self.tell(News::ChangedAt(Part::Name, place));
        self.update(false);
    }

    pub fn defaults(&mut self) {
        self.tell(News::ResetBegins);
        for id in self.page.ids.split_off(1.min(self.len())) {
            self.page.names.remove(&id);
        }
        self.set_rows(2);
        self.tell(News::ResetEnds);
        self.user_modified = true;
        self.update(false);
    }

    /// Back to what the window manager has
    pub fn load(&mut self) {
        self.tell(News::ResetBegins);
        self.page.ids = self.server.ids.clone();
        self.page.names = self.server.names.clone();
        self.set_rows(self.server.rows);
        self.tell(News::ResetEnds);
        self.user_modified = true;
        self.update(false);
    }

    /// All that the window manager has. It says so when the page is opened, and when it comes back after it was gone.
    pub fn answer(&mut self, desktops: impl Iterator<Item = (Text, Text)>, rows: i32) {
        let mut now = State { rows, ..State::default() };
        for (id, name) in desktops {
            now.ids.push(id.clone());
            now.names.insert(id, name);
        }
        if self.server != now {
            if !self.server.ids.is_empty() || self.user_modified {
                self.set_server_modified(true);
            }
            let before = std::mem::replace(&mut self.server, now);
            if self.user_modified && !self.is_empty() {
                let mut is_changed = self.order();
                for place in 0..self.server.ids.len() {
                    if !before.ids.contains(&self.server.ids[place]) {
                        is_changed |= self.join(place).is_some();
                    }
                }
                if is_changed {
                    self.tell(News::ResetBegins);
                    self.tell(News::ResetEnds);
                    self.tell(News::Count);
                }
            }
        }
        // Nobody has changed anything, so what is new is right, even if everything is gone.
        if !self.user_modified || self.is_empty() {
            self.tell(News::ResetBegins);
            self.page = self.server.clone();
            self.tell(News::ResetEnds);
            self.tell(News::Rows);
        }
        self.tell(News::Ready);
    }

    /// The window manager has one more, where it says. `known` is what it calls the desktop in its data, the same as `id`.
    pub fn created(&mut self, id: &[u16], known: &[u16], name: &[u16], place: usize) {
        let len = self.server.ids.len();
        let place = place.min(len);
        self.server.ids.insert(place, id.to_vec());
        self.server.names.insert(known.to_vec(), name.to_vec());
        // The one that was asked for is here now, whether or not the page still has anything of its own. Without a name, the
        // window manager has given it one.
        let wanted = self.wanted.take_if(|(_, sent, at)| (sent.is_empty() || sent == name) && place == len.min(*at));
        if !self.user_modified {
            self.tell(News::Added(place));
            self.follow();
            return;
        }
        // The one that this page asked for only has its real id now.
        if let Some((made_up, ..)) = wanted {
            // Somebody may have removed it from the page meanwhile, and then it goes again.
            if let Some(here) = self.page.place(&made_up) {
                self.page.ids[here] = id.to_vec();
                self.page.names.remove(&made_up);
                self.page.names.insert(id.to_vec(), name.to_vec());
                self.tell(News::ChangedAt(Part::Id, here));
                if self.order() {
                    self.tell(News::Changed(Part::Name));
                }
            }
        } else if let Some(here) = self.join(place) {
            self.tell(News::Added(here));
            self.tell(News::Count);
        }
        self.update(true);
    }

    /// Another program has created the one at this place of the window manager. It's shown here as well: whatever isn't on the
    /// page goes when somebody saves, and nobody has removed this one. Says where it is now.
    fn join(&mut self, place: usize) -> Option<usize> {
        let id = self.server.ids[place].clone();
        if self.page.ids.contains(&id) {
            return None;
        }
        let here = self.server.ids[..place].iter().rev().find_map(|id| self.page.place(id)).map_or(0, |before| before + 1);
        self.page.names.insert(id.clone(), self.server.name(&id).to_vec());
        self.page.ids.insert(here, id);
        Some(here)
    }

    /// Those that the window manager has are in its order here too. All others keep their places. Says whether any has moved.
    fn order(&mut self) -> bool {
        let known: Vec<Text> = self.server.ids.iter().filter(|id| self.page.ids.contains(id)).cloned().collect();
        let places = self.page.ids.iter_mut().filter(|id| self.server.ids.contains(id));
        places.zip(known).fold(false, |moved, (here, id)| std::mem::replace(here, id.clone()) != id || moved)
    }

    pub fn removed(&mut self, id: &[u16]) {
        let Some(place) = self.server.place(id) else { return };
        self.server.ids.remove(place);
        self.server.names.remove(id);
        if self.user_modified {
            self.update(true);
        } else {
            self.tell(News::Removed(place));
            self.follow();
        }
    }

    pub fn renamed(&mut self, id: &[u16], name: &[u16]) {
        let Some(place) = self.server.place(id) else { return };
        self.server.names.insert(id.to_vec(), name.to_vec());
        if self.user_modified {
            self.update(true);
        } else {
            self.follow();
            self.tell(News::ChangedAt(Part::Name, place));
        }
    }

    /// The window manager says this now and then without a change.
    pub fn rows_changed(&mut self, rows: i32) {
        if rows == self.server.rows {
            return;
        }
        self.server.rows = rows;
        if self.user_modified {
            self.update(true);
        } else {
            self.page.rows = rows;
            self.tell(News::Rows);
            self.tell(News::Changed(Part::Row));
        }
    }

    pub fn answered(&mut self, failed: bool) {
        if failed {
            self.wanted = None;
            self.failed();
        }
        self.pending = self.pending.saturating_sub(1);
    }

    /// Something went wrong between here and the window manager.
    pub fn failed(&mut self) {
        let saving = self.pending > 0;
        if saving {
            self.set_server_modified(false);
        }
        self.tell(News::Failed(saving));
    }

    fn follow(&mut self) {
        self.page.ids = self.server.ids.clone();
        self.page.names = self.server.names.clone();
    }

    /// A new one here takes over the one that somebody has removed from its place, with a name of its own. Every other
    /// desktop stays what it is: people have windows there.
    fn adopt(&mut self) {
        if self.is_waiting() {
            return;
        }
        let mut is_changed = false;
        for (here, id) in self.page.ids.iter_mut().zip(&self.server.ids) {
            if here == id {
                continue;
            }
            // From here on the places aren't the same any more.
            if self.server.ids.contains(here) || self.page.names.contains_key(id) {
                break;
            }
            let name = self.page.names.remove(here).unwrap_or_default();
            self.page.names.insert(id.clone(), name);
            here.clone_from(id);
            is_changed = true;
        }
        if is_changed {
            self.tell(News::Changed(Part::Name));
        }
    }

    /// `server`: the window manager has changed something.
    fn update(&mut self, server: bool) {
        // Somebody may have removed some and created as many, and then there is nothing to do.
        if self.len() == self.server.ids.len() && self.page.ids != self.server.ids {
            self.adopt();
        }
        if self.page == self.server {
            self.user_modified = false;
            self.tell(News::UserModified);
            self.set_server_modified(false);
        } else if self.pending > 0 {
            self.set_server_modified(false);
            self.sync();
        } else if server {
            self.set_server_modified(true);
        } else {
            self.user_modified = true;
            self.tell(News::UserModified);
        }
    }

    /// Something else can happen before a new one is there. That's no reason to ask for one more.
    fn is_waiting(&self) -> bool { self.pending > 0 && self.wanted.is_some() }

    fn call(&mut self, call: Call, number: usize) {
        self.pending += 1;
        self.tell(News::Call(call, number));
    }

    /// Asks the window manager for the next thing that is different there. What it does then comes back as a change, and
    /// that asks for the one after it, until everything is the same.
    pub fn sync(&mut self) {
        self.adopt();
        if let Some(gone) = self.server.ids.iter().rposition(|id| !self.page.ids.contains(id)) {
            return self.call(Call::Remove, gone);
        }
        if let Some(new) = self.page.ids.iter().position(|id| !self.server.ids.contains(id)) {
            if !self.is_waiting() {
                self.wanted = Some((self.id(new).to_vec(), self.name(new).to_vec(), new));
                self.call(Call::Create, new);
            }
            return;
        }
        if self.page.names != self.server.names {
            if let Some(number) = self.page.names.iter().position(|(id, name)| name != self.server.name(id)) {
                self.call(Call::Rename, number);
            }
            return;
        }
        if self.page.rows != self.server.rows {
            self.call(Call::Rows, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Text { text.encode_utf16().collect() }
    fn news(desktops: &mut Desktops) -> Vec<News> { std::iter::from_fn(|| desktops.news()).collect() }
    fn names(state: &State) -> Vec<String> { state.ids.iter().map(|id| String::from_utf16_lossy(state.name(id))).collect() }

    fn opened(ids: &[&str], rows: i32) -> Desktops {
        let mut desktops = Desktops::default();
        desktops.answer(ids.iter().map(|id| (utf16(id), utf16(&id.to_uppercase()))), rows);
        news(&mut desktops);
        desktops
    }

    /// Plays the window manager until nobody wants anything any more.
    fn play(desktops: &mut Desktops) -> Vec<Call> {
        let mut calls = Vec::new();
        for number in 0..100 {
            let Some((call, what)) = news(desktops).into_iter().find_map(|news| if let News::Call(call, what) = news { Some((call, what)) } else { None }) else { return calls };
            calls.push(call);
            match call {
                Call::Create => {
                    let (id, name) = (utf16(&format!("real{number}")), desktops.name(what).to_vec());
                    desktops.created(&id, &id, &name, what);
                }
                Call::Remove => {
                    let id = desktops.server_id(what).to_vec();
                    desktops.removed(&id);
                }
                Call::Rename => {
                    let (id, name) = desktops.named(what);
                    let (id, name) = (id.to_vec(), name.to_vec());
                    desktops.renamed(&id, &name);
                }
                Call::Rows => desktops.rows_changed(desktops.rows()),
            }
            desktops.answered(false);
        }
        panic!("it never ends: {calls:?}")
    }

    #[test]
    fn follows_until_somebody_changes_something() {
        let mut desktops = opened(&["a", "b"], 1);
        desktops.created(&utf16("c"), &utf16("c"), &utf16("C"), 1);
        assert_eq!(news(&mut desktops), [News::Added(1)]);
        assert_eq!(names(&desktops.page), ["A", "C", "B"]);
        desktops.rename(&utf16("a"), &utf16("Mail"));
        assert!(desktops.user_modified());
        news(&mut desktops);
        desktops.removed(&utf16("b"));
        assert_eq!(news(&mut desktops), [News::ServerModified]);
        assert!(desktops.server_modified());
        assert_eq!(names(&desktops.page), ["Mail", "C", "B"]);
        desktops.load();
        assert_eq!((names(&desktops.page), desktops.user_modified(), desktops.server_modified()), (vec!["A".to_owned(), "C".to_owned()], false, false));
    }

    #[test]
    fn the_window_manager_gets_one_call_after_the_other() {
        let mut desktops = opened(&["a", "b"], 1);
        desktops.create(&utf16("x"), &utf16("New"));
        desktops.create(&utf16("y"), &utf16("Newer"));
        desktops.rename(&utf16("a"), &utf16("Mail"));
        desktops.set_rows(2);
        news(&mut desktops);
        desktops.sync();
        assert_eq!(play(&mut desktops), [Call::Create, Call::Create, Call::Rename, Call::Rows]);
        assert_eq!(names(&desktops.server), ["Mail", "B", "New", "Newer"]);
        assert_eq!((desktops.page == desktops.server, desktops.pending, desktops.user_modified()), (true, 0, false));

        desktops.defaults();
        news(&mut desktops);
        desktops.sync();
        assert_eq!(play(&mut desktops), [Call::Remove; 3]);
        assert_eq!(names(&desktops.server), ["Mail"]);
        assert!(desktops.is_default());
    }

    #[test]
    fn a_desktop_of_another_program_stays_and_takes_no_place() {
        let mut desktops = opened(&["a", "b"], 1);
        desktops.rename(&utf16("b"), &utf16("Mail"));
        desktops.created(&utf16("x"), &utf16("x"), &utf16("X"), 1);
        assert!(news(&mut desktops).contains(&News::Added(1)));
        assert_eq!((desktops.page.ids.clone(), names(&desktops.page)), (["a", "x", "b"].map(utf16).to_vec(), ["A", "X", "Mail"].map(str::to_owned).to_vec()));
        desktops.sync();
        assert_eq!(play(&mut desktops), [Call::Rename]);
        assert_eq!((desktops.server.ids.clone(), names(&desktops.server)), (["a", "x", "b"].map(utf16).to_vec(), ["A", "X", "Mail"].map(str::to_owned).to_vec()));

        // Also while the page waits for one of its own. It asks for that only once.
        desktops.create(&utf16("made up"), &utf16("New"));
        news(&mut desktops);
        desktops.sync();
        assert_eq!(news(&mut desktops), [News::Call(Call::Create, 3)]);
        desktops.created(&utf16("y"), &utf16("y"), &utf16("Y"), 0);
        desktops.renamed(&utf16("a"), &utf16("Again"));
        assert!(!news(&mut desktops).iter().any(|news| matches!(news, News::Call(..))));
        desktops.created(&utf16("new"), &utf16("new"), &utf16("New"), 3);
        assert_eq!(names(&desktops.page), ["Y", "A", "X", "New", "Mail"]);
        assert_eq!(play(&mut desktops), [Call::Rename]);
        assert!(desktops.page == desktops.server && !desktops.user_modified());
    }

    /// What the page asked for can come after somebody has taken it back. The next one of that name is not that one.
    #[test]
    fn a_late_answer_takes_nothing_with_it() {
        let mut desktops = opened(&["a", "b"], 1);
        desktops.create(&utf16("made up"), &utf16("New"));
        desktops.sync();
        desktops.load();
        desktops.created(&utf16("new"), &utf16("new"), &utf16("New"), 2);
        desktops.answered(false);
        desktops.rename(&utf16("a"), &utf16("Mail"));
        desktops.created(&utf16("x"), &utf16("x"), &utf16("New"), 2);
        assert_eq!(desktops.page.ids, ["a", "b", "x", "new"].map(utf16).to_vec());
        news(&mut desktops);
        desktops.sync();
        assert_eq!(play(&mut desktops), [Call::Rename]);
    }

    #[test]
    fn another_order_changes_no_names() {
        let mut desktops = opened(&["a", "b"], 1);
        desktops.rename(&utf16("a"), &utf16("Mail"));
        desktops.answer(["b", "a"].iter().map(|id| (utf16(id), utf16(&id.to_uppercase()))), 1);
        assert_eq!(names(&desktops.page), ["B", "Mail"]);
        news(&mut desktops);
        desktops.sync();
        assert_eq!(play(&mut desktops), [Call::Rename]);
        assert_eq!((desktops.server.ids.clone(), names(&desktops.server)), (["b", "a"].map(utf16).to_vec(), ["B", "Mail"].map(str::to_owned).to_vec()));
        // Whoever removes the first one and wants a new one has the windows of the second one where they were.
        desktops.remove(&utf16("b"));
        desktops.create(&utf16("made up"), &utf16("New"));
        news(&mut desktops);
        desktops.sync();
        assert_eq!(play(&mut desktops), [Call::Remove, Call::Create]);
        assert_eq!((desktops.server.ids[0].clone(), names(&desktops.server)), (utf16("a"), ["Mail", "New"].map(str::to_owned).to_vec()));
    }

    /// Whatever people and other programs do at the same time: after saving, the window manager has what the page shows, and
    /// everything that nobody has removed here is still there.
    #[test]
    fn nothing_is_lost() {
        let mut random = 1u32;
        let mut roll = move |sides: usize| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (random >> 12) as usize % sides
        };
        for round in 0..4_000 {
            let mut desktops = opened(&["a", "b", "c"], 1);
            let mut removed = Vec::new();
            for number in 0..roll(12) {
                let any = desktops.id(roll(desktops.len())).to_vec();
                let (id, name) = (utf16(&format!("{round} {number}")), utf16(["Mail", "Work", "Play"][roll(3)]));
                match roll(6) {
                    0 => desktops.create(&id, &name),
                    1 if desktops.len() > 1 => {
                        desktops.remove(&any);
                        removed.push(any);
                    }
                    2 => desktops.rename(&any, &name),
                    3 => desktops.created(&id, &id, &name, roll(4)),
                    4 if desktops.server.ids.len() > 1 => {
                        let id = desktops.server_id(roll(desktops.server.ids.len())).to_vec();
                        desktops.removed(&id);
                    }
                    5 => {
                        let mut all: Vec<_> = desktops.server.ids.iter().map(|id| (id.clone(), desktops.server.name(id).to_vec())).collect();
                        let other = roll(all.len());
                        all.swap(0, other);
                        desktops.answer(all.into_iter(), 1);
                    }
                    _ => {}
                }
            }
            let (wanted, before) = (names(&desktops.page), desktops.server.ids.clone());
            news(&mut desktops);
            desktops.sync();
            let calls = play(&mut desktops);
            assert_eq!((names(&desktops.page), names(&desktops.server)), (wanted.clone(), wanted), "{round}: {calls:?}");
            assert!(desktops.page == desktops.server && before.iter().all(|id| desktops.server.ids.contains(id) || removed.contains(id)), "{round}: {calls:?}");
        }
    }

    #[test]
    fn what_makes_no_sense_changes_nothing() {
        let mut desktops = opened(&["a"], 1);
        desktops.removed(&utf16("nobody"));
        desktops.renamed(&utf16("nobody"), &utf16("Name"));
        desktops.remove(&utf16("nobody"));
        assert!(news(&mut desktops).is_empty());
        desktops.created(&utf16("far"), &utf16("far"), &utf16("Far"), usize::MAX);
        assert_eq!(names(&desktops.page), ["A", "Far"]);
        // Another program creates one where the page has nothing any more.
        desktops.remove(&utf16("far"));
        desktops.created(&utf16("more"), &utf16("more"), &utf16("More"), 2);
        assert_eq!((names(&desktops.page), names(&desktops.server)), (vec!["A".to_owned(), "More".to_owned()], vec!["A".to_owned(), "Far".to_owned(), "More".to_owned()]));

        let mut nothing = Desktops::default();
        nothing.create(&utf16("x"), &utf16("X"));
        nothing.set_rows(3);
        assert!(news(&mut nothing).is_empty() && nothing.row(5) > 0);
    }

    #[test]
    fn rows() {
        let row = |count: usize, rows| {
            let ids: Vec<String> = (0..count).map(|id| id.to_string()).collect();
            let desktops = opened(&ids.iter().map(String::as_str).collect::<Vec<_>>(), rows);
            (0..count).map(|place| desktops.row(place)).collect::<Vec<_>>()
        };
        assert_eq!(row(5, 2), [1, 1, 1, 2, 2]);
        assert_eq!(row(3, 0), [1, 1, 1]);
        assert_eq!(row(3, -4), [1, 1, 1]);
        assert_eq!(row(3, i32::MAX), [1, 2, 3]);
    }
}
