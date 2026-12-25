// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Programs with a menu entry.
use saphirre_kde::mime::{Types, data_folders};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, fs};

#[derive(Default)]
pub struct App {
    /// As others call it, without `.desktop`.
    pub name: String,
    /// With folders, as in lists of favourite programs.
    pub id: String,
    pub command: String,
    pub types: Vec<String>,
}

/// The keys of one group.
fn read(file: &Path, group: &str) -> Vec<(String, String)> {
    let text = fs::read_to_string(file).unwrap_or_default();
    let mut inside = false;
    text.lines().map(str::trim).filter_map(|line| {
        if line.starts_with('[') {
            inside = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) == Some(group);
            return None;
        }
        let (key, value) = line.split_once('=').filter(|_| inside && !line.starts_with('#'))?;
        Some((key.trim().into(), value.trim().into()))
    }).collect()
}

fn list(text: &str) -> Vec<String> { text.split(';').filter(|p| !p.is_empty()).map(Into::into).collect() }

fn find(folder: &Path, inside: &str, all: &mut BTreeMap<String, App>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
        if path.is_dir() {
            find(&path, &format!("{inside}{name}-"), all);
        } else if let Some(short) = name.strip_suffix(".desktop") {
            let id = format!("{inside}{name}");
            if all.contains_key(&id) {
                continue;
            }
            let keys = read(&path, "Desktop Entry");
            let get = |key: &str| keys.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v);
            // One that is hidden also hides those in later folders.
            let app = if get("Hidden") == "true" || get("Type") != "Application" { App::default() } else { App { name: short.into(), id: id.clone(), command: get("Exec").into(), types: list(get("MimeType")) } };
            all.insert(id, app);
        }
    }
}

pub fn all() -> Vec<App> {
    let mut all = BTreeMap::new();
    data_folders().iter().for_each(|f| find(&f.join("applications"), "", &mut all));
    all.into_values().filter(|a| !a.id.is_empty()).collect()
}

/// The program that opens files of a type.
pub fn preferred(kind: &str, types: &Types) -> Option<App> {
    let config = env::var_os("XDG_CONFIG_HOME").map_or_else(|| env::home_dir().unwrap_or_default().join(".config"), PathBuf::from);
    let system = env::var("XDG_CONFIG_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
    let folders: Vec<PathBuf> = std::iter::once(config).chain(env::split_paths(&system)).chain(data_folders().into_iter().map(|f| f.join("applications"))).collect();
    let files: Vec<PathBuf> = folders.iter().flat_map(|f| [f.join("kde-mimeapps.list"), f.join("mimeapps.list")]).collect();
    let mut apps = all();
    let mut kinds = vec![types.name(kind).to_owned()];
    let mut at = 0;
    while let Some(kind) = kinds.get(at).cloned() {
        let wanted = |group: &str| files.iter().flat_map(|f| read(f, group)).filter(|(k, _)| types.name(k) == kind).flat_map(|(_, v)| list(&v)).collect::<Vec<_>>();
        let removed = wanted("Removed Associations");
        let chosen = wanted("Default Applications").into_iter().chain(wanted("Added Associations")).find_map(|id| apps.iter().position(|a| a.id == id));
        let found = chosen.or_else(|| apps.iter().position(|a| !removed.contains(&a.id) && a.types.iter().any(|t| types.name(t) == kind)));
        if let Some(found) = found {
            return Some(apps.swap_remove(found));
        }
        for parent in types.parents(&kind) {
            if !kinds.contains(&parent) {
                kinds.push(parent);
            }
        }
        at += 1;
    }
    None
}
