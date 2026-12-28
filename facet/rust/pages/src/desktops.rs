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
    news: VecDeque<News>,
}

impl Default for Desktops {
    fn default() -> Desktops {
        let nothing = State { rows: -1, ..State::default() };
        Desktops { page: nothing.clone(), server: nothing, user_modified: false, server_modified: false, pending: 0, news: VecDeque::new() }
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
            self.server = now;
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
        let place = place.min(self.server.ids.len());
        self.server.ids.insert(place, id.to_vec());
        self.server.names.insert(known.to_vec(), name.to_vec());
        if !self.user_modified {
            self.tell(News::Added(place));
            self.follow();
            return;
        }
        // Somebody created it here, and only now it has its real id. If another program did, there may be nothing here.
        if let Some(here) = self.page.ids.get_mut(place) {
            let dummy = std::mem::replace(here, id.to_vec());
            self.page.names.remove(&dummy);
            self.page.names.insert(id.to_vec(), name.to_vec());
            self.tell(News::ChangedAt(Part::Id, place));
        }
        self.update(true);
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

    /// Those with the same place are the same, whatever they are called: new ones here only have an id that the page made up.
    fn adopt(&mut self) {
        for (place, id) in self.page.ids.iter_mut().zip(&self.server.ids) {
            let old = std::mem::replace(place, id.clone());
            let name = self.page.names.remove(&old).unwrap_or_default();
            self.page.names.insert(id.clone(), name);
        }
        self.tell(News::Changed(Part::Name));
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

    fn call(&mut self, call: Call, number: usize) {
        self.pending += 1;
        self.tell(News::Call(call, number));
    }

    /// Asks the window manager for the next thing that is different there. What it does then comes back as a change, and
    /// that asks for the one after it, until everything is the same.
    pub fn sync(&mut self) {
        if self.len() > self.server.ids.len() {
            return self.call(Call::Create, self.server.ids.len());
        }
        if self.len() < self.server.ids.len() && let Some(gone) = self.server.ids.iter().rposition(|id| !self.page.ids.contains(id)) {
            return self.call(Call::Remove, gone);
        }
        self.adopt();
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
        assert_eq!((names(&desktops.page), names(&desktops.server)), (vec!["A".to_owned()], vec!["A".to_owned(), "Far".to_owned(), "More".to_owned()]));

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
