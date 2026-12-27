// SPDX-FileCopyrightText: 2017 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2022 Dominic Hayes <ferenosdev@outlook.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `plasma-apply-lookandfeel`: everything about how the desktop looks at once. The work is in `saphirre_kde::look`, because
//! `saphirre-rice` does the same.
use crate::options::{End, Given, HELP, Tool, flag, with};
use saphirre_kde::look::{self, Package};
use std::env;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

const KDES: &str = "/usr/bin/plasma-apply-lookandfeel";

pub const LOOKS: Tool = Tool {
    name: "plasma-apply-lookandfeel",
    about: "Command line tool to apply global theme packages for changing the look and feel.",
    version: "1.0",
    options: &[
        flag(&["l", "list"], "List available global theme packages"),
        with(&["a", "apply"], "Apply a global theme package. This can be the name of a package, or a full path to an installed package, at which point this tool will ensure it is a global theme package and then attempt to apply it", "packagename", ""),
        flag(&["k", "keep-auto"], "Prevent --apply from disabling the automatic mode"),
        flag(&["resetLayout"], "Reset the Plasma Desktop layout"),
        HELP[0],
        HELP[1],
        flag(&["v", "version"], "Displays version information."),
        flag(&["author"], "Show author information."),
        flag(&["license"], "Show license information."),
        with(&["desktopfile"], "The base file name of the desktop entry for this application.", "file name", ""),
    ],
    has_window: true,
    ..Tool::NONE
};

pub fn look(given: &Given) -> Result<End, End> {
    let wanted = given.value("apply");
    let is_list = given.has("list");
    // It unpacks archives, and knows who wrote it. Nobody needs either often enough to have it twice.
    if given.has("author") || given.has("license") || !is_list && wanted.is_some_and(|w| w.contains('/') && Path::new(w).is_file()) {
        let error = Command::new(KDES).args(env::args_os().skip(1)).exec();
        return Err(End::complains(format!("{}: {KDES}: {error}", given.name()), 1));
    } else if is_list {
        return Ok(End { text: look::all().iter().map(|id| format!("{id}\n")).collect::<String>().into(), ..End::code(0) });
    }
    let Some(wanted) = wanted else { return Err(given.help(0)) };
    let Some(package) = Package::find(wanted) else { return Err(End { code: 1, ..End::says(format!("Unable to find the theme named {wanted}")) }) };
    let complaint = look::apply(&package, given.has("keep-auto"), given.has("resetLayout")).map_or_else(|e| format!("{}: {e:#}\n", given.name()), |()| String::new());
    // KDE's ends well in any case.
    Ok(if wanted.contains('/') { End { complaint, ..End::says("Absolute path to theme passed in, set that") } } else { End { complaint, ..End::code(0) } })
}
