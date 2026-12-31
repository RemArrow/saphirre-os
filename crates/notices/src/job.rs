// SPDX-FileCopyrightText: 2019 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only AND GPL-3.0-or-later

//! One job, such as copying files: how far a program says it is.
use crate::hint::{Hint, Hints};
use crate::interfaces::JOBS;
use crate::{limits, markup};
use crate::notice::Row;
use crate::programs::Programs;
use crate::sender::Sender;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Numbers of the kinds of errors that KDE's programs share
pub const CANCELED: u32 = 1;
pub const DIED: u32 = 175;
/// Short ones never show up, and those in a hurry only wait until they have a title.
const SHORT: Duration = Duration::from_millis(500);
const HURRY: Duration = Duration::from_millis(50);
/// Until then, a program must have stopped what people don't want any more.
pub const PATIENCE: Duration = Duration::from_secs(2);
/// What counts files, bytes and so on, in the words of the first interface for jobs
const UNITS: [(&str, &str); 4] = [("bytes", "Bytes"), ("files", "Files"), ("dirs", "Directories"), ("items", "Items")];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    // KDE's numbers for the panel
    Stopped = 0,
    Running = 1,
    Suspended = 2,
}

/// Where the panel shows it
#[derive(Debug, PartialEq)]
pub enum View {
    None,
    /// The panel hasn't said yet where that is.
    Asked,
    At(String),
}

pub struct Job {
    pub id: u32,
    pub path: String,
    pub sender: Rc<Sender>,
    pub entry: String,
    app: String,
    app_icon: String,
    can_end: bool,
    can_rest: bool,
    is_transient: bool,
    pub state: State,
    pub error: u32,
    pub error_text: String,
    /// All that the program has said, by the names of the third interface for jobs
    all: BTreeMap<&'static str, Hint>,
    /// What the panel doesn't know yet, and whether it is busy with what came before
    news: BTreeMap<&'static str, Hint>,
    pub is_busy: bool,
    pub view: View,
    in_hurry: bool,
    /// When people see it, if they don't see it yet
    pub shows: Option<Instant>,
    /// When it's over, although the program doesn't say so
    pub ends: Option<Instant>,
    created: i64,
    updated: Option<i64>,
}

const TEXTS: [&str; 6] = ["title", "infoMessage", "descriptionLabel1", "descriptionValue1", "descriptionLabel2", "descriptionValue2"];
const COUNTS: [&str; 9] = ["speed", "processedFiles", "processedBytes", "processedDirectories", "processedItems", "totalFiles", "totalBytes", "totalDirectories", "totalItems"];

/// A link the way that Qt writes it for people, without slashes at the end. Nothing if there is none.
fn link(text: &str) -> Option<String> {
    let is_scheme = |s: &str| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let (scheme, rest) = text.split_once(':').filter(|(s, _)| is_scheme(s)).map_or((String::new(), text), |(s, r)| (s.to_ascii_lowercase() + ":", r));
    let (host, path) = match rest.strip_prefix("//") {
        Some(rest) => rest.split_at(rest.find('/').unwrap_or(rest.len())),
        None => ("", rest),
    };
    let short = path.trim_end_matches('/');
    let path = if short.is_empty() && !path.is_empty() { "/" } else { short };
    // Files on this computer always have three slashes.
    let slashes = if rest.starts_with("//") || scheme == "file:" && path.starts_with('/') { "//" } else { "" };
    Some(format!("{scheme}{slashes}{host}{}", readable(path))).filter(|l| !l.is_empty())
}

/// Letters in place of their numbers, except for those that would mean something else then
fn readable(path: &str) -> String {
    let mut parts = path.split('%');
    let mut out = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let byte = part.get(..2).and_then(|two| u8::from_str_radix(two, 16).ok()).filter(|b| b.is_ascii_alphanumeric() || b" -._~".contains(b) || *b >= 0x80);
        match byte {
            Some(byte) => {
                out.push(byte);
                out.extend(&part.as_bytes()[2..]);
            }
            None => out.extend([b"%", part.as_bytes()].concat()),
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| path.into())
}

impl Job {
    /// `can` says whether the program can be stopped (1) and whether it can rest (2).
    pub fn new(id: u32, sender: &Rc<Sender>, entry: &str, can: i32, hints: &Hints, programs: &mut Programs, now: i64) -> Self {
        let entry = if sender.may_be(entry) { limits::cut(entry, limits::NAME).to_owned() } else { sender.entry() };
        let text = |key: &str| hints.get(key).map(|h| limits::cut(&h.text(), limits::NAME).to_owned()).unwrap_or_default();
        let is = |key: &str| hints.get(key).is_some_and(Hint::is_yes);
        let (mut app, mut app_icon) = (text("application-display-name"), text("application-icon-name"));
        if let Some(program) = programs.named(&entry) {
            if app.is_empty() {
                app.clone_from(&program.name);
            }
            if app_icon.is_empty() {
                app_icon.clone_from(&program.icon);
            }
        }
        if app.is_empty() {
            app = limits::cut(&sender.command(), limits::NAME).into();
        }
        let start = Instant::now();
        let mut job = Self {
            id,
            path: format!("{JOBS}/JobView_{id}"),
            sender: sender.clone(),
            entry,
            app,
            app_icon,
            can_end: can & 1 != 0,
            can_rest: can & 2 != 0,
            is_transient: is("transient"),
            state: State::Running,
            error: 0,
            error_text: String::new(),
            all: BTreeMap::new(),
            news: BTreeMap::new(),
            is_busy: false,
            view: View::None,
            in_hurry: is("immediate"),
            shows: Some(start + if is("immediate") { HURRY } else { SHORT }),
            ends: None,
            created: now,
            updated: None,
        };
        job.update(hints);
        job
    }

    /// The names are those of the third interface. Returns whether it goes somewhere else now.
    pub fn update(&mut self, hints: &Hints) -> bool {
        let mut has_moved = false;
        for (name, value) in hints {
            match (&**name, TEXTS.iter().chain(&COUNTS).find(|n| *n == name)) {
                (_, Some(name)) => _ = self.set(name, value.clone()),
                ("percent", _) => _ = self.set("percent", value.clone()),
                ("elapsedTime", _) => _ = self.set("elapsedTime", value.clone()),
                ("destUrl", _) => has_moved |= self.set("destUrl", value.clone()),
                _ => {}
            }
        }
        if let Some(value) = hints.get("suspended") {
            self.rest(value.is_yes());
        }
        has_moved
    }

    /// Returns whether it is something new.
    pub fn set(&mut self, name: &'static str, value: Hint) -> bool {
        let value = match name {
            "percent" => Hint::Count(value.count().try_into().unwrap_or(u32::MAX)),
            "elapsedTime" => Hint::Long(value.number().unwrap_or_default()),
            "destUrl" => link(&value.text()).unwrap_or_default().into(),
            // The panel shows these with all that is in them, also pictures from the internet.
            "infoMessage" => markup::clean(&value.text()).into(),
            _ if TEXTS.contains(&name) => value.text().into(),
            _ => Hint::Large(value.count()),
        };
        let is_new = self.all.get(name).unwrap_or(&nothing(name)) != &value;
        if is_new {
            self.all.insert(name, value.clone());
            self.news.insert(name, value);
        }
        // Then it's worth to be seen.
        if name == "title" && self.in_hurry && !self.text("title").is_empty() && self.shows.is_some() {
            self.shows = Some(Instant::now());
        }
        is_new
    }

    /// In the words of the first two interfaces
    pub fn amount(&mut self, is_total: bool, amount: u64, unit: &str) {
        let Some((_, name)) = UNITS.iter().find(|(u, _)| *u == unit) else { return };
        let name = format!("{}{name}", if is_total { "total" } else { "processed" });
        if let Some(name) = COUNTS.iter().find(|c| **c == name) {
            self.set(name, amount.into());
        }
    }

    /// The first interface wants a link here. If it isn't one, it's meant to be a file.
    pub fn go(&mut self, to: &Hint) -> bool {
        let to = to.text();
        let is_link = link(&to).is_some_and(|l| l.contains(':') && !l.starts_with(['/', ':']));
        self.set("destUrl", if is_link { to } else { format!("file:{to}") }.into())
    }

    pub fn rest(&mut self, is_resting: bool) {
        let state = if is_resting { State::Suspended } else { State::Running };
        if self.state != state {
            self.state = state;
            self.news.insert("suspended", is_resting.into());
        }
    }

    fn text(&self, name: &'static str) -> String { self.all.get(name).map(Hint::text).unwrap_or_default() }

    fn count(&self, name: &'static str) -> u64 { self.all.get(name).map(Hint::count).unwrap_or_default() }

    /// Where the program has said that it goes. The panel's popups also guess it from the second description, but its
    /// lists and what it tells everybody about places don't.
    pub fn goes_to(&self) -> Option<String> { Some(self.text("destUrl")).filter(|t| !t.is_empty()) }

    /// It's over. Returns whether people still want to see it.
    pub fn stop(&mut self, error: u32, text: &str, now: i64) -> bool {
        (self.error, self.error_text) = (error, markup::clean(limits::cut(text, limits::TITLE)));
        // Those in a hurry are seen also if they are over already.
        if self.in_hurry && self.shows.is_some() {
            self.shows = Some(Instant::now());
        }
        (self.state, self.ends, self.updated) = (State::Stopped, None, Some(now));
        error != CANCELED && (error != 0 || !self.is_transient)
    }

    /// Whether it was over before anybody saw it
    pub fn was_short(&self) -> bool { self.shows.is_some() && self.state == State::Stopped && !self.in_hurry }

    /// What to ask the panel for: which program, what it can do, and everything about the job
    pub fn request(&mut self) -> (String, i32, BTreeMap<&'static str, Hint>) {
        self.news.clear();
        let mut hints = self.all.clone();
        hints.insert("application-display-name", if self.app.is_empty() { " ".into() } else { (&*self.app).into() });
        hints.insert("application-icon-name", (&*self.app_icon).into());
        hints.insert("transient", self.is_transient.into());
        // It has waited long enough here.
        hints.insert("immediate", true.into());
        if self.state == State::Suspended {
            hints.insert("suspended", true.into());
        }
        self.view = View::Asked;
        (self.entry.clone(), i32::from(self.can_end) | i32::from(self.can_rest) << 1, hints)
    }

    /// What the panel should hear now, if it can
    pub fn news(&mut self) -> Option<(String, BTreeMap<&'static str, Hint>)> {
        let View::At(path) = &self.view else { return None };
        (!self.is_busy && !self.news.is_empty()).then(|| (path.clone(), std::mem::take(&mut self.news)))
    }

    /// See `Notice::row`
    pub fn row(&self, pops_up: bool, is_remembered: bool) -> Row {
        let mut row = Row::from([
            ("notificationId", self.id.into()),
            ("created", self.created.into()),
            ("summary", self.text("title").into()),
            ("desktopEntry", (&*self.entry).into()),
            ("applicationName", (&*self.app).into()),
            ("applicationIconName", (&*self.app_icon).into()),
            ("jobState", (self.state as i32).into()),
            ("percentage", (self.count("percent") as i32).into()),
            ("jobError", (self.error as i32).into()),
            ("killable", self.can_end.into()),
            ("suspendable", self.can_rest.into()),
            ("timeout", if self.state == State::Stopped && self.error == 0 { -1 } else { 0 }.into()),
            ("closable", (self.state == State::Stopped).into()),
            ("destUrl", self.goes_to().unwrap_or_default().into()),
            ("errorText", (&*self.error_text).into()),
            ("elapsedTime", self.all.get("elapsedTime").cloned().unwrap_or(Hint::Long(0))),
            ("popsUp", pops_up.into()),
            ("isRemembered", is_remembered.into()),
        ]);
        row.extend(COUNTS.map(|name| (name, Hint::Large(self.count(name)))));
        row.extend(TEXTS[1..].iter().map(|name| (*name, self.text(name).into())));
        if let Some(time) = self.updated {
            row.insert("updated", time.into());
        }
        row
    }
}

/// What it is before a program says something else
fn nothing(name: &str) -> Hint {
    match name {
        "percent" => Hint::Count(0),
        "elapsedTime" => Hint::Long(0),
        "destUrl" => "".into(),
        _ if TEXTS.contains(&name) => "".into(),
        _ => Hint::Large(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(hints: &[(&str, Hint)]) -> Job {
        let sender = Rc::new(Sender { name: ":1.1".into(), process: 0, sandbox: None, program: "x".into() });
        Job::new(7, &sender, "", 3, &all(hints), &mut Programs::default(), 0)
    }

    fn all(hints: &[(&str, Hint)]) -> Hints { hints.iter().map(|(k, v)| ((*k).into(), v.clone())).collect() }

    #[test]
    fn links() {
        for (from, to) in [("file:///a/b//", "file:///a/b"), ("file:/a", "file:///a"), ("file:///", "file:///"), ("smb://host/x/", "smb://host/x"), ("trash:/", "trash:/"), ("/a/", "/a"), ("file:///a%20b%2Fc%C3%A9%zz", "file:///a b%2Fcé%zz"), ("FILE:///a%FFb", "file:///a%FFb")] {
            assert_eq!(link(from).as_deref(), Some(to), "{from}");
        }
        assert_eq!(link(""), None);
    }

    #[test]
    fn where_it_goes() {
        let mut one = job(&[("totalFiles", 1.into()), ("descriptionValue2", "/home/a/b.txt".into())]);
        assert_eq!(one.goes_to(), None);
        assert!(one.go(&"".into()) && one.goes_to().is_some());
        assert!(one.go(&"/tmp/x/".into()) && !one.go(&"file:///tmp/x".into()));
        assert_eq!(one.goes_to().as_deref(), Some("file:///tmp/x"));
        one.amount(true, 2, "files");
        assert!(one.update(&all(&[("destUrl", "".into())])));
        assert_eq!(one.goes_to(), None);
    }

    #[test]
    fn only_news() {
        let mut one = job(&[("title", "Copying".into()), ("percent", 5.into())]);
        assert!(one.news().is_none());
        let (_, can, hints) = one.request();
        assert_eq!((can, &hints["title"], &hints["percent"]), (3, &"Copying".into(), &Hint::Count(5)));
        one.update(&all(&[("title", "Copying".into()), ("percent", 6.into()), ("nonsense", 1.into())]));
        assert!(one.news().is_none());
        one.view = View::At("/x".into());
        assert_eq!(one.news(), Some(("/x".into(), BTreeMap::from([("percent", Hint::Count(6))]))));
        assert!(one.news().is_none());
        one.update(&all(&[("percent", 7.into()), ("suspended", true.into()), ("infoMessage", "<img src='http://a.b/c'/>x".into())]));
        one.is_busy = true;
        assert!(one.news().is_none());
        one.is_busy = false;
        assert_eq!(one.news().unwrap().1.keys().copied().collect::<Vec<_>>(), ["infoMessage", "percent", "suspended"]);
        assert_eq!(one.text("infoMessage"), "<img alt=\"\"/>x");
    }

    #[test]
    fn how_it_ends() {
        assert!(job(&[]).stop(0, "", 1) && !job(&[]).stop(CANCELED, "", 1) && !job(&[("transient", true.into())]).stop(0, "", 1) && job(&[("transient", true.into())]).stop(5, "x", 1));
        let mut short = job(&[]);
        short.stop(0, "", 1);
        let mut hurry = job(&[("immediate", true.into())]);
        hurry.stop(0, "", 1);
        assert!(short.was_short() && !hurry.was_short() && hurry.shows.is_some_and(|s| s <= Instant::now()));
    }
}
