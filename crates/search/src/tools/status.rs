// SPDX-FileCopyrightText: 2015 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `balooctl6 status`: what the service is doing, or how far it is with some files.
use super::control::{PLANS, READS, is_running};
use super::{Words, absolute, complain, on_bus, say};
use crate::desk::State;
use crate::disk::{Disk, is_file, is_folder};
use crate::folders::{Folders, Settings};
use crate::index::{Id, Known};
use crate::store::{Look, Store, Table};
use anyhow::Result;
use saphirre_kde::text::fill;
use saphirre_kde::{mounts, service};
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use zbus::Connection;
use zbus::zvariant::OwnedValue;

const FORMATS: [&str; 3] = ["simple", "json", "multiline"];
/// More of those that nobody can read aren't counted.
const MOST_FAILED: usize = 100;

/// How far a file is, for people, in one line, and for programs
#[derive(Debug, PartialEq)]
struct Stage {
    lines: &'static [&'static str],
    short: &'static str,
    /// Whether somebody looks into it, too
    level: &'static str,
    state: &'static str,
}

const LEFT_OUT: Stage = Stage { lines: &["Basic Indexing: Disabled"], short: "Indexing disabled", level: "none", state: "disabled" };
const NEW: Stage = Stage { lines: &["Basic Indexing: Scheduled", "Content Indexing: Scheduled"], short: "Basic and Content indexing scheduled", level: "content", state: "scheduled" };
const NEW_NAME: Stage = Stage { lines: &["Basic Indexing: Scheduled"], short: "Basic indexing scheduled", level: "basic", state: "scheduled" };
const NAME_KNOWN: Stage = Stage { lines: &["Basic Indexing: Done"], short: "Basic indexing done", level: "basic", state: "done" };
const UNREAD: Stage = Stage { lines: &["Basic Indexing: Done", "Content Indexing: Scheduled"], short: "Content indexing scheduled", level: "content", state: "scheduled" };
const FAILED: Stage = Stage { lines: &["Basic Indexing: Done", "Content Indexing: Failed"], short: "Content indexing failed", level: "content", state: "failed" };
const DONE: Stage = Stage { lines: &["Basic Indexing: Done", "Content Indexing: Done"], short: "Content indexing done", level: "content", state: "done" };

fn stage(look: &Look, folders: &Folders, id: Id, path: &str, is_folder: bool) -> Result<Stage> {
    if !folders.wants(path) {
        return Ok(LEFT_OUT);
    }
    let is_known = look.has(id)?;
    if is_folder || folders.only_names() {
        return Ok(if is_known { NAME_KNOWN } else { NEW_NAME });
    }
    let is_in = |table| look.contains(table, &id.to_ne_bytes());
    Ok(if !is_known { NEW } else if is_in(Table::Unread)? { UNREAD } else if is_in(Table::Failed)? { FAILED } else { DONE })
}

/// What KDE calls a state, by its number
pub fn state(words: &Words, state: i32) -> String {
    const NAMES: [(State, &str); 11] = [
        (State::Idle, "Idle"), (State::Suspended, "Suspended"), (State::First, "Initial Indexing"), (State::New, "Indexing new files"), (State::Changed, "Indexing modified files"), (State::Properties, "Indexing Extended Attributes"),
        (State::Reading, "Indexing file content"), (State::Checking, "Checking for unindexed files"), (State::Cleaning, "Checking for stale index entries"), (State::OnBattery, "Idle (Powersave)"), (State::Starting, "Starting"),
    ];
    let name = NAMES.iter().find(|(s, _)| *s as i32 == state).map_or(if state == 10 { "Not Running" } else { "Unknown" }, |n| n.1);
    words.states.get("", name)
}

pub async fn property(bus: &Connection, [name, path, interface]: service::Place<'_>, what: &str) -> Option<OwnedValue> {
    service::ask(bus, [name, path, "org.freedesktop.DBus.Properties"], "Get", &(interface, what)).await.ok()?.body().deserialize().ok()
}

/// Nothing if the service isn't running
async fn now(bus: &Connection, words: &Words) -> Option<String> {
    if !is_running(bus).await {
        return None;
    }
    let file = property(bus, READS, "currentFile").await.and_then(|v| String::try_from(v).ok()).filter(|f| !f.is_empty());
    let number = if file.is_some() { State::Reading as i32 } else { property(bus, PLANS, "state").await.and_then(|v| v.try_into().ok()).unwrap_or_default() };
    let mut text = words.fill("Indexer state: %1", &[&state(words, number)]) + "\n";
    if let Some(file) = file {
        text += &(fill(&words.texts.get("currently indexed file", "Indexing: %1"), &[&file]) + "\n");
    }
    Some(text)
}

fn about_all(words: &Words, look: &Look) -> Result<()> {
    let now = on_bus(async |bus: &Connection| Ok(now(bus, words).await)).ok().flatten();
    say(now.map_or_else(|| words.get("Baloo File Indexer is not running\n"), |now| words.get("Baloo File Indexer is running\n") + &now));
    let counts = [("Total files indexed: %1", look.count(Table::Words)?), ("Files waiting for content indexing: %1", look.unread()?), ("Files failed to index: %1", look.count(Table::Failed)?.min(MOST_FAILED))];
    for (text, count) in counts {
        say(words.fill(text, &[&words.whole(count)]) + "\n");
    }
    let size = fs::metadata(crate::data()?.join("index")).map_or(0, |m| m.len());
    say(if size > 0 { words.fill("Current size of index is %1", &[&words.size(size)]) + "\n" } else { words.get("Index does not exist yet\n") });
    Ok(())
}

pub fn run(words: &Words, format: &str, files: &[String]) -> Result<ExitCode> {
    if !FORMATS.contains(&format) {
        complain(words.fill("Output format \"%1\" is invalid, use one of:\n", &[format]));
        let item = words.texts.get("bullet list item with output format", "- %1\n");
        FORMATS.iter().for_each(|f| complain(fill(&item, &[f])));
        return Ok(ExitCode::FAILURE);
    }
    let settings = Settings::load();
    if !settings.is_on {
        complain(words.fill("Baloo is currently disabled. To enable, please run %1\n", &["balooctl enable"]));
        return Ok(ExitCode::FAILURE);
    }
    let Ok(store) = Store::open_to_look(&crate::data()?) else {
        complain(words.get("Baloo Index could not be opened\n"));
        return Ok(ExitCode::FAILURE);
    };
    let look = store.look()?;
    if files.is_empty() {
        return about_all(words, &look).map(|()| ExitCode::SUCCESS);
    }
    let (folders, disk) = (Folders::new(settings, &mounts::read()), Disk::new());
    let mut all = Vec::new();
    for file in files {
        let path = absolute(file);
        // For KDE's, a link that leads nowhere isn't there.
        let Some((id, stat)) = disk.look(path.as_bytes()).filter(|_| Path::new(&path).exists()) else {
            complain(words.fill("Ignoring non-existent file %1", &[&path]) + "\n");
            continue;
        };
        if !is_file(&stat) && !is_folder(&stat) {
            complain(words.fill("Ignoring symlink/special file %1", &[&path]) + "\n");
            continue;
        }
        let stage = stage(&look, &folders, id, &path, is_folder(&stat))?;
        match format {
            "simple" => say(format!("{}: {path}\n", stage.short)),
            "json" => all.push(json(&path, &stage)?),
            _ => {
                say(words.fill("File: %1", &[&path]) + "\n");
                stage.lines.iter().for_each(|line| say(words.get(line) + "\n"));
            }
        }
    }
    if format == "json" {
        say(if all.is_empty() { "[\n]\n".to_owned() } else { format!("[\n{}\n]\n", all.join(",\n")) });
    }
    Ok(ExitCode::SUCCESS)
}

/// The way that Qt writes it
fn json(path: &str, stage: &Stage) -> Result<String> {
    Ok(format!("    {{\n        \"file\": {},\n        \"indexing\": \"{}\",\n        \"status\": \"{}\"\n    }}", serde_json::to_string(path)?, stage.level, stage.state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{Edit, File};

    #[test]
    fn how_far_files_are() -> Result<()> {
        let place = tempfile::tempdir()?;
        let store = Store::open(place.path())?;
        let mut edit = Edit::new(store.change()?);
        for (id, path) in [(1, "/home"), (2, "/home/read"), (3, "/home/unread"), (4, "/home/broken")] {
            edit.add(&File { id, parent: u64::from(id > 1), path: path.into(), is_unread: id > 2, ..File::default() }, &|_: &[u8]| Some(1))?;
        }
        edit.give_up(4)?;
        edit.commit()?;
        let look = store.look()?;
        for (only_names, all) in [(false, [NAME_KNOWN, DONE, UNREAD, FAILED, NEW, LEFT_OUT]), (true, [NAME_KNOWN, NAME_KNOWN, NAME_KNOWN, NAME_KNOWN, NEW_NAME, LEFT_OUT])] {
            let folders = Folders::new(Settings::only(vec!["/home".into()], Vec::new(), only_names), &[]);
            let now = [(1, "/home"), (2, "/home/read"), (3, "/home/unread"), (4, "/home/broken"), (5, "/home/new"), (6, "/etc")].map(|(id, path)| stage(&look, &folders, id, path, id == 1).unwrap());
            assert_eq!(now, all);
        }
        Ok(())
    }
}
