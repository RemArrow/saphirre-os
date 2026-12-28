// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's small command-line tools. It is one program for all of them, which looks at the name it is called by: each alone
//! would bring its own copy of the same code for options, settings and the bus.
mod file_url;
mod looks;
mod order;
mod programs;
mod settings;
mod themes;

use saphirre_kde::options::{End, Given, Tool};
use std::env;
use std::io::{self, Write};
use std::process::ExitCode;

type Work = fn(&Given) -> Result<End, End>;

const TOOLS: [(&str, &Tool, Work); 9] = [
    ("kreadconfig6", &settings::READ, settings::read),
    ("kwriteconfig6", &settings::WRITE, settings::write),
    ("plasma-apply-colorscheme", &themes::COLORS, themes::colors),
    ("plasma-apply-cursortheme", &themes::POINTERS, themes::pointer),
    ("plasma-apply-desktoptheme", &themes::STYLES, themes::style),
    ("plasma-apply-lookandfeel", &looks::LOOKS, looks::look),
    ("plasma-apply-wallpaperimage", &themes::WALLPAPER, themes::wallpaper),
    ("kquitapp6", &programs::QUIT, programs::quit),
    ("plasma_waitforname", &programs::WAIT, programs::wait),
];

fn main() -> ExitCode {
    let name = env::args_os().next().map(|n| n.to_string_lossy().rsplit('/').next().unwrap_or_default().to_owned()).unwrap_or_default();
    let Some((_, tool, work)) = TOOLS.iter().find(|(n, ..)| *n == name) else {
        eprintln!("This stands for {}. It has to be called by one of these names.", TOOLS.map(|(n, ..)| n).join(", "));
        return ExitCode::FAILURE;
    };
    let (Ok(end) | Err(end)) = tool.read(env::args_os()).and_then(|given| work(&given));
    // Nobody may be there to read it.
    let _ = io::stdout().write_all(&end.text).and_then(|()| io::stdout().flush());
    let _ = io::stderr().write_all(end.complaint.as_bytes());
    end.code.into()
}
