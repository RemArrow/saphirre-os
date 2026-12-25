// SPDX-FileCopyrightText: 2005-2006 Olivier Goffart <ogoffart@kde.org>
// SPDX-FileCopyrightText: 2014-2015 Martin Klapetek <mklapetek@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! Tell people about an event the way they chose in the settings: with a message, a sound, or not at all.
use async_channel::Receiver;
use saphirre_kde::config::Config;
use saphirre_kde::mime::data_folders;
use saphirre_kde::service;
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::thread;
use zbus::Connection;
use zbus::zvariant::Value;

/// The desktop's own events.
const EVENTS: &str = "plasma_workspace";

struct Event {
    user: Config,
    built_in: Config,
    group: String,
}

impl Event {
    fn new(name: &str) -> Self {
        let file = format!("{EVENTS}.notifyrc");
        let mut folders = data_folders().into_iter().map(|f| f.join("knotifications6"));
        let first = folders.next().unwrap_or_default();
        Self { user: Config::without_globals(&file), built_in: Config::at(&file, first, folders.collect(), false), group: format!("Event/{name}") }
    }

    fn text(&self, group: &str, key: &str) -> String { self.user.text(group, key).or_else(|| self.built_in.text(group, key)).unwrap_or_default() }

    fn has(&self, what: &str) -> bool { self.text(&self.group, "Action").split('|').any(|a| a == what) }

    fn sound(&self) -> Option<Receiver<()>> {
        let shared = Config::open("kdeglobals");
        let name = self.text(&self.group, "Sound");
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

/// If a sound plays, what comes back says when it is over.
pub async fn event(bus: &Connection, name: &str, text: &str, stays: bool) -> Option<Receiver<()>> {
    let event = Event::new(name);
    if event.has("Popup") {
        let caption = [event.text("Global", "Name"), event.text("Global", "Comment"), EVENTS.into()].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
        let icon = [event.text(&event.group, "IconName"), event.text("Global", "IconName"), EVENTS.into()].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
        let hints = HashMap::from([("x-kde-appname", Value::from(EVENTS)), ("x-kde-eventId", name.into())]);
        let body = (&caption, 0u32, icon, &caption, text, Vec::<String>::new(), hints, if stays { 0 } else { -1 });
        // The panel shows it, and may hang. Nobody has to wait for that.
        let place = "org.freedesktop.Notifications";
        if let Err(e) = service::tell(bus, [place, "/org/freedesktop/Notifications", place], "Notify", &body).await {
            eprintln!("nobody shows {text:?}: {e}");
        }
    }
    event.sound()
}
