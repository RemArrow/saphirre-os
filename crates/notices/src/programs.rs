// SPDX-FileCopyrightText: 2008 Dmitry Suzdalev <dimsuz@gmail.com>
// SPDX-FileCopyrightText: 2018-2019 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2025 Volker Krause <vkrause@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only AND GPL-3.0-or-later

//! What the menu says about the programs that send something, and what KDE's programs say about their notifications. The
//! menu is only read again when one of its folders has changed.
use saphirre_kde::config::Config;
use saphirre_kde::menu;
use saphirre_kde::mime::data_folders;
use saphirre_kde::openers;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const ENDING: &str = ".desktop";

pub struct Program {
    file: PathBuf,
    /// Its path below the folder of the menu, with dashes and the ending
    id: String,
    /// The name of its file, without the ending
    pub entry: String,
    pub name: String,
    pub icon: String,
    /// The menu doesn't show it.
    pub is_hidden: bool,
    /// Whether it is for another desktop
    is_foreign: bool,
    old_names: Vec<String>,
    /// How a snap calls itself
    snap: String,
}

type Stamps = Vec<(PathBuf, Option<SystemTime>)>;

fn stamps(folders: impl Iterator<Item = PathBuf>) -> Stamps {
    let mut all: Vec<_> = folders.collect();
    all.sort();
    all.dedup();
    all.into_iter().map(|f| (f.clone(), fs::metadata(f).and_then(|m| m.modified()).ok())).collect()
}

#[derive(Default)]
pub struct Programs {
    stamps: Stamps,
    all: Vec<Program>,
}

fn read(entry: &menu::Entry) -> Option<Program> {
    let program = openers::Program::read(&entry.file, format!("{}{ENDING}", entry.id))?;
    let is_foreign = !program.is_shown();
    Some(Program {
        entry: program.short(),
        name: program.name(),
        icon: program.text("Icon"),
        is_hidden: is_foreign || program.is("NoDisplay"),
        is_foreign,
        old_names: program.list("X-Flatpak-RenamedFrom"),
        snap: program.text("X-SnapInstanceName"),
        file: program.file,
        id: program.id,
    })
}

impl Programs {
    fn refresh(&mut self) {
        if !self.stamps.is_empty() && self.stamps.iter().all(|(f, t)| fs::metadata(f).and_then(|m| m.modified()).ok() == *t) {
            return;
        }
        let entries = menu::entries();
        // First when they changed, and then what is in them. Otherwise something could come in between.
        self.stamps = stamps(data_folders().into_iter().map(|f| f.join("applications")).chain(entries.iter().filter_map(|e| Some(e.file.parent()?.to_owned()))));
        self.all = menu::entries().iter().filter_map(read).collect();
    }

    /// By the name of its file. One that isn't in a folder of its own is better.
    pub fn named(&mut self, entry: &str) -> Option<&Program> {
        self.refresh();
        self.by_name(entry)
    }

    fn by_name(&self, entry: &str) -> Option<&Program> {
        let all = || self.all.iter().filter(|p| p.entry == entry);
        all().find(|p| p.id.strip_suffix(ENDING) == Some(entry)).or_else(|| all().next())
    }

    /// What a program calls its entry: its name, its path, in small letters, or as it was called before
    pub fn meant(&mut self, entry: &str) -> Option<&Program> {
        if entry.is_empty() {
            return None;
        }
        self.refresh();
        let first = if entry.starts_with('/') { self.all.iter().find(|p| p.file == Path::new(entry)) } else { self.by_name(entry) };
        let ours = || self.all.iter().filter(|p| !p.is_foreign);
        let old = format!("{entry}{ENDING}");
        first.or_else(|| self.by_name(&entry.to_lowercase())).or_else(|| ours().find(|p| p.old_names.contains(&old))).or_else(|| ours().find(|p| p.snap.to_lowercase() == entry.to_lowercase()))
    }

    /// By everything that KDE's programs call a "storage id"
    pub fn stored(&mut self, id: &str) -> Option<&Program> {
        self.refresh();
        let name = id.rsplit('/').next().unwrap_or_default();
        self.all.iter().find(|p| p.id == id).or_else(|| self.all.iter().find(|p| p.file == Path::new(id))).or_else(|| self.by_name(name.strip_suffix(ENDING).unwrap_or(name)))
    }
}

/// What one of KDE's programs says about its notifications in its own file
#[derive(Default)]
pub struct Events {
    pub icon: String,
    /// Whether there is anything that people can choose
    pub has_choice: bool,
    /// The entry in the menu that it says is its own
    pub entry: String,
}

impl Events {
    pub fn of(name: &str) -> Self {
        // As it is the name of a file, it can't lead somewhere else.
        if name.is_empty() || name.contains('/') || name.len() > 200 {
            return Self::default();
        }
        let folders = || data_folders().into_iter();
        let inside = |flatpaks: PathBuf| fs::read_dir(flatpaks).into_iter().flatten().flatten().map(|e| e.path().join("current/active/files/share/knotifications6"));
        let flatpaks = [PathBuf::from("/var/lib/flatpak/app"), std::env::home_dir().unwrap_or_default().join(".local/share/flatpak/app")];
        let all = folders().map(|f| f.join("knotifications6")).chain(flatpaks.into_iter().flat_map(inside)).chain(folders().map(|f| f.join("knotifications5")));
        let Some(file) = all.map(|f| f.join(format!("{name}.notifyrc"))).find(|f| f.exists()) else { return Self::default() };
        let settings = Config::of(&[file]);
        let has_choice = settings.groups().iter().any(|g| g.strip_prefix("Event/").is_some_and(|event| !event.contains('/')));
        Self { icon: settings.translated("Global", "IconName").unwrap_or_default(), has_choice, entry: settings.text("Global", "DesktopEntry").unwrap_or_default() }
    }
}
