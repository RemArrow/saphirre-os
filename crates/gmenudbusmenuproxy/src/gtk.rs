// SPDX-FileCopyrightText: 2018 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later

//! GTK's own settings say whether programs show their menus themselves.
use anyhow::Result;
use saphirre_kde::config::{Config, user_folder};
use std::path::{Path, PathBuf};
use std::{env, fs};

/// Gives menus to the panel for programs that don't do that themselves.
const MODULE: &str = "appmenu-gtk-module";
const MODULES: &str = "gtk-modules";
const SETTINGS: &str = "Settings";

/// The module, but only if it is installed. GTK complains in every program about one that isn't there.
fn with_module(list: &str, on: bool, version: &str) -> String {
    let on = on && Path::new(&format!("/usr/lib/gtk-{version}/modules/lib{MODULE}.so")).exists();
    let mut all: Vec<_> = list.split(':').filter(|m| !m.is_empty() && (on || *m != MODULE)).collect();
    if on && !all.contains(&MODULE) {
        all.push(MODULE);
    }
    all.join(":")
}

pub fn old_file() -> PathBuf { env::home_dir().unwrap_or_default().join(".gtkrc-2.0") }

fn old_settings(text: &str, change: impl Fn(&str) -> String) -> String {
    let mut found = false;
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        match line.trim().strip_prefix(MODULES).map(|rest| rest.split_once('=').map_or("", |(_, list)| list.trim())) {
            Some(list) if !found => {
                found = true;
                lines.extend(Some(change(list)).filter(|l| !l.is_empty()).map(|l| format!("{MODULES}={l}")));
            }
            Some(_) => {}
            None => lines.push(line.into()),
        }
    }
    if !found {
        lines.extend(Some(change("")).filter(|l| !l.is_empty()).map(|l| format!("{MODULES}={l}")));
    }
    lines.iter().map(|l| format!("{l}\n")).collect()
}

/// GTK 2. Other programs replace this file, and forget about the menus.
pub fn set_old(on: bool) -> Result<()> {
    let file = old_file();
    // The desktop makes it, with more in it than we know.
    let Ok(before) = fs::read_to_string(&file) else { return Ok(()) };
    let after = old_settings(&before, |list| with_module(list, on, "2.0"));
    if after.trim_end() != before.trim_end() {
        fs::write(file, after)?;
    }
    Ok(())
}

/// GTK 3.
pub fn set(on: bool) -> Result<()> {
    let mut config = Config::at("gtk-3.0/settings.ini", user_folder(), Vec::new(), false);
    let before: String = config.get(SETTINGS, MODULES, String::new());
    let after = with_module(&before, on, "3.0");
    if after.is_empty() {
        config.delete(SETTINGS, MODULES);
    } else if after != before {
        config.set(SETTINGS, MODULES, &after);
    }
    if on {
        config.set(SETTINGS, "gtk-shell-shows-menubar", &1i64);
    } else {
        config.delete(SETTINGS, "gtk-shell-shows-menubar");
    }
    config.save()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old() {
        let add = |list: &str| format!("{list}:x");
        let gone = |_: &str| String::new();
        assert_eq!(old_settings("a=1\ngtk-modules = b\nc=2", add), "a=1\ngtk-modules=b:x\nc=2\n");
        assert_eq!(old_settings("a=1", |_| "x".into()), "a=1\ngtk-modules=x\n");
        assert_eq!(old_settings("a=1\ngtk-modules=x\n", gone), "a=1\n");
        assert_eq!(old_settings("gtk-modules\n\n# text\n", gone), "\n# text\n");
    }

    #[test]
    fn modules() {
        assert_eq!(with_module("a::appmenu-gtk-module:b", false, "3.0"), "a:b");
        assert_eq!(with_module("a:b", true, "0.0"), "a:b");
    }
}
