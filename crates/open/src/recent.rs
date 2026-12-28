// SPDX-FileCopyrightText: 2000 Daniel M. Duley <mosfet@kde.org>
// SPDX-FileCopyrightText: 2021 Martin Schlander
// SPDX-FileCopyrightText: 2022 Méven Car <meven.car@enioka.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! The list of what somebody has opened, which all programs of the desktop share: `recently-used.xbel`. What others have
//! written into it stays as it is.
use crate::address::Address;
use anyhow::{Context, Result, bail, ensure};
use jiff::Timestamp;
use rustix::fs::Mode;
use rustix::process::umask;
use saphirre_kde::config::{Config, lock, replace};
use saphirre_kde::mime::data_folders;
use saphirre_kde::openers::Program;
use std::env;
use std::fs::{self, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

const GROUP: &str = "RecentDocuments";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
/// What every list says at its beginning
const BEGINNING: [(&str, &str); 3] = [
    ("version", "1.0"),
    ("xmlns:bookmark", "http://www.freedesktop.org/standards/desktop-bookmarks"),
    ("xmlns:mime", "http://www.freedesktop.org/standards/shared-mime-info"),
];
const APPLICATION: &str = "bookmark:application";
const APPLICATIONS: &str = "bookmark:applications";

/// What was opened by which program
struct New {
    link: String,
    kind: String,
    program: String,
    /// How that program opens it again
    line: String,
    now: String,
}

/// Nobody has to wait for this list or go without a program because of it.
pub fn add(address: &Address, program: &Program, kind: &str, settings: &Config) -> Result<()> {
    let is_file = matches!(address, Address::File(_));
    let path = if let Address::File(path) = address { path } else { "" };
    if is_file && path.starts_with(&*env::temp_dir().to_string_lossy()) {
        return Ok(());
    }
    let file = data_folders().remove(0).join("recently-used.xbel");
    let (is_wanted, most, no_hidden) = (settings.get(GROUP, "UseRecent", true), settings.get(GROUP, "MaxEntries", 300), settings.get(GROUP, "IgnoreHidden", true));
    if !is_wanted || most == 0 {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    } else if no_hidden && path.contains("/.") {
        return Ok(());
    }
    let mut line = program.text("Exec").replace(" %U", " %u").replace(" %F", " %f");
    if ![" %u", " %f"].iter().any(|p| line.contains(p)) {
        line += if is_file { " %f" } else { " %u" };
    }
    fs::create_dir_all(file.parent().unwrap_or(&file))?;
    let _lock = lock(&file, Duration::from_millis(100))?;
    let old = match fs::read(&file) {
        Ok(bytes) => String::from_utf8(bytes)?,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let now = format!("{:.3}", Timestamp::now()).replace('Z', "000Z");
    let new = New { link: address.encoded(), kind: kind.into(), program: program.short(), line, now };
    let is_new = !file.exists();
    replace(&file, with(&old, &new, no_hidden, usize::try_from(most).unwrap_or(usize::MAX))?.as_bytes())?;
    if is_new {
        // As any other new file, not only for its owner like settings
        let mask = umask(Mode::empty());
        umask(mask);
        fs::set_permissions(&file, Permissions::from_mode(0o666 & !mask.bits()))?;
    }
    Ok(())
}

/// Where a bookmark is in the new text, and when it was changed
struct Place {
    start: usize,
    end: usize,
    time: Timestamp,
}

type Pairs = Vec<(String, String)>;

/// The old list with the new thing in it
fn with(old: &str, new: &New, no_hidden: bool, most: usize) -> Result<String> {
    let (mut out, mut beginning) = (String::from(HEAD), Pairs::from(BEGINNING.map(|(k, v)| (k.into(), v.into()))));
    let mut places: Vec<Place> = Vec::new();
    // The names of what is open, and whether this is the bookmark that somebody has opened again, with the same program
    let (mut open, mut is_right, mut is_known, mut was_there) = (Vec::<String>::new(), false, false, false);
    let mut rest = old.trim_start();
    let mut skipped = None;
    let is_there = !rest.is_empty();
    if is_there {
        let (more, after) = start(rest).context("this is no list of bookmarks")?;
        beginning.extend(more);
        rest = after;
    }
    put(&mut out, "xbel", &beginning);
    if is_there {
        loop {
            let (text, after) = rest.split_once('<').context("the list of bookmarks has no end")?;
            if skipped.is_none() {
                out += &escaped(&plain(text)?, false);
            }
            if let Some((note, after)) = after.strip_prefix("!--").and_then(|a| a.split_once("-->")) {
                out += &format!("<!--{note}-->");
                rest = after;
                continue;
            } else if after.starts_with(['!', '?']) {
                bail!("something unusual is in the list of bookmarks");
            }
            let (name, mut pairs, is_empty, is_end, after) = tag(after).context("the list of bookmarks is broken")?;
            rest = after;
            if !is_end {
                if name == "bookmark" && open.is_empty() {
                    let link = value(&pairs, "href").to_owned();
                    (is_right, is_known) = (link == new.link, false);
                    if no_hidden && link.contains("/.") {
                        skipped = Some(open.len());
                    } else {
                        if is_right {
                            was_there = true;
                            pairs.retain(|(k, _)| k != "modified" && k != "visited");
                            pairs.extend(["modified", "visited"].map(|k| (k.into(), new.now.clone())));
                        }
                        let time = value(&pairs, "modified").parse().unwrap_or(Timestamp::MIN);
                        places.push(Place { start: out.trim_end().len(), end: 0, time });
                    }
                } else if is_right && name == APPLICATION && value(&pairs, "name") == new.program {
                    let count = value(&pairs, "count").parse().unwrap_or(0);
                    pairs.retain(|(k, _)| k != "count" && k != "modified");
                    pairs.extend([("modified".into(), new.now.clone()), ("count".into(), (count + 1).to_string())]);
                    is_known = true;
                }
                if skipped.is_none() {
                    put(&mut out, name, &pairs);
                }
                open.push(name.into());
            }
            if is_end || is_empty {
                let Some(last) = open.pop() else {
                    if name == "xbel" { break } else { bail!("the list of bookmarks is broken") }
                };
                if last != name {
                    bail!("the list of bookmarks is broken");
                }
                let lacks_program = name == APPLICATIONS && is_right && !is_known && skipped.is_none();
                if lacks_program {
                    put(&mut out, APPLICATION, &new.application());
                    out.insert(out.len() - 1, '/');
                    out += &format!("\n{}</{name}>", "  ".repeat(open.len() + 1));
                } else if skipped.is_none() {
                    // What has nothing in it ends at once.
                    if out.ends_with('>') && is_last(&out, name) { out.insert(out.len() - 1, '/') } else { out += &format!("</{name}>") }
                }
                if open.is_empty() {
                    match skipped.take() {
                        None => places.iter_mut().rev().take(1).for_each(|p| p.end = out.len()),
                        Some(_) => is_right = false,
                    }
                }
            }
        }
        // Whatever this is, it would be lost.
        ensure!(rest.trim_start().is_empty(), "something comes after the list of bookmarks");
    }
    let count = places.len() + usize::from(!was_there);
    places.sort_by_key(|p| p.time);
    places.truncate(count.saturating_sub(most));
    places.sort_by_key(|p| std::cmp::Reverse(p.start));
    places.iter().for_each(|p| out.replace_range(p.start..p.end, ""));
    if !was_there {
        out.truncate(out.trim_end().len());
        new.put(&mut out);
        out.push('\n');
    }
    Ok(out + "</xbel>\n")
}

/// What else the first tag says, like names that others use in the list, and what comes after it, if this is such a list
fn start(text: &str) -> Option<(Pairs, &str)> {
    let text = if text.starts_with("<?xml") { text.split_once("?>")?.1.trim_start() } else { text };
    let (name, mut pairs, is_empty, is_end, rest) = tag(text.strip_prefix('<')?)?;
    // Our names can't stand for something else.
    let is_usual = value(&pairs, "version") == "1.0" && pairs.iter().all(|(k, v)| BEGINNING.iter().all(|(own, what)| k != own || v == what));
    pairs.retain(|(k, _)| BEGINNING.iter().all(|(own, _)| k != own));
    (name == "xbel" && is_usual && !is_empty && !is_end).then_some((pairs, rest))
}

fn value<'a>(pairs: &'a Pairs, name: &str) -> &'a str { pairs.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v) }

/// Whether the text ends with the beginning of this
fn is_last(text: &str, name: &str) -> bool {
    let Some(tag) = text.rfind('<').map(|at| &text[at + 1..]) else { return false };
    !tag.ends_with("/>") && tag.strip_prefix(name).is_some_and(|t| t.starts_with([' ', '>']))
}

/// Its name, what it says, whether it is empty, whether it is an end, and what comes after it
fn tag(text: &str) -> Option<(&str, Pairs, bool, bool, &str)> {
    let (is_end, text) = text.strip_prefix('/').map_or((false, text), |t| (true, t));
    let end = text.find(|c: char| c.is_whitespace() || "/>".contains(c))?;
    let (name, mut rest) = text.split_at(end);
    let mut pairs = Vec::new();
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix('>') {
            return (!name.is_empty()).then_some((name, pairs, false, is_end, after));
        } else if let Some(after) = rest.strip_prefix("/>") {
            return (!name.is_empty() && !is_end).then_some((name, pairs, true, is_end, after));
        }
        let (key, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| "\"'".contains(*c))?;
        let (value, after) = after[1..].split_once(quote)?;
        pairs.push((key.trim_end().into(), plain(value).ok()?));
        rest = after;
    }
}

fn put(out: &mut String, name: &str, pairs: &Pairs) {
    *out += &format!("<{name}");
    pairs.iter().for_each(|(k, v)| *out += &format!(" {k}=\"{}\"", escaped(v, true)));
    out.push('>');
}

fn plain(text: &str) -> Result<String> {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once('&') {
        let (name, after) = after.split_once(';').context("a letter has no end")?;
        let number = |digits: &str, base| u32::from_str_radix(digits, base).ok().and_then(char::from_u32);
        let letter = match name {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name.strip_prefix("#x").map_or_else(|| name.strip_prefix('#').and_then(|n| number(n, 10)), |n| number(n, 16)),
        };
        out += before;
        out.push(letter.context("a letter has an unknown name")?);
        rest = after;
    }
    Ok(out + rest)
}

fn escaped(text: &str, is_value: bool) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '&' => out += "&amp;",
            '"' => out += "&quot;",
            '\t' | '\n' | '\r' if is_value => out += &format!("&#{};", c as u32),
            _ => out.push(c),
        }
    }
    out
}

impl New {
    fn application(&self) -> Pairs { [("name", &*self.program), ("exec", &self.line), ("modified", &self.now), ("count", "1")].map(|(k, v)| (k.into(), v.into())).into() }

    fn put(&self, out: &mut String) {
        let one = |k: &str, v: &str| vec![(k.to_owned(), v.to_owned())];
        let mut line = |depth: usize, name: &str, pairs: &Pairs, ends: &str| {
            *out += &format!("\n{}", "  ".repeat(depth));
            if ends == "/" { *out += &format!("</{name}>") } else { put(out, name, pairs) }
            if ends == "." {
                out.insert(out.len() - 1, '/');
            }
        };
        let times = ["added", "modified", "visited"].map(|k| (k.to_owned(), self.now.clone()));
        let none = Vec::new();
        line(1, "bookmark", &one("href", &self.link).into_iter().chain(times).collect(), "");
        line(2, "info", &none, "");
        line(3, "metadata", &one("owner", "http://freedesktop.org"), "");
        line(4, "mime:mime-type", &one("type", &self.kind), ".");
        let group = [("image/", "Graphics"), ("video/", "Video"), ("audio/", "Audio")].iter().find(|(start, _)| self.kind.starts_with(start));
        if let Some((_, group)) = group {
            line(4, "bookmark:groups", &none, "");
            line(5, &format!("bookmark:group>{group}</bookmark:group"), &none, "");
            line(4, "bookmark:groups", &none, "/");
        }
        line(4, APPLICATIONS, &none, "");
        line(5, APPLICATION, &self.application(), ".");
        line(4, APPLICATIONS, &none, "/");
        line(3, "metadata", &none, "/");
        line(2, "info", &none, "/");
        line(1, "bookmark", &none, "/");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(link: &str, program: &str, now: &str) -> New { New { link: link.into(), kind: "image/png".into(), program: program.into(), line: format!("{program} %f"), now: now.into() } }

    #[test]
    fn again_and_again() {
        let one = with("", &new("file:///a&b", "x", "2026-01-01T00:00:00.000000Z"), true, 9).unwrap();
        assert!(one.contains("  <bookmark href=\"file:///a&amp;b\" added=") && one.contains("\n          <bookmark:group>Graphics</bookmark:group>\n") && one.ends_with("\n  </bookmark>\n</xbel>\n"));
        let two = with(&one, &new("file:///a&b", "x", "2026-01-02T00:00:00.000000Z"), true, 9).unwrap();
        assert_eq!(two.matches("2026-01-02").count(), 3);
        assert!(two.contains("count=\"2\"/>") && two.len() == one.len());
        let three = with(&two, &new("file:///a&b", "y", "2026-01-03T00:00:00.000000Z"), true, 9).unwrap();
        assert!(three.contains("\n        <bookmark:application name=\"y\" exec=\"y %f\"") && three.contains("count=\"1\"/>\n        </bookmark:applications>"));
        assert_eq!(with(&three, &new("file:///a&b", "z", "2026"), true, 9).unwrap().matches("<bookmark ").count(), 1);
    }

    /// Without what its beginning says, nobody can read the rest of a list any more.
    #[test]
    fn beginnings_stay() {
        let theirs = "<xbel xmlns:extra='http://x.org/a&amp;b' version='1.0' id=\"i\" xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\">\n  <bookmark href=\"b\"><extra:name>B</extra:name></bookmark>\n</xbel>\n";
        let list = with(theirs, &new("c", "x", "2026"), true, 9).unwrap();
        let first = list.lines().nth(1).unwrap();
        assert!(first.ends_with(" xmlns:extra=\"http://x.org/a&amp;b\" id=\"i\">") && first.matches("xmlns:mime=").count() == 1 && first.matches("version=").count() == 1, "{first}");
        assert!(list.contains("<extra:name>B</extra:name>"));
        assert_eq!(with(&list, &new("c", "x", "2026"), true, 9).unwrap().lines().nth(1), Some(first));
        // A name of ours for something else
        assert!(with(&theirs.replace(":extra", ":bookmark"), &new("c", "x", "2026"), true, 9).is_err());
        for more in [theirs, "x", "<!-- a -->"] {
            assert!(with(&format!("{theirs}{more}"), &new("c", "x", "2026"), true, 9).is_err(), "{more}");
        }
    }

    #[test]
    fn oldest_go() {
        let mut list = String::new();
        for (n, day) in [3, 1, 2, 4].into_iter().enumerate() {
            list = with(&list, &new(&format!("file:///{n}"), "x", &format!("2026-01-0{day}T00:00:00Z")), true, 3).unwrap();
        }
        let left: Vec<_> = list.split("file:///").skip(1).map(|p| &p[..1]).collect();
        assert_eq!(left, ["0", "2", "3"]);
        assert_eq!(list.lines().count(), 3 + 3 * 13);
    }

    #[test]
    fn others_stay() {
        let theirs = "<?xml version='1.0'?>\n<xbel version=\"1.0\">\n  <!-- mine -->\n  <bookmark href='file:///.h/a'><title>a &apos;&#x41;&lt;</title></bookmark>\n  <bookmark href=\"b\" x='\"'><title>c&amp;</title><empty/></bookmark>\n</xbel>";
        let list = with(theirs, &new("c", "x", "2026"), true, 9).unwrap();
        assert!(list.contains("<!-- mine -->") && !list.contains(".h") && list.contains("<bookmark href=\"b\" x=\"&quot;\"><title>c&amp;</title><empty/></bookmark>\n  <bookmark href=\"c\""));
        assert!(with(theirs, &new("c", "x", "2026"), false, 9).unwrap().contains("<title>a 'A&lt;</title>"));
        for broken in ["hello", "<html/>", "<xbel version=\"2.0\"></xbel>", "<xbel version=\"1.0\">", "<xbel version=\"1.0\"><a></b></xbel>", "<xbel version=\"1.0\">&x;</xbel>"] {
            assert!(with(broken, &new("c", "x", "2026"), true, 9).is_err(), "{broken}");
        }
    }
}
