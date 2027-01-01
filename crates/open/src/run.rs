// SPDX-FileCopyrightText: 1997-2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: David Faure <faure@kde.org>
// SPDX-FileCopyrightText: Richard J. Moore <rich@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! `kstart` starts a program from the menu or any other, as the desktop does it. It has always said that all went well.
//! `plasma-open-settings` opens a page of the settings.
use crate::address;
use crate::line::Command;
use crate::open::{self, VERSION_OF_KDE};
use crate::start::{self, Outcome, Start};
use saphirre_kde::config::Config;
use saphirre_kde::mime::Types;
use saphirre_kde::openers::{Openers, executable};
use saphirre_kde::options::{AUTHOR, ENTRY, End, Given, HELP, HELP_ALL, LICENSE, Tool, VERSION, with};
use saphirre_kde::text::Texts;

pub const TOOL: Tool = Tool {
    name: "kstart",
    domain: "kstart",
    about: "Utility to launch applications",
    version: VERSION_OF_KDE,
    options: &[
        HELP,
        HELP_ALL,
        VERSION,
        AUTHOR,
        LICENSE,
        ENTRY,
        with(&["application"], "Alternative to <command>: desktop file name to start, e.g. org.kde.kate", "desktopfile"),
        with(&["url"], "Optional URL to pass to the application when using --application", "url"),
    ],
    words: &[["command", "Command to execute", "command"]],
    has_window: true,
    ..Tool::NONE
};

pub fn run(given: &Given) -> Option<End> {
    if open::asks_for_authors(given) {
        return None;
    }
    let settings = Config::open("kstartrc");
    let is_wayland = start::is_wayland(given.platform.as_deref());
    let outcome = if let Some(name) = given.value("application") {
        if name.is_empty() || !start::is_usual(&settings) {
            return None;
        }
        let types = Types::load();
        let all = Openers::load(&types);
        // KDE's says this too, but then waits forever.
        let Some(program) = all.named(name).map(|n| &all.all[n]) else { return Some(End::complains(format!("No such service \"{name}\""), 1)) };
        let address = match given.value("url").filter(|u| !u.is_empty()) {
            Some(typed) => Some(address::whole(typed)?),
            None => None,
        };
        if !saphirre_kde::openers::is_trusted(&program.file) {
            return None;
        }
        open::run(program, address.as_ref(), "", &types, &settings, is_wayland?)
    } else {
        let Some((name, arguments)) = given.words.split_first() else {
            let complaint = format!("\"{}\"\n", Texts::load("kstart").get("", "No command specified"));
            return Some(End { complaint, ..given.help(1) });
        };
        is_wayland?;
        if name.is_empty() || name.contains('/') && !name.starts_with('/') || !start::is_usual(&settings) {
            return None;
        }
        let Some(file) = executable(name) else { return Some(End::complains(format!("Could not find an executable named: \"{name}\""), 0)) };
        Start::file(file.into_os_string().into_string().ok()?, name, arguments, String::new())?.run()
    };
    match outcome {
        Outcome::Runs => Some(End::default()),
        Outcome::Failed(problem) => Some(End::complains(format!("\"{problem}\""), 0)),
        Outcome::Refused => None,
    }
}

/// It has no options, and takes everything for the name of a page.
pub const SETTINGS: Tool = Tool { has_window: true, ..Tool::NONE };
const SHOWS_SETTINGS: &str = "systemsettings";

pub fn settings(given: &Given) -> Option<End> {
    let (page, more) = page(given.words.last()?)?;
    let settings = Config::open("plasma-open-settingsrc");
    // Phones have another program for it.
    if !start::is_usual(&settings) || std::env::var_os("PLASMA_PLATFORM").is_some() {
        return None;
    }
    start::is_wayland(given.platform.as_deref())?;
    let all = Openers::load(&Types::load());
    let program = &all.all[all.named("org.kde.systemsettings")?];
    let file = executable(SHOWS_SETTINGS)?.into_os_string().into_string().ok()?;
    if !saphirre_kde::openers::is_trusted(&program.file) {
        return None;
    }
    let command = Command { name: SHOWS_SETTINGS.into(), words: vec![file, page, "--args".into(), more] };
    match Start::program(program, command, String::new()).run() {
        Outcome::Runs => Some(End::default()),
        Outcome::Failed(problem) => Some(End::complains(problem, 1)),
        Outcome::Refused => None,
    }
}

/// The page, and what it is told. KDE's tells it its own name without the first letter if there is nothing else.
fn page(link: &str) -> Option<(String, String)> {
    let (scheme, rest) = link.split_once(':').unwrap_or(("a", link));
    let is_simple = |t: &str, more: &[u8]| t.bytes().all(|c| c.is_ascii_alphanumeric() || more.contains(&c));
    if scheme.is_empty() || !is_simple(scheme, b"") || scheme.starts_with(|c: char| c.is_ascii_digit()) || !is_simple(rest, b"_-/") {
        return None;
    }
    let (host, path) = match rest.strip_prefix("//") {
        Some(rest) => rest.split_at(rest.find('/').unwrap_or(rest.len())),
        None => ("", rest),
    };
    // Qt has rules for the names of computers, which this is for it.
    if host.starts_with('-') || host.ends_with('-') || host.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let name = if host.is_empty() { path.strip_prefix('/').unwrap_or(path).into() } else { host.to_ascii_lowercase() };
    Some(match name.split_once('/').filter(|(page, _)| !page.is_empty()) {
        Some((page, more)) => (page.into(), more.into()),
        None => (name, path.get(1..).unwrap_or_default().into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages() {
        for (link, name, more) in [("systemsettings://kcm_X/a/b", "kcm_x", "a/b"), ("systemsettings:kcm_x", "kcm_x", "cm_x"), ("kcm_x", "kcm_x", "cm_x"), ("systemsettings:/kcm_x/a", "kcm_x", "a"), ("s://kcm_x", "kcm_x", "")] {
            assert_eq!(page(link), Some((name.into(), more.into())), "{link}");
        }
        assert!(["s://a?b", "s://a b", "s://1", ":a", "s:a:b", "s://-a"].iter().all(|l| page(l).is_none()));
    }
}
