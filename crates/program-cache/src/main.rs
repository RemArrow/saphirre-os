// SPDX-FileCopyrightText: 1999 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2002-2003 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! KDE's programs look up all programs, menus and kinds of files in one file in the user's cache. This writes it, in place
//! of KDE's `kbuildsycoca6`, with the same bytes. It always reads everything anew: that takes less time than KDE's needs to
//! find out what has changed.
mod cache;
mod dict;
mod fresh;
mod menu;
mod out;
mod places;
mod service;
mod table;
mod xml;

use anyhow::{Context, Result, bail};
use cache::Made;
use places::Places;
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit, umask};
use saphirre_kde::base64;
use saphirre_kde::config::{lock, own_place, place, replace};
use saphirre_kde::options::{AUTHOR, ENTRY, End, Given, HELP, HELP_ALL, LICENSE, Tool, VERSION, flag, with};
use sha1::{Digest, Sha1};
use std::io::{self, Write};
use std::os::unix::fs::{PermissionsExt, chown};
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, thread};

const TOOL: Tool = Tool {
    name: "kbuildsycoca6",
    domain: "kservice6",
    about: "Rebuilds the system configuration cache.",
    version: "6.33.0",
    options: &[
        HELP,
        HELP_ALL,
        VERSION,
        AUTHOR,
        LICENSE,
        ENTRY,
        flag(&["noincremental"], "Disable incremental update, re-read everything"),
        flag(&["menutest"], "Perform menu generation test run only"),
        with(&["track"], "Track menu id for debug purposes", "menu-id"),
        flag(&["testmode"], "Switch QStandardPaths to test mode, for unit tests only"),
    ],
    ..Tool::NONE
};
/// Then nothing happens if the file is still good. KDE's has no such option: `kded6 --check` does this.
const CHECK: &str = "--check";
/// It knows who has made it, all languages with more than one alphabet, and menus with odd letters or their own rules.
const THEIRS: &str = "/usr/bin/kbuildsycoca6";
/// Address space, and seconds of work. All programs of a system need a few megabytes and less than a second, but somebody can
/// write a menu that needs more than there is, or never ends. This counts for KDE's program as well if ours starts it.
const MOST: [(Resource, u64); 2] = [(Resource::As, 2 << 30), (Resource::Cpu, 60)];
/// For somebody else who writes the same file, and for KDE's program
const PATIENCE: Duration = Duration::from_secs(60);

fn main() -> ExitCode {
    let checks = env::args_os().nth(1).is_some_and(|a| a == CHECK);
    for (what, most) in MOST {
        let least = |old: Option<u64>| Some(old.unwrap_or(most).min(most));
        let old = getrlimit(what);
        let _ = setrlimit(what, Rlimit { current: least(old.current), maximum: least(old.maximum) });
    }
    let end = match TOOL.read(env::args_os().enumerate().filter(|(n, _)| *n != 1 || !checks).map(|(_, a)| a)) {
        Ok(given) if given.has("author") || given.has("license") => theirs(checks),
        Ok(_) if ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"].iter().filter_map(|n| env::var(n).ok()).any(|l| has_alphabet(&l)) => {
            eprintln!("This language is left to KDE's program.");
            theirs(checks)
        }
        Ok(given) => {
            if !checks {
                eprintln!("kbuildsycoca6 running...");
            }
            match renew(&given, checks) {
                Ok(true) => return ExitCode::SUCCESS,
                Ok(false) => theirs(checks),
                Err(e) => End::complains(format!("{e:#}"), 255),
            }
        }
        Err(end) => end,
    };
    let _ = io::stdout().write_all(&end.text).and_then(|()| io::stdout().flush());
    let _ = io::stderr().write_all(end.complaint.as_bytes());
    end.code.into()
}

/// Everything else is done by KDE's program. It reads everything anew as well.
fn theirs(checks: bool) -> End {
    let mut command = Command::new(THEIRS);
    command.arg("--noincremental").args(env::args_os().skip(1 + usize::from(checks)));
    wait(command).unwrap_or_else(|e| End::complains(format!("{THEIRS}: {e:#}"), 1))
}

/// It waits for pipes and devices that nobody writes to.
fn wait(mut command: Command) -> Result<End> {
    let (mut child, start) = (command.spawn()?, Instant::now());
    while start.elapsed() < PATIENCE {
        if let Some(status) = child.try_wait()? {
            return Ok(End::code(status.code().and_then(|c| c.try_into().ok()).unwrap_or(1)));
        }
        thread::sleep(Duration::from_millis(5));
    }
    child.kill()?;
    child.wait()?;
    bail!("it hangs")
}

/// Whether it could
fn renew(given: &Given, checks: bool) -> Result<bool> {
    let places = Places::new(given.has("testmode"));
    let language = tag(own_place());
    let file = file(&places, &language);
    let file = Path::new(&file);
    fs::create_dir_all(file.parent().context("no folder")?)?;
    let _lock = lock(file, PATIENCE)?;
    let is_new = !file.exists();
    // Who holds the lock before us may have done everything.
    if checks && !is_new && fs::read(file).is_ok_and(|bytes| fresh::is_good(&bytes, &places)) {
        return Ok(true);
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
    let wish = cache::Wish { shows_menu: given.has("menutest"), track: given.value("track").filter(|t| !t.is_empty()) };
    let bytes = match cache::build(&places, &language, now, &wish) {
        Made::File(bytes) => bytes,
        Made::Nothing => return Ok(true),
        Made::Foreign => return Ok(false),
    };
    replace(file, &bytes)?;
    if is_new {
        let mask = umask(rustix::fs::Mode::empty());
        umask(mask);
        fs::set_permissions(file, fs::Permissions::from_mode(0o666 & !mask.bits()))?;
    }
    // Somebody with the rights of the administrator for a moment still has the own home.
    let number = |name: &str| env::var(name).ok().and_then(|n| n.trim().parse().ok()).filter(|n| *n != 0);
    if let (Some(user), Some(group)) = (number("SUDO_UID"), number("SUDO_GID")) {
        chown(file, Some(user), Some(group))?;
    }
    Ok(true)
}

/// Each language has its own, and each list of folders.
fn file(places: &Places, language: &str) -> String {
    if let Some(file) = env::var_os("KDESYCOCA").filter(|f| !f.is_empty()) {
        return places::text(&file);
    }
    let mark = base64::encode(&Sha1::digest(places.data.join(":")));
    format!("{}/ksycoca6{}", places.cache, format!("_{language}_{mark}").replace('/', "_"))
}

/// Like `zh_Hant`
fn has_alphabet(language: &str) -> bool { language.split(['.', '@', ':']).any(|l| l.split(['_', '-']).nth(1).is_some_and(|p| p.len() == 4 && p.bytes().all(|b| b.is_ascii_alphabetic()))) }

/// `de` for Germany and `de-AT` for Austria: without what goes without saying. Qt has its own name for no language.
fn tag(own: &str) -> String {
    let Some((language, country)) = own.split_once('_') else { return "en-POSIX".into() };
    if place(language) == own { language.into() } else { format!("{language}-{country}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages() {
        for (own, wanted) in [("de_DE", "de"), ("de_AT", "de-AT"), ("en_US", "en"), ("en_GB", "en-GB"), ("C", "en-POSIX")] {
            assert_eq!(tag(own), wanted);
        }
        assert!(["zh_Hant", "sr-Latn-RS", "de:zh_Hant_HK.UTF-8"].iter().all(|l| has_alphabet(l)));
        assert!(["de_DE.UTF-8", "zh_TW", "sr_RS@latin", "ca@valencia", "C", ""].iter().all(|l| !has_alphabet(l)));
    }
}
