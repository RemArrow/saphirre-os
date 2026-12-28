// SPDX-FileCopyrightText: 2016 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2020 Henri Chain <henri.chain@enioka.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! `kde-inhibit` keeps the screen on, or something like that, while a command runs. `kbroadcastnotification` tells
//! something to everybody who is logged in. `kde-systemd-start-condition` says whether a setting wants a service to start.
//! `kinfo` would tell about this computer what the Info Center knows, which isn't part of Saphirre OS.
use crate::open::{VERSION_OF_KDE, asks_for_authors};
use saphirre_kde::config::Config;
use saphirre_kde::options::{AUTHOR, ENTRY, End, Given, HELP, HELP_ALL, LICENSE, Tool, VERSION, flag, with};
use saphirre_kde::text::Texts;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::{env, fs};
use zbus::blocking::Connection;
use zbus::zvariant::Value;

pub const INHIBIT: Tool = Tool {
    name: "kde-inhibit",
    domain: "kde-inhibit",
    about: "Inhibit various desktop functions whilst a command runs",
    options: &[
        flag(&["power"], "Inhibit power management"),
        flag(&["screenSaver"], "Inhibit screensaver"),
        flag(&["nightLight", "colorCorrect"], "Inhibit colour correction (night mode)"),
        flag(&["notifications"], "Inhibit notifications (Do not disturb)"),
        HELP,
        HELP_ALL,
    ],
    words: &[["command", "Command with arguments to run", "command [args...]"]],
    ends_at_word: true,
    ..Tool::NONE
};
/// The option, the name on the bus, the method, and whether it wants to know who asks
const KEEPERS: [(&str, &str, &str, bool); 4] = [
    ("power", "org.freedesktop.PowerManagement.Inhibit", "Inhibit", true),
    ("screenSaver", "org.freedesktop.ScreenSaver", "Inhibit", true),
    ("nightLight", "org.kde.KWin.NightLight", "inhibit", false),
    ("notifications", "org.freedesktop.Notifications", "Inhibit", true),
];

pub fn inhibit(given: &Given) -> Option<End> {
    let Some((name, arguments)) = given.words.split_first() else { return Some(given.help(255)) };
    let reason = Texts::load("kde-inhibit").get("Script as in shell script", "Running Script");
    // All of them count until this ends.
    let bus = Connection::session();
    for (_, service, method, is_told) in KEEPERS.iter().filter(|(option, ..)| given.has(option)) {
        let place = format!("/{}", service.replace('.', "/"));
        let ask = |bus: &Connection| match (is_told, *service) {
            (false, _) => bus.call_method(Some(*service), &*place, Some(*service), *method, &()),
            (_, "org.freedesktop.Notifications") => bus.call_method(Some(*service), &*place, Some(*service), *method, &(&reason, name, BTreeMap::<&str, Value>::new())),
            _ => bus.call_method(Some(*service), &*place, Some(*service), *method, &(&reason, name)),
        };
        let problem = match bus.as_ref().map(ask) {
            Ok(Ok(_)) => continue,
            Ok(Err(zbus::Error::MethodError(kind, text, _))) => text.unwrap_or_else(|| kind.to_string()),
            Ok(Err(e)) => e.to_string(),
            Err(e) => e.to_string(),
        };
        eprintln!("Inhibit failed {problem:?}");
    }
    // KDE's has never said how the command has ended.
    Some(match Command::new(name).args(arguments).status() {
        Ok(_) => End::default(),
        Err(e) => End::complains(format!("{name} doesn't start: {e}"), 0),
    })
}

pub const TELL: Tool = Tool {
    name: "kbroadcastnotification",
    domain: "kbroadcastnotification",
    about: "A tool that emits a notification for all users by sending it on the system DBus",
    version: VERSION_OF_KDE,
    options: &[
        HELP,
        HELP_ALL,
        VERSION,
        AUTHOR,
        LICENSE,
        ENTRY,
        with(&["application"], "Name of the application that should be associated with this notification", "application"),
        with(&["summary"], "A brief one-line summary of the notification", "summary"),
        with(&["icon"], "Icon for the notification", "icon"),
        with(&["uids"], "A comma-separated list of user IDs this notification should be sent to. If omitted, the notification will be sent to all users.", "uids"),
        with(&["timeout"], "Timeout for the notification", "timeout"),
        flag(&["persistent"], "Keep the notification in the history until the user closes it"),
    ],
    words: &[["body", "The actual notification body text", "body"]],
    ..Tool::NONE
};

pub fn tell(given: &Given) -> Option<End> {
    if asks_for_authors(given) {
        return None;
    }
    let mut about: BTreeMap<&str, Value> = BTreeMap::new();
    for (option, name) in [("application", "appName"), ("summary", "summary"), ("icon", "appIcon")] {
        about.extend(given.value(option).map(|v| (name, v.into())));
    }
    let users: Vec<&str> = given.value("uids").unwrap_or_default().split(',').filter(|u| !u.is_empty()).collect();
    if !users.is_empty() {
        about.insert("uids", users.into());
    }
    about.extend(given.value("timeout").and_then(|t| t.trim().parse::<i32>().ok()).map(|t| ("timeout", t.into())));
    if given.has("persistent") {
        about.insert("timeout", 0i32.into());
    }
    if let [text] = &given.words[..] {
        about.insert("body", (&**text).into());
    }
    if about.is_empty() {
        return Some(given.help(1));
    }
    let send = || -> zbus::Result<()> {
        let bus = Connection::system()?;
        bus.emit_signal(None::<&str>, "/org/kde/kbroadcastnotification", "org.kde.BroadcastNotifications", "Notify", &about)?;
        // When the bus answers this, it has read the other, too. KDE's waits for half a second.
        bus.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "GetId", &())?;
        Ok(())
    };
    Some(send().map_or_else(|e| End::complains(format!("nobody gets this: {e}"), 0), |()| End::default()))
}

pub const CONDITION: Tool = Tool {
    about: "Checks start condition for a KDE systemd service",
    options: &[HELP, HELP_ALL, with(&["condition"], "start condition, in the format 'rcfile:group:entry:default'.", "condition")],
    ..Tool::NONE
};

/// It says yes without looking at anything for other desktops.
pub fn is_for_others(tool: &Tool) -> bool {
    let is_condition = tool.about == CONDITION.about;
    is_condition && !env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').any(|d| d.eq_ignore_ascii_case("kde"))
}

pub fn condition(given: &Given) -> Option<End> {
    let Some(text) = given.value("condition") else { return Some(given.help(255)) };
    Some(End::code(u8::from(!is_met(text))))
}

/// Whether a setting says yes. What makes no sense is no reason to say no.
fn is_met(text: &str) -> bool {
    match text.split(':').collect::<Vec<_>>()[..] {
        [file, group, key, usual, ..] if !file.is_empty() && !key.is_empty() => Config::without_globals(file).get(group, key, usual.eq_ignore_ascii_case("true")),
        _ => true,
    }
}

/// It looks at none of its arguments.
pub const INFO: Tool = Tool::NONE;
const PAGE: &str = "kcm_about-distro.so";

/// KDE's asks another program for a page of the Info Center. If somebody has installed that, it still does.
pub fn info(_: &Given) -> Option<End> {
    fn has(folder: &Path, depth: u8) -> bool { fs::read_dir(folder).into_iter().flatten().flatten().any(|e| e.file_name() == PAGE || depth > 0 && e.path().is_dir() && has(&e.path(), depth - 1)) }
    let more = env::var_os("QT_PLUGIN_PATH").unwrap_or_default();
    let is_there = env::split_paths(&more).chain(["/usr/lib/qt6/plugins".into()]).any(|f| ["plasma/kcms", "kcms"].iter().any(|k| has(&f.join(k), 2)));
    (!is_there).then(|| End { complaint: "kinfocenter is not installed\n".into(), ..End::code(1) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions() {
        let file = env::temp_dir().join(format!("saphirre-condition-{}", std::process::id()));
        std::fs::write(&file, "[A b]\nyes=true\nno=false\n").unwrap();
        let met = |rest: &str| is_met(&format!("{}:{rest}", file.display()));
        assert!(met("A b:yes:false") && !met("A b:no:true") && met("A b:x:TRUE") && !met("A b:x:") && !met("B:yes:false:true"));
        assert!(is_met("") && is_met("a:b:c") && is_met(":b:c:false") && is_met("a:b::false"));
        std::fs::remove_file(file).unwrap();
    }
}
