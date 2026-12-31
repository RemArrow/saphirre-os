// SPDX-FileCopyrightText: 2008 Dmitry Suzdalev <dimsuz@gmail.com>
// SPDX-FileCopyrightText: 2017 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2018-2020 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only AND GPL-3.0-or-later

//! One notification: what a program has sent, and what that means.
use crate::hint::{self, Hint, Hints};
use crate::programs::{Events, Programs};
use crate::sender::Sender;
use crate::{limits, markup};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use zbus::Message;

/// Events of programs that have no list of their own
const COMMON: &str = "plasma_workspace";
/// All names that pictures have had, the newest first
const PICTURES: [&str; 3] = ["image-data", "image_data", "icon_data"];
const PICTURE_FILES: [&str; 2] = ["image-path", "image_path"];

pub type Row = BTreeMap<&'static str, Hint>;

/// What `Notify` gets
type Sent<'a> = (&'a str, u32, &'a str, &'a str, &'a str, Vec<&'a str>, HashMap<&'a str, Hint>, i32);

/// As a program has sent it, but not longer than it may be, and with a text that nobody has to clean any more
#[derive(Clone)]
pub struct Words {
    pub app: String,
    pub icon: String,
    pub title: String,
    pub body: String,
    /// Names and labels, one after the other
    pub buttons: Vec<String>,
    pub hints: Hints,
    pub timeout: i32,
}

impl Words {
    /// Also says which one it takes the place of.
    pub fn read(message: &Message) -> zbus::Result<(u32, Self)> {
        let body = message.body();
        let (app, replaces, icon, title, text, buttons, hints, timeout): Sent = body.deserialize()?;
        let name = |text: &str| limits::cut(text, limits::NAME).to_owned();
        // With one too many, nobody knows which name belongs to which label.
        let buttons = if buttons.len() % 2 == 0 { buttons.into_iter().take(limits::BUTTONS).map(name).collect() } else { Vec::new() };
        Ok((replaces, Self {
            app: name(app),
            icon: limits::cut(icon, limits::TITLE).into(),
            title: limits::cut(title, limits::TITLE).into(),
            body: markup::clean(limits::cut(text, limits::BODY)),
            buttons,
            hints: hint::read(hints),
            timeout,
        }))
    }

    fn text(&self, key: &str) -> String { self.hints.get(key).map(Hint::text).unwrap_or_default() }

    fn is(&self, key: &str) -> bool { self.hints.get(key).is_some_and(Hint::is_yes) }

    pub fn drop_pictures(&mut self) { self.hints.retain(|_, h| !matches!(h, Hint::Picture(_))); }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Urgency {
    // KDE's numbers for the panel
    Low = 1,
    Normal = 2,
    Critical = 4,
}

/// The buttons, without those that have a meaning of their own
#[derive(Default)]
struct Buttons {
    names: Vec<String>,
    labels: Vec<String>,
    /// For a click on the notification itself
    default: Option<String>,
    settings: Option<String>,
    reply: Option<String>,
}

impl Buttons {
    fn of(all: &[String]) -> Self {
        let mut buttons = Self::default();
        for [name, label] in all.as_chunks().0 {
            let place = match &**name {
                "default" => &mut buttons.default,
                "settings" => &mut buttons.settings,
                "inline-reply" => &mut buttons.reply,
                _ => &mut None,
            };
            // Only the first one of each counts.
            if place.is_none() && matches!(&**name, "default" | "settings" | "inline-reply") {
                *place = Some(label.clone());
            } else {
                buttons.names.push(name.clone());
                buttons.labels.push(label.clone());
            }
        }
        buttons
    }
}

/// See `Notice::mark`
pub struct Mark {
    texts: [String; 6],
    buttons: Vec<String>,
    urls: Vec<String>,
    time: i64,
}

impl Mark {
    /// Whether a program sends the same again and again. The clock can be set back.
    pub fn repeats(&self, last: &Self) -> bool { (&self.texts, &self.buttons, &self.urls) == (&last.texts, &last.buttons, &last.urls) && self.time.abs_diff(last.time) < 1000 }
}

pub struct Notice {
    pub id: u32,
    /// Its number for the panel. No program has one like that.
    pub shown: u32,
    pub sender: Rc<Sender>,
    pub words: Rc<Words>,
    /// Name of the program, for people
    pub app: String,
    pub app_icon: String,
    /// Name in the icon theme, if it has no picture
    icon: String,
    /// The program in the menu, if it is there
    pub entry: String,
    /// The program in KDE's list of events, and which event
    pub service: String,
    event: String,
    buttons: Buttons,
    pub urgency: Urgency,
    /// In milliseconds. 0 is for good, and -1 is whatever is usual.
    pub timeout: i32,
    pub is_resident: bool,
    /// Tells people that what they did has worked
    pub is_feedback: bool,
    /// Whether the menu shows the program, or its list of events has any
    has_choice: bool,
    created: i64,
    updated: Option<i64>,
    /// It is over, but the history still has it.
    pub is_expired: bool,
    pub is_dismissed: bool,
    /// It came while nobody wanted to be disturbed.
    pub in_quiet: bool,
    /// When it is over by itself, if there is no panel that knows better
    pub ends: Option<Instant>,
}

/// Whether this seems to be a picture. Which kinds the panel can show depends on what is installed.
fn is_picture(file: PathBuf) -> bool {
    let mut start = Vec::new();
    let is_read = File::open(file).is_ok_and(|f| f.metadata().is_ok_and(|m| m.is_file()) && f.take(1024).read_to_end(&mut start).is_ok());
    let starts = [&b"\x89PNG"[..], b"\xff\xd8\xff", b"GIF8", b"BM", b"\0\0\x01\0", b"RIFF"];
    is_read && (starts.iter().any(|s| start.starts_with(s)) || start.windows(4).any(|w| w == b"<svg"))
}

/// What a program means by the path of a picture: the name of an icon, or whether there is such a picture
fn picture(path: &str) -> Result<bool, String> {
    if path.starts_with('/') {
        Ok(is_picture(path.into()))
    } else if path.contains('/') {
        Ok(markup::local(path).is_some_and(is_picture))
    } else {
        Err(path.into())
    }
}

impl Notice {
    pub fn new(id: u32, sender: &Rc<Sender>, mut words: Words, programs: &mut Programs, now: i64) -> Self {
        // In a sandbox, nobody can claim to be another program.
        if let Some(entry) = words.hints.get("desktop-entry").map(Hint::text) && !sender.may_be(&entry) {
            words.hints.insert("desktop-entry".into(), sender.entry().into());
        }
        let service = words.text("x-kde-appname");
        let mut events = Events::of(&service);
        if service != COMMON && !events.entry.is_empty() && !sender.may_be(&events.entry) {
            words.hints.remove("x-kde-appname");
            events = Events::default();
        }
        let is_critical = words.hints.get("urgency").and_then(Hint::number) == Some(2);
        let buttons = Buttons::of(&words.buttons);
        let mut notice = Self {
            id,
            shown: 0,
            sender: sender.clone(),
            app: words.app.clone(),
            app_icon: String::new(),
            icon: String::new(),
            entry: String::new(),
            service: words.text("x-kde-appname"),
            event: words.text("x-kde-eventId"),
            urgency: match words.hints.get("urgency").and_then(Hint::number) {
                Some(0) => Urgency::Low,
                Some(2) => Urgency::Critical,
                _ => Urgency::Normal,
            },
            // Critical ones stay until somebody has seen them.
            timeout: if is_critical { 0 } else { words.timeout },
            is_resident: words.is("resident"),
            is_feedback: words.is("x-kde-user-action-feedback"),
            has_choice: events.has_choice,
            buttons,
            created: now,
            updated: None,
            is_expired: false,
            is_dismissed: false,
            in_quiet: false,
            ends: None,
            words: Rc::new(words),
        };
        notice.find(&notice.words.text("desktop-entry"), programs, &events);
        let shown = notice.words.text("x-kde-display-appname");
        if !shown.is_empty() {
            notice.app = shown;
        }
        notice.look();
        if notice.entry.is_empty() {
            let entry = notice.sender.entry();
            if !entry.is_empty() {
                notice.find(&entry, programs, &events);
                // A name that only is the one of the entry isn't for people.
                if (notice.app.is_empty() || notice.app == entry) && let Some(program) = programs.named(&entry) {
                    notice.app = program.name.clone();
                }
            }
        }
        if notice.app.is_empty() {
            notice.app = limits::cut(&notice.sender.command(), limits::NAME).into();
        }
        notice
    }

    /// The program in the menu
    fn find(&mut self, entry: &str, programs: &mut Programs, events: &Events) {
        let is_common = self.service == COMMON;
        let program = programs.meant(entry);
        if let Some(program) = program {
            self.entry = program.entry.clone();
            self.app_icon = program.icon.clone();
            self.has_choice |= !program.is_hidden;
        }
        if !events.icon.is_empty() && (!is_common || self.app_icon.is_empty()) {
            self.app_icon = events.icon.clone();
        }
        if let Some(program) = program.filter(|_| is_common || self.app.is_empty()) {
            self.app = program.name.clone();
        }
    }

    /// With a picture, the icon is the one of the program. Otherwise it stands where the picture would be.
    fn look(&mut self) {
        let hints = &self.words.hints;
        let mut has_picture = PICTURES.iter().any(|p| matches!(hints.get(*p), Some(Hint::Picture(_))));
        if !has_picture && let Some(path) = PICTURE_FILES.iter().find_map(|p| hints.get(*p)) {
            match picture(&path.text()) {
                Ok(is_there) => has_picture = is_there,
                Err(name) => self.icon = name,
            }
        }
        if self.words.icon.is_empty() {
            return;
        }
        if has_picture {
            self.app_icon.clone_from(&self.words.icon);
        } else {
            self.icon = picture(&self.words.icon).err().unwrap_or_default();
        }
    }

    /// Takes the place of an older one. Nobody should notice more than what is new.
    pub fn follow(&mut self, old: Option<&Self>, now: i64) {
        self.updated = Some(now);
        if let Some(old) = old {
            (self.created, self.shown) = (old.created, old.shown);
            (self.is_expired, self.is_dismissed) = (old.is_expired, old.is_dismissed);
        }
    }

    /// What makes two of them the same for people
    pub fn mark(&self) -> Mark {
        let texts = [&self.app, &self.words.title, &self.words.body, &self.icon, &self.entry, &self.event].map(Clone::clone);
        Mark { texts, buttons: self.buttons.names.clone(), urls: self.urls(), time: self.updated.unwrap_or(self.created) }
    }

    fn urls(&self) -> Vec<String> { self.words.hints.get("x-kde-urls").map(Hint::texts).unwrap_or_default() }

    /// Whether people can choose what happens with those of this program
    pub fn is_configurable(&self) -> bool { self.has_choice || self.buttons.settings.is_some() }

    /// All of it, by the names that Plasma's own lists have for these things
    pub fn row(&self, pops_up: bool, is_remembered: bool) -> Row {
        let hint = |key: &str| self.words.text(key);
        // Programs of KDE say something useful there, others don't expect that anybody sees it.
        let default = self.buttons.default.clone().filter(|_| !["", COMMON].contains(&&*self.service)).unwrap_or_default();
        let mut row = Row::from([
            ("notificationId", self.id.into()),
            ("created", self.created.into()),
            ("summary", (&*self.words.title).into()),
            ("body", (&*self.words.body).into()),
            ("iconName", (&*self.icon).into()),
            ("desktopEntry", (&*self.entry).into()),
            ("notifyRcName", (&*self.service).into()),
            ("applicationName", (&*self.app).into()),
            ("applicationIconName", (&*self.app_icon).into()),
            ("originName", hint("x-kde-origin-name").into()),
            ("actionNames", self.buttons.names.clone().into()),
            ("actionLabels", self.buttons.labels.clone().into()),
            ("hasDefaultAction", self.buttons.default.is_some().into()),
            ("defaultActionLabel", default.into()),
            ("configureActionLabel", self.buttons.settings.clone().unwrap_or_default().into()),
            ("urls", self.urls().into()),
            ("urgency", (self.urgency as i32).into()),
            ("userActionFeedback", self.is_feedback.into()),
            ("timeout", self.timeout.into()),
            ("configurable", self.is_configurable().into()),
            ("expired", self.is_expired.into()),
            ("dismissed", self.is_dismissed.into()),
            ("hasReplyAction", self.buttons.reply.is_some().into()),
            ("replyActionLabel", self.buttons.reply.clone().unwrap_or_default().into()),
            ("replyPlaceholderText", hint("x-kde-reply-placeholder-text").into()),
            ("replySubmitButtonText", hint("x-kde-reply-submit-button-text").into()),
            ("replySubmitButtonIconName", hint("x-kde-reply-submit-button-icon-name").into()),
            ("category", hint("category").into()),
            ("resident", self.is_resident.into()),
            ("transient", self.words.is("transient").into()),
            ("wasAddedDuringInhibition", self.in_quiet.into()),
            ("popsUp", pops_up.into()),
            ("isRemembered", is_remembered.into()),
        ]);
        if let Some(time) = self.updated {
            row.insert("updated", time.into());
        }
        row
    }

    pub fn has_button(&self, name: &str) -> bool {
        match name {
            "default" => self.buttons.default.is_some(),
            "settings" => self.buttons.settings.is_some(),
            _ => self.buttons.names.iter().any(|n| n == name),
        }
    }

    pub fn can_reply(&self) -> bool { self.buttons.reply.is_some() }

    pub fn has_buttons(&self) -> bool { !self.words.buttons.is_empty() }

    /// The program doesn't listen any more, or it has heard that this is over.
    pub fn take_buttons(&mut self) {
        Rc::make_mut(&mut self.words).buttons.clear();
        self.buttons = Buttons::default();
    }

    /// A minute more than the program wants, or than anybody can choose. Usually the panel ends it long before. One that
    /// takes the place of one that is over gets a time of its own, too, as in KDE's lists.
    pub fn deadline(&self, now: Instant) -> Option<Instant> {
        const MINUTE: i64 = 60_000;
        let time = MINUTE + if self.timeout == -1 { 2 * MINUTE } else { self.timeout.into() };
        (self.timeout != 0).then(|| now + Duration::from_millis(time.max(1) as u64))
    }

    /// Bytes of its picture
    pub fn weight(&self) -> usize {
        self.words.hints.values().map(|h| if let Hint::Picture(p) = h { p.6.0.len() } else { 0 }).sum()
    }

    pub fn drop_pictures(&mut self) { Rc::make_mut(&mut self.words).drop_pictures(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sender(sandbox: Option<&str>) -> Rc<Sender> { Rc::new(Sender { name: ":1.1".into(), process: 0, sandbox: sandbox.map(Into::into), program: "x".into() }) }

    fn words(hints: &[(&str, Hint)], buttons: &[&str], timeout: i32) -> Words {
        Words { app: "App".into(), icon: String::new(), title: "Title".into(), body: "Body".into(), buttons: buttons.iter().map(|b| (*b).into()).collect(), hints: hints.iter().map(|(k, v)| ((*k).into(), v.clone())).collect(), timeout }
    }

    fn notice(words: Words) -> Notice { Notice::new(1, &sender(None), words, &mut Programs::default(), 5000) }

    #[test]
    fn what_hints_mean() {
        let one = notice(words(&[("urgency", Hint::Byte(2)), ("resident", true.into()), ("x-kde-origin-name", "Phone".into())], &["default", "Open", "a", "A", "default", "B", "inline-reply", "Answer", "settings", "S"], 7000));
        assert_eq!((one.urgency, one.timeout, one.is_resident, one.is_configurable(), one.can_reply()), (Urgency::Critical, 0, true, true, true));
        assert_eq!((one.buttons.names.join(","), one.buttons.labels.join(",")), ("a,default".into(), "A,B".into()));
        assert!(one.has_button("default") && one.has_button("a") && one.has_button("settings") && !one.has_button("b") && !one.has_button("inline-reply"));
        assert_eq!(one.row(true, false)["originName"], "Phone".into());
        assert_eq!(notice(words(&[("urgency", Hint::Byte(9))], &[], 7000)).urgency, Urgency::Normal);
        let mut one = one;
        one.take_buttons();
        assert!(!one.has_buttons() && !one.is_configurable() && !one.has_button("a"));
    }

    #[test]
    fn times() {
        let (now, second) = (Instant::now(), Duration::from_secs(1));
        let ends = |timeout| notice(words(&[], &[], timeout)).deadline(now).map(|e| e - now);
        assert_eq!([ends(0), ends(-1), ends(5000), ends(i32::MAX)], [None, Some(180 * second), Some(65 * second), Some(Duration::from_millis(60_000 + i32::MAX as u64))]);
        assert_eq!([ends(-59_900), ends(i32::MIN)], [Some(second / 10), Some(second / 1000)]);
    }

    #[test]
    fn the_same_again() {
        let mark = |words: Words, now| Notice::new(1, &sender(None), words, &mut Programs::default(), now).mark();
        let first = mark(words(&[], &["a", "A"], 1), 10_000);
        assert!(mark(words(&[], &["a", "B"], 2), 10_999).repeats(&first) && mark(words(&[], &["a", "B"], 2), 9_001).repeats(&first));
        assert!(!mark(words(&[], &["a", "A"], 1), 11_000).repeats(&first) && !mark(words(&[], &["a", "A"], 1), 9_000).repeats(&first));
        assert!(!mark(words(&[], &["b", "A"], 1), 10_000).repeats(&first) && !mark(words(&[("x-kde-eventId", "e".into())], &["a", "A"], 1), 10_000).repeats(&first));
    }

    #[test]
    fn nobody_leaves_a_sandbox() {
        let of = |sandbox: &str, entry: &str| {
            let one = Notice::new(1, &sender(Some(sandbox)), words(&[("desktop-entry", entry.into())], &[], 1), &mut Programs::default(), 0);
            one.words.text("desktop-entry")
        };
        assert_eq!([of("org.a.Mail", "org.a.Mail"), of("org.a.Mail", "org.a.Mail.Write"), of("org.a.Mail", "org.b.Game"), of("", "org.b.Game")], ["org.a.Mail", "org.a.Mail.Write", "org.a.Mail", ""]);
    }
}
