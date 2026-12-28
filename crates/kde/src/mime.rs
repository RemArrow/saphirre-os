// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What kind of file something is, by its name and its first bytes. Comes to the same results as Qt's QMimeDatabase.
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::{env, str};

const UNKNOWN: &str = "application/octet-stream";
/// What isn't a plain letter in a pattern
const WILD: [char; 3] = ['*', '?', '['];
/// Qt looks at so many bytes.
const LOOK: u64 = 16384;

/// `$XDG_DATA_HOME`, then the system's folders.
pub fn data_folders() -> Vec<PathBuf> {
    let home = env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| env::home_dir().unwrap_or_default().join(".local/share"));
    let system = env::var_os("XDG_DATA_DIRS").filter(|l| !l.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    std::iter::once(home).chain(env::split_paths(&system).filter(|p| p.is_absolute())).collect()
}

/// The names in a folder, in the order of Qt's QDir. It ignores hidden ones, unless it is asked for them, and small and capital letters.
pub fn names_in(folder: &Path, hidden: bool, fits: impl Fn(&Path) -> bool) -> Vec<String> {
    let all = fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| fits(&e.path()));
    let mut names: Vec<_> = all.map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| hidden || !n.starts_with('.')).collect();
    names.sort_by_cached_key(|n| (n.to_lowercase().encode_utf16().collect::<Vec<_>>(), n.clone()));
    names
}

struct Glob {
    folder: usize,
    weight: i32,
    kind: String,
    pattern: String,
    exact_case: bool,
}

impl Glob {
    /// Most are a star and an ending.
    fn ending(&self) -> Option<&[u8]> { self.pattern.strip_prefix('*').filter(|end| !end.contains(WILD)).map(str::as_bytes) }
}

struct Rule {
    level: usize,
    start: usize,
    range: usize,
    value: Vec<u8>,
    mask: Option<Vec<u8>>,
}

impl Rule {
    fn fits(&self, data: &[u8]) -> bool {
        (self.start..self.start.saturating_add(self.range)).map_while(|at| data.get(at..at.checked_add(self.value.len())?)).any(|part| match &self.mask {
            Some(mask) => part.iter().zip(&self.value).zip(mask).all(|((a, b), m)| a & m == b & m),
            None => part == self.value,
        })
    }
}

struct Magic {
    priority: i32,
    kind: String,
    rules: Vec<Rule>,
}

#[derive(Default)]
pub struct Types {
    globs: Vec<Glob>,
    /// Those with an ending, sorted by it, from its last letter to its first
    endings: Vec<u32>,
    others: Vec<u32>,
    magic: Vec<Magic>,
    aliases: HashMap<String, String>,
    icons: HashMap<String, String>,
    parents: HashMap<String, Vec<String>>,
}

/// The types that fit a name. The best ones are also in `best`.
#[derive(Default)]
struct Names<'a> {
    all: Vec<&'a str>,
    best: Vec<&'a str>,
    weight: i32,
    length: usize,
}

impl<'a> Names<'a> {
    fn add(&mut self, glob: &'a Glob) {
        let length = glob.pattern.chars().count();
        if self.all.contains(&&*glob.kind) {
            return;
        }
        if glob.weight < self.weight {
            self.all.push(&glob.kind);
            return;
        }
        // Of equal ones the longer pattern wins: .tar.gz over .gz.
        let better = glob.weight > self.weight || length > self.length;
        if glob.weight == self.weight && length < self.length {
            return;
        }
        if better {
            self.best.clear();
            (self.length, self.weight) = (length, glob.weight);
            self.all.insert(0, &glob.kind);
        } else {
            self.all.push(&glob.kind);
        }
        self.best.push(&glob.kind);
    }
}

/// `*`, `?` and `[a-z]`.
fn fits(pattern: &[char], text: &[char]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some(('*', rest)) => (0..=text.len()).any(|at| fits(rest, &text[at..])),
        Some(('?', rest)) => !text.is_empty() && fits(rest, &text[1..]),
        Some(('[', rest)) if rest.contains(&']') => {
            let end = rest.iter().position(|&c| c == ']').unwrap_or_default();
            let Some((c, after)) = text.split_first() else { return false };
            let (set, not) = match rest[..end].split_first() {
                Some(('!' | '^', set)) => (set, true),
                _ => (&rest[..end], false),
            };
            let (mut at, mut found) = (0, false);
            while at < set.len() {
                let range = set.len() > at + 2 && set[at + 1] == '-';
                found |= if range { (set[at]..=set[at + 2]).contains(c) } else { set[at] == *c };
                at += if range { 3 } else { 1 };
            }
            found != not && fits(&rest[end + 1..], after)
        }
        Some((c, rest)) => text.first() == Some(c) && fits(rest, &text[1..]),
    }
}

fn number(bytes: &mut &[u8]) -> Option<usize> {
    let end = bytes.iter().position(|b| !b.is_ascii_digit()).unwrap_or(bytes.len());
    let n = str::from_utf8(&bytes[..end]).ok()?.parse().ok()?;
    *bytes = &bytes[end..];
    Some(n)
}

fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (first, rest) = bytes.split_at_checked(count)?;
    *bytes = rest;
    Some(first)
}

/// `1>64=` length value `&` mask `~` word size `+` range, all but the first three only if needed.
fn rule(bytes: &mut &[u8]) -> Option<Rule> {
    let level = if bytes.first() == Some(&b'>') { 0 } else { number(bytes)? };
    take(bytes, 1).filter(|b| *b == b">")?;
    let start = number(bytes)?;
    take(bytes, 1).filter(|b| *b == b"=")?;
    let length = u16::from_be_bytes(take(bytes, 2)?.try_into().ok()?).into();
    let mut value = take(bytes, length)?.to_vec();
    let (mut mask, mut range) = (None, 1);
    loop {
        match take(bytes, 1)?[0] {
            b'\n' => break,
            b'&' => mask = Some(take(bytes, length)?.to_vec()),
            b'~' => {
                let word = number(bytes)?;
                if cfg!(target_endian = "little") && word > 1 {
                    value.chunks_mut(word).for_each(<[u8]>::reverse);
                    mask.iter_mut().for_each(|m: &mut Vec<u8>| m.chunks_mut(word).for_each(<[u8]>::reverse));
                }
            }
            b'+' => range = number(bytes)?,
            _ => return None,
        }
    }
    Some(Rule { level, start, range, value, mask })
}

fn magic(file: &[u8]) -> Option<Vec<Magic>> {
    let mut bytes = file.strip_prefix(b"MIME-Magic\0\n")?;
    let mut all: Vec<Magic> = Vec::new();
    while let Some(first) = bytes.first() {
        if *first == b'[' {
            let end = bytes.iter().position(|&b| b == b'\n')?;
            let line = str::from_utf8(&bytes[1..end]).ok()?.strip_suffix(']')?;
            let (priority, kind) = line.split_once(':')?;
            all.push(Magic { priority: priority.parse().ok()?, kind: kind.into(), rules: Vec::new() });
            bytes = &bytes[end + 1..];
        } else {
            let rule = rule(&mut bytes)?;
            all.last_mut()?.rules.push(rule);
        }
    }
    Some(all)
}

impl Magic {
    /// One line has to fit, and one below it if there are any.
    fn fits(&self, data: &[u8]) -> bool { self.below(0, 0, data) }

    fn below(&self, mut at: usize, level: usize, data: &[u8]) -> bool {
        while let Some(rule) = self.rules.get(at).filter(|r| r.level >= level) {
            if rule.level == level && rule.fits(data) {
                let deeper = self.rules.get(at + 1).is_some_and(|r| r.level > level);
                if !deeper || self.below(at + 1, level + 1, data) {
                    return true;
                }
            }
            at += 1;
        }
        false
    }
}

fn is_text(data: &[u8]) -> bool {
    [b"\xfe\xff", b"\xff\xfe"].iter().any(|mark| data.starts_with(*mark)) || data.iter().take(128).all(|&b| b >= 32 || matches!(b, b'\t' | b'\n' | b'\r'))
}

impl Types {
    pub fn load() -> Self { Self::from(&data_folders()) }

    pub fn from(folders: &[PathBuf]) -> Self {
        let mut types = Self::default();
        let mut hidden = HashSet::new();
        for (number, folder) in folders.iter().map(|f| f.join("mime")).enumerate() {
            let text = |name| fs::read_to_string(folder.join(name)).unwrap_or_default();
            let mut hide = Vec::new();
            for line in text("globs2").lines().filter(|l| !l.starts_with('#')) {
                let mut parts = line.splitn(4, ':');
                let (Some(weight), Some(kind), Some(pattern)) = (parts.next().and_then(|w| w.parse().ok()), parts.next(), parts.next()) else { continue };
                if pattern == "__NOGLOBS__" {
                    hide.push(kind.to_owned());
                } else if !hidden.contains(kind) {
                    let exact_case = parts.next().is_some_and(|flags| flags.split(',').any(|f| f == "cs"));
                    // Each line with `cs` comes again without it, for old programs.
                    if types.globs.last().is_some_and(|g| g.exact_case && !exact_case && g.kind == kind && g.pattern == pattern) {
                        continue;
                    }
                    types.globs.push(Glob { folder: number, weight, kind: kind.into(), pattern: if exact_case { pattern.into() } else { pattern.to_lowercase() }, exact_case });
                }
            }
            // A folder hides what those after it say.
            hidden.extend(hide);
            for line in text("aliases").lines() {
                if let Some((alias, name)) = line.split_once(' ') {
                    types.aliases.entry(alias.into()).or_insert_with(|| name.into());
                }
            }
            for line in text("icons").lines() {
                if let Some((kind, icon)) = line.split_once(':') {
                    types.icons.entry(kind.into()).or_insert_with(|| icon.into());
                }
            }
            for line in text("subclasses").lines() {
                if let Some((child, parent)) = line.split_once(' ') {
                    types.parents.entry(child.into()).or_default().push(parent.into());
                }
            }
            types.magic.extend(fs::read(folder.join("magic")).ok().and_then(|f| magic(&f)).unwrap_or_default());
        }
        let ending = |i: &u32| types.globs[*i as usize].ending();
        (types.endings, types.others) = (0..types.globs.len() as u32).partition(|i| ending(i).is_some());
        types.endings.sort_by(|a, b| ending(a).into_iter().flatten().rev().cmp(ending(b).into_iter().flatten().rev()));
        types.magic.sort_by_key(|m| -m.priority);
        types
    }

    pub fn name<'a>(&'a self, kind: &'a str) -> &'a str { self.aliases.get(kind).map_or(kind, |n| n) }

    /// The name of its picture in a set of icons
    pub fn icon(&self, kind: &str) -> String { self.icons.get(kind).cloned().unwrap_or_else(|| kind.replace('/', "-")) }

    /// More general types, closest first.
    pub fn parents(&self, kind: &str) -> Vec<String> {
        let kind = self.name(kind);
        let mut parents: Vec<String> = self.parents.get(kind).into_iter().flatten().map(|p| self.name(p).to_owned()).collect();
        let (group, _) = kind.split_once('/').unwrap_or_default();
        if group == "text" && kind != "text/plain" {
            // Also if the list names others
            if parents.iter().all(|p| p != "text/plain") {
                parents.push("text/plain".into());
            }
        } else if parents.is_empty() && !matches!(group, "inode" | "all" | "fonts" | "print" | "uri") && kind != UNKNOWN {
            parents.push(UNKNOWN.into());
        }
        parents
    }

    /// Is `kind` a special case of `other`?
    pub fn is(&self, kind: &str, other: &str) -> bool {
        let (mut open, mut seen, other) = (vec![self.name(kind).to_owned()], HashSet::new(), self.name(other));
        while let Some(kind) = open.pop() {
            if kind == other {
                return true;
            }
            if seen.insert(kind.clone()) {
                open.extend(self.parents(&kind));
            }
        }
        false
    }

    /// Adds the patterns whose ending this name has, the longest last. There has to be something before a long ending.
    fn by_ending(&self, name: &str, all: &mut Vec<u32>) {
        let glob = |i: &u32| &self.globs[*i as usize];
        let mut left = &self.endings[..];
        let mut letters = name.bytes().rev();
        for count in 0.. {
            // The short ones come first.
            let done = left.partition_point(|i| glob(i).ending().is_some_and(|e| e.len() == count));
            if count < 2 || count < name.len() {
                all.extend(&left[..done]);
            }
            left = &left[done..];
            let Some(letter) = letters.next().filter(|_| !left.is_empty()) else { return };
            let next = |i: &u32| glob(i).ending().map(|e| e[e.len() - 1 - count]);
            left = &left[left.partition_point(|i| next(i) < Some(letter))..];
            left = &left[..left.partition_point(|i| next(i) == Some(letter))];
        }
    }

    /// As Qt does it with the lists of the system: each folder says something of its own, and in there a whole name comes
    /// before the longest ending, and that before all other patterns.
    fn by_name(&self, name: &str) -> Names<'_> {
        let lower = name.to_lowercase();
        let glob = |i: &u32| &self.globs[*i as usize];
        let is_whole = |i: &u32| !glob(i).pattern.contains(WILD);
        let (mut small, mut exact) = (Vec::new(), Vec::new());
        self.by_ending(&lower, &mut small);
        small.retain(|i| !glob(i).exact_case);
        self.by_ending(name, &mut exact);
        let others: Vec<u32> = self.others.iter().copied().filter(|i| {
            let (glob, whole) = (glob(i), is_whole(i));
            let text = if glob.exact_case { name } else { &*lower };
            let first = glob.pattern.chars().next();
            let may_fit = first.is_some_and(|c| WILD.contains(&c)) || first == text.chars().next();
            if whole { glob.pattern == text } else { may_fit && fits(&glob.pattern.chars().collect::<Vec<_>>(), &text.chars().collect::<Vec<_>>()) }
        }).collect();
        let mut names = Names::default();
        let mut folders: Vec<usize> = small.iter().chain(&exact).chain(&others).map(|i| glob(i).folder).collect();
        folders.sort_unstable();
        folders.dedup();
        for folder in folders {
            let here = |all: &[u32]| all.iter().copied().filter(|i| glob(i).folder == folder).collect::<Vec<_>>();
            let longest = |all: &[u32]| {
                let mut all = here(all);
                // The longest come last.
                let most = all.last().map(|i| glob(i).pattern.len());
                all.retain(|i| Some(glob(i).pattern.len()) == most);
                all
            };
            let (whole, rest): (Vec<_>, Vec<_>) = here(&others).into_iter().partition(is_whole);
            let mut found = [whole, longest(&small), longest(&exact), rest].into_iter().find(|f| !f.is_empty()).unwrap_or_default();
            // They come in the order in which Qt looks at them.
            found.sort_unstable();
            found.iter().for_each(|i| names.add(&self.globs[*i as usize]));
        }
        names
    }

    fn by_data(&self, data: &[u8]) -> (&str, bool) {
        if data.is_empty() {
            return ("application/x-zerosize", true);
        }
        match self.magic.iter().find(|m| m.fits(data)) {
            Some(m) => (self.name(&m.kind), true),
            None if is_text(data) => ("text/plain", true),
            None => (UNKNOWN, false),
        }
    }

    pub fn of(&self, file: &Path) -> String {
        let Ok(about) = fs::metadata(file) else { return self.of_name(file) };
        let kind = about.file_type();
        let special = [(kind.is_dir(), "directory"), (kind.is_char_device(), "chardevice"), (kind.is_block_device(), "blockdevice"), (kind.is_fifo(), "fifo"), (kind.is_socket(), "socket")];
        if let Some((_, name)) = special.iter().find(|(is, _)| *is) {
            return format!("inode/{name}");
        }
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let mut names = self.by_name(&name);
        if let [only] = names.all[..] {
            return self.name(only).into();
        }
        let mut data = Vec::new();
        let read = File::open(file).and_then(|f| f.take(LOOK).read_to_end(&mut data)).is_ok();
        if !read {
            data.clear();
        }
        let (seen, sure) = if read { self.by_data(&data) } else { (UNKNOWN, false) };
        if sure {
            if names.best.contains(&seen) || names.all.is_empty() {
                return seen.into();
            }
            if let Some(closer) = names.all.iter().find(|n| self.is(n, seen)) {
                return self.name(closer).into();
            }
        }
        // Of several, those go that have rules for what is in the file, none of which fits.
        if read && names.best.len() > 1 {
            let is_wrong = |kind: &&str| {
                let mut rules = self.magic.iter().filter(|m| m.kind == *kind).peekable();
                rules.peek().is_some() && !rules.any(|m| m.fits(&data))
            };
            let left: Vec<_> = names.best.iter().copied().filter(|k| !is_wrong(k)).collect();
            if !left.is_empty() {
                names.best = left;
            }
        }
        names.best.sort_unstable();
        names.best.first().map_or(seen, |n| self.name(n)).into()
    }

    /// Only by what is in it
    pub fn of_content(&self, data: &[u8]) -> &str { self.by_data(data).0 }

    /// By both, for somebody who wants to look into it: what is in the file counts, unless the name says the same more
    /// exactly. As KFileMetaData's `strictMimeType`. Without `data`, nobody can read it.
    pub fn strict(&self, name: &str, data: Option<&[u8]>) -> String {
        let mut names = self.by_name(name).best;
        names.sort_unstable();
        let seen = data.map_or(UNKNOWN, |d| self.by_data(d).0);
        let names: Vec<&str> = names.into_iter().map(|n| self.name(n)).collect();
        let closer = names.iter().find(|n| **n == seen).or_else(|| names.iter().find(|n| self.is(n, seen)));
        closer.map_or(seen, |n| *n).into()
    }

    /// Older names of a type
    pub fn aliases(&self, kind: &str) -> Vec<&str> {
        let mut all: Vec<&str> = self.aliases.iter().filter(|(_, name)| *name == kind).map(|(alias, _)| &**alias).collect();
        all.sort_unstable();
        all
    }

    /// Of something that isn't there.
    pub fn of_name(&self, file: &Path) -> String {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let mut names = self.by_name(&name);
        names.best.sort_unstable();
        names.best.first().map_or(UNKNOWN, |n| self.name(n)).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn types() -> Types {
        // Each test has its own thread.
        let folder = env::temp_dir().join(format!("saphirre-mime-{}-{:?}", std::process::id(), std::thread::current().id()));
        fs::create_dir_all(folder.join("mime")).unwrap();
        let write = |name: &str, text: &[u8]| fs::write(folder.join("mime").join(name), text).unwrap();
        write("globs2", b"# list\n80:text/x-make:makefile.*\n50:application/gzip:*.gz\n50:application/x-tar-gz:*.tar.gz\n50:text/x-c++src:*.C:cs\n50:text/x-c++src:*.C\n50:text/x-csrc:*.c:cs\n50:text/x-csrc:*.c\n50:text/one:*.x\n50:text/two:*.x\n40:text/low:*.gz\n50:text/old:*~\n50:text/read:readme\n50:text/page:*.[1-9]\n");
        write("subclasses", b"application/x-tar-gz application/gzip\ntext/two application/special\n");
        write("aliases", b"text/c text/x-csrc\n");
        write("magic", b"MIME-Magic\0\n[60:application/gzip]\n>0=\0\x02\x1f\x8b\n[50:application/special]\n>4=\0\x02AB+3\n1>0=\0\x01X\n1>0=\0\x01Y&\xdf\n[40:application/word]\n>0=\0\x02\x01\x02~2\n");
        let types = Types::from(std::slice::from_ref(&folder));
        fs::remove_dir_all(folder).unwrap();
        types
    }

    #[test]
    fn names() {
        let t = types();
        assert_eq!(t.of_name(Path::new("/a/b.tar.gz")), "application/x-tar-gz");
        assert_eq!(t.of_name(Path::new("B.GZ")), "application/gzip");
        assert_eq!((&*t.of_name(Path::new("a.C")), &*t.of_name(Path::new("a.c"))), ("text/x-c++src", "text/x-csrc"));
        assert_eq!(t.of_name(Path::new("Makefile.gz")), "application/gzip");
        assert_eq!((&*t.of_name(Path::new("makefile.in")), &*t.of_name(Path::new(".gz")), &*t.of_name(Path::new("~"))), ("text/x-make", UNKNOWN, "text/old"));
        assert_eq!((&*t.of_name(Path::new("a.c~")), &*t.of_name(Path::new("ReadMe")), &*t.of_name(Path::new("ls.1"))), ("text/old", "text/read", "text/page"));
        assert!(["nothing", "gz", "", "readme.", "z"].iter().all(|n| t.of_name(Path::new(n)) == UNKNOWN));
    }

    #[test]
    fn contents() {
        let t = types();
        assert_eq!(t.by_data(b"\x1f\x8b.."), ("application/gzip", true));
        assert_eq!(t.by_data(b"X...AB"), ("application/special", true));
        assert_eq!(t.by_data(b"y.....AB"), ("application/special", true));
        assert_eq!(t.by_data(b"Z...AB"), ("text/plain", true));
        assert_eq!(t.by_data(if cfg!(target_endian = "little") { b"\x02\x01" } else { b"\x01\x02" }).0, "application/word");
        assert_eq!((t.by_data(b""), t.by_data(b"\0\0")), (("application/x-zerosize", true), (UNKNOWN, false)));
        // The name wins where it only says it more exactly, or where nobody can read the file.
        assert_eq!((&*t.strict("a.x", Some(b"some text")), &*t.strict("a.x", Some(b"X...AB"))), ("text/one", "text/two"));
        assert_eq!((&*t.strict("a.x", Some(b"\x1f\x8b..")), &*t.strict("a.tar.gz", Some(b"\x1f\x8b.."))), ("application/gzip", "application/x-tar-gz"));
        assert_eq!((&*t.strict("a.c", None), &*t.strict("a", None), &*t.strict("a.c", Some(b""))), ("text/x-csrc", UNKNOWN, "application/x-zerosize"));
        assert_eq!((t.aliases("text/x-csrc"), t.aliases("text/c")), (vec!["text/c"], vec![]));
    }

    #[test]
    fn relatives() {
        let t = types();
        assert!(t.is("application/x-tar-gz", "application/gzip") && t.is("text/c", "text/x-csrc") && t.is("text/c", "text/plain"));
        assert_eq!(t.parents("text/two"), ["application/special", "text/plain"]);
        assert!(!t.is("inode/directory", UNKNOWN) && !t.is("application/gzip", "application/x-tar-gz"));
    }

    #[test]
    fn patterns() {
        let f = |p: &str, t: &str| fits(&p.chars().collect::<Vec<_>>(), &t.chars().collect::<Vec<_>>());
        assert!(f("*.[0-9]", "ls.1") && f("a*b*", "aXbY") && f("[!a]?", "bc") && f("", ""));
        assert!(!f("*.[0-9]", "ls.x") && !f("[!a]?", "ac") && !f("a", "ab"));
    }
}
