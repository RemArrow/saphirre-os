// SPDX-FileCopyrightText: 2008-2010 Sebastian Trueg <trueg@kde.org>
// SPDX-FileCopyrightText: 2013-2014 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2020 Stefan Brüns <bruns@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which folders and files belong into the index. The settings page writes that into `baloofilerc`.
use crate::filters::{FILTERS, KINDS, VERSION};
use saphirre_kde::config::Config;
use saphirre_kde::mounts::{self, Mount};
use std::collections::HashSet;
use std::fs;

pub const FILE: &str = "baloofilerc";
pub const GENERAL: &str = "General";
pub const BASIC: &str = "Basic Settings";
/// An index of another version has another format.
const FORMAT: i32 = 2;

/// On another computer, or in an encrypted folder that is only open now and then
const ELSEWHERE: [&str; 12] = ["nfs", "nfs4", "smbfs", "cifs", "smb3", "ceph", "fuse.sshfs", "fuse.rclone", "fuse.ceph", "fuse.encfs", "fuse.cryfs", "fuse.gocryptfs"];
const DISCS: [&str; 2] = ["iso9660", "udf"];

pub struct Settings {
    pub is_on: bool,
    /// Whether the index has the format that we write
    pub is_current: bool,
    folders: Vec<String>,
    without: Vec<String>,
    filters: Filters,
    /// Nobody looks into files of these kinds.
    without_kinds: HashSet<String>,
    /// Also files whose name begins with a dot
    hidden: bool,
    /// Only names, not what is in the files
    pub only_names: bool,
}

/// `*` for anything, `?` for one letter, and `[a-z]` for one of these
#[derive(Default)]
struct Filters {
    whole: HashSet<String>,
    ends: Vec<String>,
    patterns: Vec<Vec<Part>>,
}

/// A part of a pattern
enum Part {
    /// As many letters as there are, also none
    Star,
    /// One of these, from the first to the last of each pair, or one that isn't among them
    Set(Vec<(char, char)>, bool),
}

impl Part {
    fn one(from: char, to: char) -> Self { Self::Set(vec![(from, to)], true) }

    fn fits(&self, letter: char) -> bool { matches!(self, Self::Set(all, is_in) if all.iter().any(|(from, to)| (*from..=*to).contains(&letter)) == *is_in) }

    /// What is between two brackets, and what comes after them. KDE makes regular expressions of all patterns, so `*.[ch]`
    /// means two endings. Nothing if nobody has closed them: then the bracket is a letter like others.
    fn set(text: &[char]) -> Option<(Self, &[char])> {
        let (is_in, text) = if let ['^', rest @ ..] = text { (false, rest) } else { (true, text) };
        // One that comes first is in the set.
        let end = 1 + text.iter().skip(1).position(|c| *c == ']')?;
        let (mut inside, mut all) = (&text[..end], Vec::new());
        while let [from, rest @ ..] = inside {
            let (to, rest) = if let ['-', to, rest @ ..] = rest { (to, rest) } else { (from, rest) };
            all.push((*from, *to));
            inside = rest;
        }
        Some((Self::Set(all, is_in), &text[end + 1..]))
    }

    fn all(pattern: &str) -> Vec<Self> {
        let letters: Vec<char> = pattern.chars().collect();
        let (mut left, mut all) = (&letters[..], Vec::new());
        while let [letter, rest @ ..] = left {
            let (part, rest) = match letter {
                '*' => (Self::Star, rest),
                '?' => (Self::one('\0', char::MAX), rest),
                '[' => Self::set(rest).unwrap_or((Self::one('[', '['), rest)),
                letter => (Self::one(*letter, *letter), rest),
            };
            all.push(part);
            left = rest;
        }
        all
    }
}

fn fits(pattern: &[Part], text: &[char]) -> bool {
    let (mut p, mut t, mut star) = (0, 0, None);
    while t < text.len() {
        match pattern.get(p) {
            Some(Part::Star) => {
                star = Some((p, t));
                p += 1;
            }
            Some(part) if part.fits(text[t]) => {
                p += 1;
                t += 1;
            }
            _ => match star {
                // The last star takes one more.
                Some((at, taken)) => {
                    star = Some((at, taken + 1));
                    (p, t) = (at + 1, taken + 1);
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|part| matches!(part, Part::Star))
}

impl Filters {
    fn new(all: &[String]) -> Self {
        let mut filters = Self::default();
        for one in all {
            match one.strip_prefix('*') {
                Some(end) if !end.contains(['*', '?', '[']) => filters.ends.push(end.into()),
                _ if one.contains(['*', '?']) => filters.patterns.push(Part::all(one)),
                _ => drop(filters.whole.insert(one.clone())),
            }
        }
        filters
    }

    fn fits(&self, name: &str) -> bool {
        self.whole.contains(name) || self.ends.iter().any(|e| name.ends_with(&**e)) || !self.patterns.is_empty() && {
            let name: Vec<char> = name.chars().collect();
            self.patterns.iter().any(|p| fits(p, &name))
        }
    }
}

/// Longer paths first, by the length that Qt sees. `balooctl6` shows and writes them in this order.
fn longest_first(a: &str, b: &str) -> std::cmp::Ordering {
    let size = |path: &str| path.encode_utf16().count();
    size(b).cmp(&size(a)).then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
}

/// Names that don't belong into the index. Whoever has changed the list gets what is new in ours.
pub fn filters(config: &Config) -> Vec<String> {
    let standard = || FILTERS.iter().map(|f| (*f).to_owned()).collect::<Vec<_>>();
    let mut all = config.get(GENERAL, "exclude filters", standard());
    if config.get(GENERAL, "exclude filters version", 0) < VERSION {
        let new: Vec<_> = standard().into_iter().filter(|one| !all.contains(one)).collect();
        all.extend(new);
    }
    all
}

/// The user's folder. Without other settings, that is what belongs into the index.
pub fn home() -> String { std::env::home_dir().unwrap_or_default().to_string_lossy().into_owned() }

impl Settings {
    pub fn load() -> Self { Self::from(&Config::open(FILE)) }

    pub fn from(config: &Config) -> Self {
        Self {
            is_on: config.get(BASIC, "Indexing-Enabled", true),
            is_current: config.get(GENERAL, "dbVersion", 0) == FORMAT,
            folders: config.get(GENERAL, "folders", vec![home()]),
            without: config.get(GENERAL, "exclude folders", Vec::new()),
            filters: Filters::new(&filters(config)),
            without_kinds: config.get(GENERAL, "exclude mimetypes", KINDS.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>()).into_iter().collect(),
            hidden: config.get(GENERAL, "index hidden folders", false),
            only_names: config.get(GENERAL, "only basic indexing", false),
        }
    }

    /// All folders on one of the lists, also those that don't count because of another one
    pub fn written(&self, is_in: bool) -> Vec<String> {
        let all = if is_in { &self.folders } else { &self.without };
        let mut all: Vec<_> = all.iter().filter(|p| !p.is_empty()).map(|p| clean(p)).collect();
        all.sort_by(|a, b| longest_first(a, b));
        all.dedup();
        all
    }

    #[cfg(test)]
    pub fn only(folders: Vec<String>, without: Vec<String>, only_names: bool) -> Self {
        let filters = Filters::new(&FILTERS.iter().map(|f| (*f).to_owned()).collect::<Vec<_>>());
        Self { is_on: true, is_current: true, folders, without, filters, without_kinds: HashSet::new(), hidden: false, only_names }
    }

    /// The same without the names that people usually don't want
    #[cfg(test)]
    pub fn with_all_names(self) -> Self { Self { filters: Filters::new(&[]), ..self } }

    /// Writes down which format the index has now.
    pub fn is_new() -> anyhow::Result<()> {
        let mut config = Config::open(FILE);
        config.set(GENERAL, "dbVersion", &FORMAT);
        config.save()
    }
}

/// `/a//b/../c` as `/a/c/`
pub fn clean(path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    parts.iter().fold("/".to_owned(), |path, part| path + part + "/")
}

/// Whether a disk can go away any time. An encrypted one is a device on top of another.
fn is_loose(name: &str) -> bool {
    let Ok(device) = fs::canonicalize(format!("/sys/class/block/{name}")) else { return false };
    let is_removable = device.ancestors().any(|d| fs::read(d.join("removable")).is_ok_and(|text| text.starts_with(b"1")));
    let below = fs::read_dir(device.join("slaves")).into_iter().flatten().flatten();
    is_removable || device.to_string_lossy().contains("/usb") || below.into_iter().any(|d| is_loose(&d.file_name().to_string_lossy()))
}

fn can_go(mount: &Mount) -> bool {
    let is_there = || fs::canonicalize(&mount.device).ok().filter(|d| d.starts_with("/dev"));
    DISCS.contains(&&*mount.kind) || is_there().is_some_and(|d| d.file_name().is_some_and(|n| is_loose(&n.to_string_lossy())))
}

/// What is on it doesn't belong into the index, unless somebody has put the folder on the list.
fn is_away(mount: &Mount, can_go: impl Fn(&Mount) -> bool) -> bool { ELSEWHERE.contains(&&*mount.kind) || mount.kind == "overlay" || mount.device.starts_with("//") || can_go(mount) }

/// The folders, with everything that is mounted in them now
pub struct Folders {
    /// Longer paths come first. Each says whether what is in it belongs into the index.
    all: Vec<(String, bool)>,
    settings: Settings,
}

impl Folders {
    pub fn new(settings: Settings, mounts: &[Mount]) -> Self { Self::with(settings, mounts, can_go) }

    fn with(settings: Settings, mounts: &[Mount], can_go: impl Fn(&Mount) -> bool) -> Self {
        let mut all: Vec<(String, bool)> = Vec::new();
        let mut add = |path: &str, is_in: bool| {
            let path = clean(path);
            if !all.iter().any(|(p, _)| *p == path) {
                all.push((path, is_in));
            }
        };
        settings.folders.iter().filter(|p| !p.is_empty()).for_each(|p| add(p, true));
        settings.without.iter().filter(|p| !p.is_empty()).for_each(|p| add(p, false));
        mounts.iter().filter(|m| is_away(m, &can_go)).filter_map(|m| m.place.to_str()).for_each(|p| add(p, false));
        all.sort_by(|a, b| longest_first(&a.0, &b.0));
        // What isn't in one of the folders is left out anyway.
        let known = all.clone();
        let mut at = 0;
        all.retain(|(path, is_in)| {
            at += 1;
            *is_in || known[at..].iter().find(|(p, _)| path.starts_with(&**p)).is_some_and(|(_, above)| *above)
        });
        Self { all, settings }
    }

    /// The folders to go through, and those inside of them to leave out
    pub fn list(&self, is_in: bool) -> impl Iterator<Item = &str> { self.all.iter().filter(move |f| f.1 == is_in).map(|f| &*f.0) }

    pub fn only_names(&self) -> bool { self.settings.only_names }

    /// Whether somebody should look into files of this kind
    pub fn wants_kind(&self, kind: &str) -> bool { !self.settings.without_kinds.contains(kind) }

    /// The folder on the list that this one is in. `path` ends with a slash.
    fn rule(&self, path: &str) -> Option<&(String, bool)> { self.all.iter().find(|(p, _)| path.starts_with(&**p)) }

    /// Whether this folder is where another disk begins that we should leave alone. It may have come a moment ago, like an
    /// encrypted folder that somebody has just opened.
    pub fn is_border(&self, path: &str) -> bool {
        let is_on_list = self.list(true).any(|folder| folder.strip_suffix('/') == Some(path));
        !is_on_list && mounts::read().iter().rev().find(|m| m.place.as_os_str() == path).is_some_and(|m| is_away(m, can_go))
    }

    /// By the name alone
    pub fn wants_name(&self, name: &str) -> bool { (self.settings.hidden || !name.starts_with('.')) && !self.settings.filters.fits(name) }

    /// A file or a folder, by its whole path
    pub fn wants(&self, path: &str) -> bool {
        let path = clean(path);
        self.rule(&path).is_some_and(|(folder, is_in)| *is_in && path[folder.len()..].split('/').filter(|n| !n.is_empty()).all(|n| self.wants_name(n)))
    }

    /// A folder inside of one that is wanted
    pub fn wants_inside(&self, path: &str, name: &str) -> bool {
        // Most are in no folder of their own, so the short way is worth it.
        let own = self.all.iter().find(|(p, _)| p.strip_suffix('/') == Some(path));
        own.map_or_else(|| self.wants_name(name), |(_, is_in)| *is_in)
    }

    /// Whether one of the folders on the list is in there
    pub fn has_inside(&self, path: &str) -> bool { self.list(true).any(|folder| folder.strip_prefix(path).is_some_and(|rest| rest.len() > 1 && rest.starts_with('/'))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(folders: &[&str], without: &[&str], hidden: bool, mounts: &[(&str, &str)]) -> Folders {
        let text = |all: &[&str]| all.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
        let settings = Settings { hidden, ..Settings::only(text(folders), text(without), false) };
        let mounts: Vec<Mount> = mounts.iter().map(|(place, kind)| Mount { number: String::new(), part: "/".into(), place: place.into(), kind: (*kind).into(), device: String::new() }).collect();
        Folders::with(settings, &mounts, |m| m.kind == "vfat")
    }

    #[test]
    fn patterns() {
        let filters = Filters::new(&["*.c++", "moc_*.cpp", "*~", ".xsession-errors*", "a?c", "po", "*.vm*"].map(String::from));
        for (name, is) in [("x.c++", true), ("x.c", false), ("moc_x.cpp", true), ("moc_.cpp.x", false), ("moc_.cpp.cpp", true), ("x~", true), (".xsession-errors", true), ("aäc", true), ("ac", false), ("po", true), ("pot", false), ("a.vmdk", true)] {
            assert_eq!(filters.fits(name), is, "{name}");
        }
        for (pattern, right, wrong) in [
            ("[xy]*", &["x", "y.txt"][..], &["z", "[xy]", "ax"][..]), ("*.[ch]", &["a.c", "a.h", ".c"], &["a.", "a.o", "a.ch"]), ("*[z].txt", &["z.txt", "xz.txt"], &["x.txt"]), ("a[0-9b-]?*", &["a1x", "abxx", "a-x"], &["a1", "acx"]),
            ("*[^a-c]", &["d", "ad", "é"], &["a", "", "db"]), ("[]a]*", &["]", "ab"], &["b"]), ("*[z", &["a[z", "[z"], &["z"]), ("*[", &["a["], &["a"]), ("*[]", &["a[]"], &["a"]), ("[^*", &["[^a"], &["a"]), ("[z-a]*", &[], &["a", "z", "-"]),
            // Without a star, it's only a name.
            ("[ab]", &["[ab]"], &["a"]),
        ] {
            let filters = Filters::new(&[pattern.to_owned()]);
            assert!(right.iter().all(|n| filters.fits(n)) && !wrong.iter().any(|n| filters.fits(n)), "{pattern}");
        }
    }

    #[test]
    fn only_what_is_wanted() {
        let f = folders(&["/home/sam", "/home/sam/.notes", "/data/"], &["/home/sam/old", "/etc", "/home/sam/old/worse"], false, &[("/home/sam/stick", "vfat"), ("/home/sam/server", "fuse.sshfs"), ("/home", "btrfs"), ("/", "vfat")]);
        assert_eq!(f.list(true).collect::<Vec<_>>(), ["/home/sam/.notes/", "/home/sam/", "/data/"]);
        assert_eq!(f.list(false).collect::<Vec<_>>(), ["/home/sam/server/", "/home/sam/stick/", "/home/sam/old/"]);
        for (path, is) in [("/home/sam", true), ("/home/sam/a/b", true), ("/home/sam/a/.b/c", false), ("/home/sam/.notes/a", true), ("/home/sam/.notes/.a", false), ("/home/sam/old/a", false), ("/home/sam/old/worse", false), ("/home/sam/older", true), ("/home", false), ("/home/sam/node_modules/x", false), ("/home/sam/stick/x", false), ("//data//x/", true)] {
            assert_eq!(f.wants(path), is, "{path}");
        }
        assert!(f.wants("/home/sam/a.txt") && !f.wants("/home/sam/a.o") && !f.wants("/home/sam/.a") && !f.wants("/home/x"));
        assert!(f.has_inside("/home") && f.has_inside("/home/sam") && !f.has_inside("/home/sam/.notes") && !f.has_inside("/home/sa"));
        for (path, name, is) in [("/home/sam/.notes", ".notes", true), ("/home/sam/old", "old", false), ("/home/sam/x", "x", true), ("/home/sam/.x", ".x", false)] {
            assert_eq!(f.wants_inside(path, name), is, "{path}");
        }
        assert!(folders(&["/a"], &[], true, &[]).wants("/a/.b/.c"));
        let all = Folders::with(Settings::only(vec!["/a".into()], Vec::new(), false).with_all_names(), &[], |_| false);
        assert!(all.wants("/a/b.o") && all.wants("/a/b.") && !all.wants("/a/.b"));
    }
}
