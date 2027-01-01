// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's command-line tools that open files and links, start programs and empty the trash, and a few smaller ones. It is
//! one program for all of them, which looks at the name it is called by. What needs a window, the network or a decision is
//! left to KDE's own program: each piece of work first finds out whether it can do everything, and only then does anything.
mod copy;
mod files;
mod kinds;
mod open;
mod recent;
mod run;
mod small;
mod trash;

use saphirre_kde::options::{End, Given, Tool};
use saphirre_open::{address, line, start};
use std::env;
use std::ffi::OsString;
use std::io::{self, ErrorKind, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode};

/// Nothing if KDE's program has to do it. Nothing may have happened until then.
type Work = fn(&Given) -> Option<End>;

const TOOLS: [(&str, &Tool, Work); 12] = [
    ("kbroadcastnotification", &small::TELL, small::tell),
    ("kde-inhibit", &small::INHIBIT, small::inhibit),
    ("kde-open", &open::OPEN, open::open),
    ("kde-systemd-start-condition", &small::CONDITION, small::condition),
    ("kdecp", &open::COPY, open::copy),
    ("kdemv", &open::COPY, open::copy),
    ("kinfo", &small::INFO, small::info),
    ("kioclient", &open::CLIENT, open::client),
    ("kmimetypefinder", &kinds::TOOL, kinds::find),
    ("kstart", &run::TOOL, run::run),
    ("ktrash6", &trash::TOOL, trash::trash),
    ("plasma-open-settings", &run::SETTINGS, run::settings),
];
/// Where KDE's programs are. Ours are found before them.
const THEIRS: &str = "/usr/bin";

fn main() -> ExitCode {
    let mut all: Vec<OsString> = env::args_os().collect();
    let name = all.first().map(|n| n.to_string_lossy().rsplit('/').next().unwrap_or_default().to_owned()).unwrap_or_default();
    // Some have a second name from the time of KDE 5.
    let Some((_, tool, work)) = TOOLS.iter().find(|(n, ..)| *n == name || name.strip_suffix('5') == Some(*n)) else {
        eprintln!("This stands for {}. It has to be called by one of these names.", TOOLS.map(|(n, ..)| n).join(", "));
        return ExitCode::FAILURE;
    };
    if small::is_for_others(tool) {
        return ExitCode::SUCCESS;
    }
    // Bytes that are no text would be changed on the way.
    let is_text = all.iter().all(|a| a.to_str().is_some());
    let given = is_text.then(|| tool.read(all.iter().cloned()));
    let end = match given {
        Some(Ok(mut given)) => {
            if let Some((typed, path)) = open::complete(&mut given) {
                // Twice only if it is also something else.
                let mut same = all.iter_mut().skip(1).filter(|a| **a == *typed);
                if let (Some(goal), None) = (same.next(), same.next()) {
                    *goal = path.into();
                }
            }
            work(&given)
        }
        Some(Err(end)) => Some(end),
        None => None,
    };
    let Some(end) = end else { return hand_over(&name, &all) };
    if let Err(e) = io::stdout().write_all(&end.text).and_then(|()| io::stdout().flush())
        && e.kind() == ErrorKind::BrokenPipe
    {
        return files::NOBODY_READS.into();
    }
    let _ = io::stderr().write_all(end.complaint.as_bytes());
    end.code.into()
}

/// KDE's program takes the place of this one, with everything that this one was given.
fn hand_over(name: &str, all: &[OsString]) -> ExitCode {
    let theirs = Path::new(THEIRS).join(name);
    // It would go round in circles.
    let is_ours = theirs.canonicalize().ok() == env::current_exe().and_then(|own| own.canonicalize()).ok();
    let problem = if is_ours { io::ErrorKind::NotFound.into() } else { Command::new(&theirs).arg0(&all[0]).args(&all[1..]).exec() };
    eprintln!("{name}: only KDE's program can do this, and {} doesn't start: {problem}", theirs.display());
    ExitCode::FAILURE
}
