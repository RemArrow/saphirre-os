// SPDX-FileCopyrightText: 2018 Michael Heidelbach <ottwolt@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `balooctl6 config`: shows and changes the settings of the search. As with KDE's, a service that runs hears of a change
//! only when it starts the next time, or when somebody asks it to look.
use super::{Words, absolute, save, say};
use crate::filters::{FILTERS, KINDS, VERSION};
use crate::folders::{FILE, Folders, GENERAL, Settings, home};
use anyhow::Result;
use saphirre_kde::config::Config;
use saphirre_kde::mounts;
use std::path::Path;
use std::process::ExitCode;

/// One of the lists, with all that there is to say about it
struct List {
    name: &'static str,
    /// Its key in the settings
    key: &'static str,
    /// Whether they are folders, and then, whether they belong into the index
    folders: Option<bool>,
    about: &'static str,
    /// Without a value
    missing: &'static str,
    /// When it can't be removed, and when it can't be added
    unknown: &'static str,
    known: &'static str,
    /// When the other list of folders has it
    other: &'static str,
}

const LISTS: [List; 4] = [
    List { name: "includeFolders", key: "folders", folders: Some(true), about: "The list of folders which Baloo indexes", missing: "A folder must be provided\n", unknown: "%1 is not in the list of include folders", known: "%1 is already in the list of include folders", other: "%1 is in the list of exclude folders" },
    List { name: "excludeFolders", key: "exclude folders", folders: Some(false), about: "The list of folders which Baloo will never index", missing: "A folder must be provided\n", unknown: "%1 is not in the list of exclude folders", known: "%1 is already in the list of exclude folders", other: "%1 is in the list of include folders" },
    List { name: "excludeFilters", key: FILTER, folders: None, about: "The list of filters which are used to exclude files", missing: "A filter must be provided\n", unknown: "%1 is not in list of exclude filters", known: "Exclude filter is already in the list\n", other: "" },
    List { name: "excludeMimetypes", key: "exclude mimetypes", folders: None, about: "The list of mimetypes which are used to exclude files", missing: "A mimetype must be provided\n", unknown: "%1 is not in list of exclude mimetypes", known: "Exclude mimetype is already in the list\n", other: "" },
];

const FILTER: &str = "exclude filters";
const HIDDEN: (&str, &str) = ("hidden", "Controls if Baloo indexes hidden files and folders");
const CONTENT: (&str, &str) = ("contentIndexing", "Controls if Baloo indexes file content");
/// Its key says the opposite.
const ONLY_NAMES: &str = "only basic indexing";
const HIDDEN_KEY: &str = "index hidden folders";

impl List {
    fn of(name: &str) -> Option<&'static Self> { LISTS.iter().find(|l| l.name.eq_ignore_ascii_case(name)) }

    fn standard(&self) -> Vec<String> {
        let texts = |all: &[&str]| all.iter().map(|t| (*t).to_owned()).collect();
        match (self.folders, self.key) {
            (Some(true), _) => vec![home()],
            (Some(false), _) => Vec::new(),
            (None, FILTER) => texts(FILTERS),
            (None, _) => texts(KINDS),
        }
    }

    /// What is on it now. Folders are those that count: without what the list has twice, and with disks that can go away.
    fn now(&self, config: &Config) -> Vec<String> {
        match self.folders {
            Some(is_in) => Folders::new(Settings::from(config), &mounts::read()).list(is_in).map(Into::into).collect(),
            None => {
                let mut all = config.get(GENERAL, self.key, self.standard());
                if self.key != FILTER {
                    // KDE's shows these in another order each time.
                    all.sort();
                    all.dedup();
                }
                all
            }
        }
    }

    fn set(&self, mut config: Config, all: &[String]) -> Result<()> {
        if self.folders.is_none() {
            config.set_unless(GENERAL, self.key, &all.to_vec(), self.standard());
            if self.key == FILTER && !config.changed().is_empty() {
                // Otherwise the service would put back what somebody has just taken out.
                config.set(GENERAL, "exclude filters version", &VERSION);
            }
        } else if config.get(GENERAL, self.key, self.standard()) != all {
            if *all == self.standard() { config.delete(GENERAL, self.key) } else { config.set_paths(GENERAL, self.key, all) }
        }
        save(config)
    }
}

/// With one slash at the end
fn with_slash(path: &str) -> String { format!("{}/", path.trim_end_matches('/')) }

fn rows(all: &[(&str, String)]) -> String { all.iter().map(|(name, about)| format!("  {name:25}{about}\n")).collect() }

/// The names of what can be shown or changed
fn choices(words: &Words, head: &str, switches: &[(&str, &str)], lists: &[List]) -> ExitCode {
    let all = switches.iter().copied().chain(lists.iter().map(|l| (l.name, l.about))).map(|(name, about)| (name, words.get(about))).collect::<Vec<_>>();
    say(words.get(head) + &rows(&all));
    ExitCode::SUCCESS
}

fn wrong(text: String) -> Result<ExitCode> {
    say(text);
    Ok(ExitCode::FAILURE)
}

fn show(words: &Words, name: &str) -> Result<ExitCode> {
    let config = Config::open(FILE);
    let is_on = if name.eq_ignore_ascii_case(HIDDEN.0) { Some(config.get(GENERAL, HIDDEN_KEY, false)) } else if name.eq_ignore_ascii_case(CONTENT.0) { Some(!config.get(GENERAL, ONLY_NAMES, false)) } else { None };
    if let Some(is_on) = is_on {
        say(if is_on { "yes\n" } else { "no\n" });
    } else if let Some(list) = List::of(name) {
        say(format!("{}:\n{}", list.name, list.now(&config).iter().map(|one| format!("    {one}\n")).collect::<String>()));
    } else {
        return wrong(words.get("Config parameter could not be found\n"));
    }
    Ok(ExitCode::SUCCESS)
}

fn change(words: &Words, name: &str, value: Option<&String>, adds: bool) -> Result<ExitCode> {
    let Some(list) = List::of(name) else { return wrong(words.get("Config parameter could not be found\n")) };
    let Some(value) = value else { return wrong(words.get(list.missing)) };
    let config = Config::open(FILE);
    let mut all = list.now(&config);
    let value = match list.folders {
        None => value.clone(),
        Some(_) if !adds => with_slash(&value.replace("$HOME", &home())),
        Some(_) if !Path::new(value).exists() => return wrong(words.get("Path does not exist\n")),
        Some(_) if !Path::new(value).is_dir() => return wrong(words.get("Path is not a directory\n")),
        Some(_) => with_slash(&absolute(value)),
    };
    if all.contains(&value) == adds {
        let text = if adds { list.known } else { list.unknown };
        // Translators have some of them with the end of the line.
        return wrong(words.fill(text, &[&value]) + if text.ends_with('\n') { "" } else { "\n" });
    }
    if adds {
        let is_in_other = |is_in: bool| LISTS.iter().filter(|l| l.folders == Some(!is_in)).any(|l| l.now(&config).contains(&value));
        if list.folders.is_some_and(is_in_other) {
            return wrong(words.fill(list.other, &[&value]) + "\n");
        }
        all.push(value);
    } else {
        all.retain(|one| *one != value);
    }
    list.set(config, &all).map(|()| ExitCode::SUCCESS)
}

fn yes_or_no(text: &str) -> Option<bool> {
    let is_one_of = |all: [&str; 4]| all.iter().any(|w| w.eq_ignore_ascii_case(text));
    if is_one_of(["true", "y", "yes", "1"]) { Some(true) } else { is_one_of(["false", "n", "no", "0"]).then_some(false) }
}

fn set(words: &Words, name: &str, value: Option<&String>) -> Result<ExitCode> {
    // KDE's wants this one in small letters, and doesn't care with the other.
    let is_hidden = name == HIDDEN.0;
    if !is_hidden && !name.eq_ignore_ascii_case(CONTENT.0) {
        return wrong(words.get("Config parameter could not be found\n"));
    }
    let Some(value) = value else { return wrong(words.get("A value must be provided\n")) };
    let Some(is_on) = yes_or_no(value) else { return wrong(words.get("Invalid value\n")) };
    let mut config = Config::open(FILE);
    config.set_unless(GENERAL, if is_hidden { HIDDEN_KEY } else { ONLY_NAMES }, &(is_on == is_hidden), false);
    save(config).map(|()| ExitCode::SUCCESS)
}

pub fn run(words: &Words, all: &[String]) -> Result<ExitCode> {
    const CHANGE: &str = "The following configuration options may be modified:\n\n";
    let command = all.first().map_or("help", |c| c);
    let (name, value) = (all.get(1), all.get(2));
    match (command, name) {
        ("help", _) => {
            let commands = [("add", "Add a value to config parameter"), ("rm | remove", "Remove a value from a config parameter"), ("list | ls | show", "Show the value of a config parameter"), ("set", "Set the value of a config parameter"), ("help", "Display this help menu")];
            let head = ["The config command can be used to manipulate the Baloo Configuration\n", "Usage: balooctl config <command>\n\n", "Possible Commands:\n"].map(|t| words.get(t)).concat();
            say(head + &rows(&commands.map(|(name, about)| (name, words.get(about)))));
            Ok(ExitCode::SUCCESS)
        }
        ("list" | "ls" | "show", None) => Ok(choices(words, "The following configuration options may be listed:\n\n", &[HIDDEN, CONTENT], &LISTS)),
        ("list" | "ls" | "show", Some(name)) => show(words, name),
        ("add" | "rm" | "remove", None) => Ok(choices(words, CHANGE, &[], &LISTS)),
        ("add" | "rm" | "remove", Some(name)) => change(words, name, value, command == "add"),
        ("set", None) => Ok(choices(words, CHANGE, &[HIDDEN, CONTENT], &[])),
        ("set", Some(name)) => set(words, name, value),
        // KDE's doesn't say anything, either.
        _ => Ok(ExitCode::SUCCESS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        assert_eq!(["Yes", "y", "1", "TRUE", "no", "0", "N", "false", "on", ""].map(yes_or_no), [Some(true), Some(true), Some(true), Some(true), Some(false), Some(false), Some(false), Some(false), None, None]);
        assert_eq!(["/", "/a", "/a//", ""].map(with_slash), ["/", "/a/", "/a/", "/"]);
        assert_eq!(rows(&[("add", "Adds".into())]), "  add                      Adds\n");
    }
}
