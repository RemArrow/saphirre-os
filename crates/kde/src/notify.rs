// SPDX-FileCopyrightText: 2005-2006 Olivier Goffart <ogoffart@kde.org>
// SPDX-FileCopyrightText: 2014-2015 Martin Klapetek <mklapetek@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! Tell people about something the way they chose in the settings: with a message, a sound, or not at all. What there is
//! to choose is in the `.notifyrc` file of each program.
use crate::config::Config;
use crate::mime::data_folders;
use crate::service::Place;
use async_channel::Receiver;
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::thread;
use zbus::zvariant::Value;

/// Who shows messages. What `message` gives is for its `Notify`.
pub const PLACE: Place = ["org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications"];

pub type Message = (String, u32, String, String, String, Vec<String>, HashMap<&'static str, Value<'static>>, i32);

/// What a message says, apart from what is in the file.
#[derive(Default)]
pub struct Words {
    /// If it is empty, the name of the program.
    pub title: String,
    pub text: String,
    /// If it is empty, the one from the file.
    pub icon: String,
    /// Texts on buttons. The first one is number 1.
    pub buttons: Vec<String>,
    /// Until somebody closes it.
    pub stays: bool,
}

pub struct Event {
    user: Config,
    built_in: Config,
    program: String,
    name: String,
}

impl Event {
    pub fn new(program: &str, name: &str) -> Self {
        let file = format!("{program}.notifyrc");
        let mut folders = data_folders().into_iter().map(|f| f.join("knotifications6"));
        let first = folders.next().unwrap_or_default();
        Self { user: Config::without_globals(&file), built_in: Config::at(&file, first, folders.collect(), false), program: program.into(), name: name.into() }
    }

    fn text(&self, group: &str, key: &str) -> String { self.user.translated(group, key).or_else(|| self.built_in.translated(group, key)).unwrap_or_default() }

    fn own(&self, key: &str) -> String { self.text(&format!("Event/{}", self.name), key) }

    fn has(&self, what: &str) -> bool { self.own("Action").split('|').any(|a| a == what) }

    /// Nothing if people don't want to see it.
    pub fn message(&self, words: Words) -> Option<Message> {
        if !self.has("Popup") {
            return None;
        }
        let first = |all: [String; 3]| all.into_iter().find(|t| !t.is_empty()).unwrap_or_default();
        let caption = first([self.text("Global", "Name"), self.text("Global", "Comment"), self.program.clone()]);
        let icon = if words.icon.is_empty() { first([self.own("IconName"), self.text("Global", "IconName"), self.program.clone()]) } else { words.icon };
        let title = if words.title.is_empty() { caption.clone() } else { words.title };
        let buttons = (1..).zip(words.buttons).flat_map(|(n, text)| [n.to_string(), text]).collect();
        let mut hints = HashMap::from([("x-kde-appname", self.program.clone().into()), ("x-kde-eventId", self.name.clone().into())]);
        let urgency = [("Low", 0), ("Normal", 1), ("High", 1), ("Critical", 2)].iter().find(|(name, _)| *name == self.own("Urgency"));
        hints.extend(urgency.map(|(_, n)| ("urgency", Value::I32(*n))));
        Some((caption, 0, icon, title, words.text, buttons, hints, if words.stays { 0 } else { -1 }))
    }

    /// Plays it, if there is one. What comes back says when it is over.
    pub fn sound(&self) -> Option<Receiver<()>> {
        let shared = Config::open("kdeglobals");
        let name = self.own("Sound");
        if !self.has("Sound") || name.is_empty() || !shared.get("Sounds", "Enable", true) {
            return None;
        }
        let theme = shared.get("Sounds", "Theme", "ocean".to_owned());
        let (sender, over) = async_channel::bounded(1);
        thread::spawn(move || {
            let player = Command::new("canberra-gtk-play").args(["--id", &name]).args(["--property", &format!("canberra.xdg-theme.name={theme}")]).stdin(Stdio::null()).status();
            if !player.as_ref().is_ok_and(|s| s.success()) {
                eprintln!("no sound: {player:?}");
            }
            let _ = sender.try_send(());
        });
        Some(over)
    }
}
