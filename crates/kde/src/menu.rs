// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Programs as they are in the menu: `.desktop` files below the `applications` folders.
use crate::config::Config;
use crate::mime::data_folders;
use std::fs;
use std::path::{Path, PathBuf};

const GROUP: &str = "Desktop Entry";

pub struct Entry {
    pub file: PathBuf,
    /// Its path below the folder, with dashes, and without the ending.
    pub id: String,
}

fn collect(folder: &Path, before: &str, out: &mut Vec<Entry>) {
    let mut all: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    for file in all {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if let Some(id) = name.strip_suffix(".desktop") {
            let id = format!("{before}{id}");
            // The user's come before the system's.
            if out.iter().all(|e| e.id != id) {
                out.push(Entry { file, id });
            }
        } else if file.is_dir() {
            collect(&file, &format!("{before}{name}-"), out);
        }
    }
}

/// Also those that the menu doesn't show.
pub fn entries() -> Vec<Entry> {
    let mut all = Vec::new();
    data_folders().iter().for_each(|f| collect(&f.join("applications"), "", &mut all));
    all
}

/// The entry with this name, unless somebody took it away.
pub fn entry(id: &str) -> Option<Entry> { entries().into_iter().find(|e| e.id == id).filter(Entry::is_there) }

impl Entry {
    pub fn text(&self, key: &str) -> String {
        let folder = self.file.parent().unwrap_or(Path::new("/"));
        Config::at(&self.file.file_name().unwrap_or_default().to_string_lossy(), folder.into(), Vec::new(), false).translated(GROUP, key).unwrap_or_default()
    }

    pub fn is_there(&self) -> bool { self.text("Hidden") != "true" && self.text("Type") == "Application" && !(self.text("Exec").is_empty() && self.text("DBusActivatable") != "true") }
}
