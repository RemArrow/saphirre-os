// SPDX-FileCopyrightText: 2023 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2023 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later AND GPL-3.0-or-later

//! Starts what was open at the end of the last session, unless something else starts it already.
use crate::{ENDING, ENTRY, GENERAL, LIST, SETTINGS, is_in_menu};
use anyhow::{Context, Result, bail, ensure};
use saphirre_kde::config::{Config, system_folders, user_folder};
use saphirre_kde::openers::{Openers, Program, executable, is_trusted, short};
use saphirre_open::start::{self, Outcome};
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// KDE's programs for entries that ours can't start. The first one only knows names, and the second one files. If something
/// goes wrong, that one would open a window and wait for somebody. But only if it can have one, it asks programs over the
/// bus with the right words to show themselves.
const BY_NAME: &[&str] = &["/usr/bin/kstart", "--application"];
const BY_FILE: &[&str] = &["/usr/bin/kioclient", "exec"];
const WITHOUT_WINDOWS: &[&str] = &["/usr/bin/kioclient", "-platform", "offscreen", "exec"];
const PATIENCE: Duration = Duration::from_secs(20);
/// Nobody has more programs open. A broken list must not fill the memory.
const MOST: usize = 100;
/// Each of them needs a connection to the bus while it starts.
const AT_ONCE: usize = 25;

pub fn restore() -> Result<()> {
    let settings = Config::open(SETTINGS);
    let Some(session) = session(&settings) else { return Ok(()) };
    let mut all = Openers::programs();
    let wanted = wanted(&Config::state(LIST), &mut all);
    let (started, commands) = (started_anyway(), commands(&settings, session));
    let is_open = |p: &Program| started.contains(&p.short()) || !p.id.is_empty() && commands.iter().any(|c| starts(&p.text("Exec"), c));
    let wanted: Vec<_> = wanted.into_iter().map(|n| &all.all[n]).filter(|p| is_in_menu(p) && !is_open(p)).take(MOST).collect();
    let is_wayland = start::is_wayland(None).filter(|_| start::is_usual(&settings));
    for some in wanted.chunks(AT_ONCE) {
        thread::scope(|scope| {
            for program in some {
                scope.spawn(|| bring(program, is_wayland, &all).unwrap_or_else(|e| eprintln!("{} doesn't come back: {e:#}", program.file.display())));
            }
        });
    }
    Ok(())
}

/// The group with what the session server brings back, or nothing if nothing is to come back
fn session(settings: &Config) -> Option<&'static str> {
    let wish: String = settings.get(GENERAL, "loginMode", String::new());
    let names = ["restorePreviousLogout", "restoreSavedSession", "emptySession"];
    match names.iter().position(|n| n.eq_ignore_ascii_case(&wish)).map_or_else(|| settings.get(GENERAL, "loginMode", 0), |n| n as i32) {
        1 => Some("Session: saved by user"),
        2 => None,
        _ => Some("Session: saved at previous logout"),
    }
}

/// Each one once, also if a list has it twice
fn wanted(list: &Config, all: &mut Openers) -> Vec<usize> {
    let mut wanted = Vec::new();
    for id in list.groups().iter().filter_map(|g| list.text(g, ENTRY)).filter(|id| !id.is_empty()) {
        let found = if id.starts_with('/') && Path::new(&id).exists() {
            // It can be somewhere else than in the menu.
            all.all.iter().position(|p| p.file.as_os_str() == &*id).or_else(|| {
                all.all.push(Program::read(Path::new(&id), String::new())?);
                Some(all.all.len() - 1)
            })
        } else {
            all.find(&id)
        };
        wanted.extend(found.filter(|n| !wanted.contains(n)));
    }
    wanted
}

/// The names of entries that start after every login. For KDE's, one that somebody has turned off counts as well, and so it
/// never comes back.
fn started_anyway() -> HashSet<String> {
    let mut all = BTreeMap::new();
    for file in [user_folder()].into_iter().chain(system_folders()).filter_map(|f| f.join("autostart").read_dir().ok()).flatten().flatten().map(|f| f.path()) {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // The user's file is in the place of the system's.
        if name.to_lowercase().ends_with(ENDING) && !all.contains_key(&name) {
            all.insert(name, Program::read(&file, String::new()).is_some_and(|p| p.is_shown()));
        }
    }
    all.into_iter().filter(|(_, starts)| *starts).map(|(name, _)| short(&name)).collect()
}

/// What the session server starts
fn commands(settings: &Config, session: &str) -> Vec<String> {
    let count = settings.get(session, "count", 0i32);
    let is_one = |key: &str| key.strip_prefix("program").and_then(|n| n.parse().ok()).is_some_and(|n: i32| (1..=count).contains(&n));
    settings.keys(session).iter().filter(|k| is_one(k)).filter_map(|k| settings.text(session, k)).filter(|c| !c.is_empty()).collect()
}

/// Whether the line of an entry starts this program. For KDE's it is enough if the name ends the same: with `gitk` open,
/// `k` doesn't come back.
fn starts(line: &str, command: &str) -> bool {
    let last = |path: &str| path.rsplit('/').next().unwrap_or_default().to_owned();
    program(line).is_some_and(|p| p == command || last(p) == last(command) && !(p.contains('/') && command.contains('/')))
}

/// The program in a line like `env A=b "/opt/my program" %U`
fn program(line: &str) -> Option<&str> {
    let mut rest = line.trim();
    loop {
        let (word, after) = match rest.strip_prefix(['"', '\'']) {
            Some(inside) => inside.split_once(rest.chars().next()?)?,
            None => rest.split_once([' ', '\t']).unwrap_or((rest, "")),
        };
        if word != "env" && !word.contains('=') {
            return Some(word).filter(|w| !w.is_empty());
        }
        rest = after.trim_start();
    }
}

fn bring(program: &Program, is_wayland: Option<bool>, all: &Openers) -> Result<()> {
    ensure!(is_trusted(&program.file), "it isn't in the menu, and nobody has made it executable");
    match is_wayland.map_or(Outcome::Refused, |w| start::entry(program, None, w)) {
        Outcome::Runs => Ok(()),
        Outcome::Failed(problem) => bail!(problem),
        Outcome::Refused => {
            // KDE's tools would open a window to say so.
            let line = program.text("Exec");
            ensure!(!line.is_empty() && !is_missing(&line), "its program isn't there");
            let name = program.short();
            // Two entries can have the same name, in different folders, and some aren't in the menu at all.
            let is_known = !program.id.is_empty() && all.named(&name).is_some_and(|n| std::ptr::eq(&all.all[n], program));
            match is_known {
                true => leave_to_kde(BY_NAME, name.as_ref()),
                false => leave_to_kde(if program.is("DBusActivatable") && name.matches('.').count() > 1 { BY_FILE } else { WITHOUT_WINDOWS }, program.file.as_os_str()),
            }
        }
    }
}

/// Only if that is certain: whatever a shell has to read can be anything.
fn is_missing(line: &str) -> bool { !line.contains(|c: char| "$`;&|<>(){}*?#~\\\"'!=\n".contains(c)) && line.split_whitespace().next().is_some_and(|p| executable(p).is_none()) }

fn leave_to_kde(theirs: &[&str], what: &OsStr) -> Result<()> {
    let mut child = Command::new(theirs[0]).args(&theirs[1..]).arg(what).stdin(Stdio::null()).spawn().with_context(|| format!("only {} can start it", theirs[0]))?;
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "{}: {status}", theirs[0]);
            return Ok(());
        }
        thread::sleep(Duration::from_millis(10));
    }
    child.kill()?;
    child.wait()?;
    bail!("{} hangs", theirs[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        for (line, wanted) in [("kate -b %U", "kate"), ("env A=b C=d \"/opt/my program\" %U", "/opt/my program"), ("'a b'", "a b"), ("  x", "x"), ("A=b x", "x")] {
            assert_eq!(program(line), Some(wanted), "{line}");
        }
        assert!(["", " ", "\"\" x", "\"a", "env", "A=b", "\u{fc}=", "\"\u{fc}=\""].iter().all(|l| program(l).is_none()));
    }

    #[test]
    fn missing() {
        assert!(is_missing("saphirre-gone %U") && is_missing(" /gone") && ["sh -c x", "/bin/sh", "$HOME/gone", "gone;sh", "A=b gone", "\"gone\""].iter().all(|l| !is_missing(l)));
    }

    #[test]
    fn same_programs() {
        assert!(starts("kate -b %U", "/usr/bin/kate") && starts("/usr/bin/kate", "kate") && starts("/usr/bin/kate", "/usr/bin/kate"));
        assert!(!starts("k", "/usr/bin/gitk") && !starts("/opt/kate", "/usr/bin/kate") && !starts("", "/usr/bin/") && !starts("x", ""));
    }
}
