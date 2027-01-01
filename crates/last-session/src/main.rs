// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `save` writes down at the end of a session which programs have windows, and `restore` starts them again after the next
//! login. This is for all those that the session server doesn't know, which are nearly all on Wayland. In place of KDE's
//! `plasma-fallback-session-save` and `plasma-fallback-session-restore`. They share the list, so either can read what the
//! other has written.
mod restore;
mod save;
mod windows;

use anyhow::{Result, bail};
use saphirre_kde::openers::Program;
use std::env;

/// Where the list is, below the folder for what programs remember
const LIST: &str = "plasmasessionrestorestaterc";
const ENTRY: &str = "appId";
/// What somebody wants to have after a login. The session server reads it, too.
const SETTINGS: &str = "ksmserverrc";
const GENERAL: &str = "General";
const ENDING: &str = ".desktop";

fn main() -> Result<()> {
    match env::args().nth(1).as_deref() {
        Some("save") => save::save(),
        Some("restore") => restore::restore(),
        _ => bail!("It has to be told whether to save or to restore."),
    }
}

/// Whether the menu shows it, here and now
fn is_in_menu(program: &Program) -> bool {
    let names = |key: &str| program.text(key).split(';').any(|p| p == "wayland");
    let is_for_us = !program.has("X-KDE-OnlyShowOnQtPlatforms") || names("X-KDE-OnlyShowOnQtPlatforms");
    !program.is("NoDisplay") && program.is_shown() && is_for_us && !names("X-KDE-NotShowOnQtPlatforms")
}
