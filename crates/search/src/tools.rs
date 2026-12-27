// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The commands around the search, in place of KDE's. They say the same words, because scripts read them. All of them are
//! this one program: it looks at the name that it's started with, and so there is only one that knows the index.
mod config;
mod control;
mod entries;
mod monitor;
mod options;
mod search;
mod show;
mod status;

use crate::folders::clean;
use anyhow::Result;
use saphirre_kde::config::Config;
use saphirre_kde::service;
use saphirre_kde::sizes::Sizes;
use saphirre_kde::text::{Texts, fill, number, separators};
use std::cell::LazyCell;
use std::collections::HashMap;
use std::ffi::{OsStr, c_int};
use std::io::{Write, stderr, stdout};
use std::path::Path;
use std::process::{ExitCode, exit};
use zbus::Connection;

/// KDE's that these answer like
const VERSION: &str = "6.33.0";

unsafe extern "C" {
    fn signal(number: c_int, action: usize) -> usize;
}

/// Does what the name of the program says, if that is one of the commands.
pub fn run(name: &OsStr) -> Option<ExitCode> {
    const BROKEN_PIPE: c_int = 13;
    const AS_USUAL: usize = 0;
    let work = match Path::new(name).file_name()?.to_str()? {
        "baloosearch6" => search::run,
        "balooctl6" => control::run,
        "balooshow6" => show::run,
        _ => return None,
    };
    // SAFETY: Nothing else runs yet. Like any other command, we end when nobody reads on, as in `baloosearch6 cat | head`.
    unsafe { signal(BROKEN_PIPE, AS_USUAL) };
    Some(work().unwrap_or_else(|e| {
        complain(format!("{e:#}\n"));
        ExitCode::FAILURE
    }))
}

/// Writes something for the person or the program that has called us. There is nobody to tell when that fails.
fn say(text: impl AsRef<[u8]>) { _ = stdout().write_all(text.as_ref()) }

/// The same for a line that isn't at its end yet. Somebody waits for what is there already.
fn begin(text: impl AsRef<[u8]>) {
    say(text);
    _ = stdout().flush();
}

/// What went wrong or isn't a part of the answer
fn complain(text: impl AsRef<[u8]>) {
    _ = stdout().flush();
    _ = stderr().write_all(text.as_ref());
}

fn leave(code: u8) -> ! {
    _ = stdout().flush();
    exit(code.into())
}

/// Saves the settings, and tells the programs that run, the way KDE's do.
fn save(mut config: Config) -> Result<()> {
    let mut news = HashMap::<_, Vec<_>>::new();
    for (group, key) in config.changed() {
        news.entry(group).or_default().push(key.into_bytes());
    }
    if news.is_empty() {
        return Ok(());
    }
    config.save()?;
    // Without a bus, there is nobody to tell.
    _ = on_bus(async |bus: &Connection| Ok(bus.emit_signal(None::<&str>, config.bus_path(), "org.kde.kconfig.notify", "ConfigChanged", &(&news,)).await?));
    Ok(())
}

fn on_bus<T>(work: impl AsyncFnOnce(&Connection) -> Result<T>) -> Result<T> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus)).await
    })
}

/// The whole path of a file, whether it's there or not. Like Qt, it keeps a slash at the end, and makes nothing of nothing.
fn absolute(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let here = std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned();
    let whole = if path.starts_with('/') { path.to_owned() } else { format!("{here}/{path}") };
    let mut clean = clean(&whole);
    if !whole.ends_with('/') && clean.len() > 1 {
        clean.pop();
    }
    clean
}

/// Texts of one command
struct Words {
    texts: Texts,
    /// What the service is doing. Those are from a library.
    states: LazyCell<Texts>,
    sizes: LazyCell<Sizes>,
    /// In front of the digits after the comma, and between thousands
    signs: (String, String),
}

impl Default for Words {
    fn default() -> Self { Self { texts: Texts::default(), states: LazyCell::new(|| Texts::load("balooengine6")), sizes: LazyCell::new(|| Sizes::new("kcoreaddons6_qt")), signs: Default::default() } }
}

impl Words {
    fn load(domain: &str) -> Self { Self { texts: Texts::load(domain), signs: separators(), ..Self::default() } }

    fn get(&self, text: &str) -> String { self.texts.get("", text) }

    fn fill(&self, text: &str, with: &[&str]) -> String { fill(&self.get(text), with) }

    fn whole(&self, n: usize) -> String { number(n as i64, &self.signs.1) }

    fn size(&self, size: u64) -> String { self.sizes.text(size, if self.sizes.is_in_bytes(size) { 0 } else { 2 }) }

    /// A fraction with the six digits that count
    fn fraction(&self, n: f64) -> String {
        let before = if n.abs() < 1.0 { 0 } else { n.abs().log10().floor() as usize + 1 };
        // Zeros behind the comma don't count.
        let zeros = if n == 0.0 || before > 0 { 0 } else { (-n.abs().log10()).ceil() as usize - 1 };
        // Half of the last digit is a whole one for Qt.
        let text = format!("{:.*}", 6 + zeros - before.min(6), n.next_up());
        let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
        self.with_signs(text)
    }

    /// Puts the signs of the user's country into a number.
    fn with_signs(&self, text: &str) -> String {
        let (whole, rest) = text.split_once('.').map_or((text, String::new()), |(whole, rest)| (whole, format!("{}{rest}", self.signs.0)));
        format!("{}{rest}", whole.parse().map_or_else(|_| whole.into(), |n| number(n, &self.signs.1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_paths() {
        assert_eq!(["/a//b/../c", "/a/", "/", "/a/.", "//", ""].map(absolute), ["/a/c", "/a/", "/", "/a", "/", ""]);
        assert!(absolute("x").ends_with("/x") && absolute("x/").ends_with("/x/"));
    }

    #[test]
    fn sizes() {
        assert_eq!([0, 1023, 4096, 1152].map(|size| Words::default().size(size)), ["0 B", "1023 B", "4.00 KiB", "1.13 KiB"]);
    }

    #[test]
    fn fractions() {
        let words = |point: &str, group: &str| Words { signs: (point.into(), group.into()), ..Words::default() };
        let all = [0.0, 0.056536, 0.0012345678, 0.5, 1.0, 12.3456789, 1234.5678, 123_456.7].map(|n| words(",", ".").fraction(n));
        assert_eq!(all, ["0", "0,056536", "0,00123457", "0,5", "1", "12,3457", "1.234,57", "123.457"]);
        assert_eq!([1234.5, 1.015625].map(|n| words(".", "").fraction(n)), ["1234.5", "1.01563"]);
    }
}
