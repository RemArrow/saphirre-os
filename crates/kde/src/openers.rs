// SPDX-FileCopyrightText: 2000 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2006-2020 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Which programs open a kind of file or link, the best one first: by what their entries in the menu say, by the lists
//! `mimeapps.list` of the user, the desktop and the system, and by more general kinds. KDE keeps all this in a file of its
//! own and looks at every start whether it is out of date. Reading everything anew takes about as long.
use crate::config::{Config, system_folders, user_folder};
use crate::mime::{Types, data_folders};
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::{env, fs};

const GROUP: &str = "Desktop Entry";
/// Kinds that stand for the beginning of a link. No list has their names.
pub const SCHEME: &str = "x-scheme-handler/";
const ENDING: &str = ".desktop";
/// No entry has so many bytes.
const MOST: u64 = 4 << 20;

/// An entry in the menu, or a file like that somewhere else
pub struct Program {
    pub file: PathBuf,
    /// Its path below the folder of the menu, with dashes and the ending. Nothing for a file from somewhere else.
    pub id: String,
    settings: Config,
}

impl Program {
    /// Nothing if it is no program, somebody took it away, or what it starts isn't there
    pub fn read(file: &Path, id: String) -> Option<Self> {
        // Reading something else with this name could take forever.
        file.metadata().ok().filter(|m| m.is_file() && m.len() < MOST)?;
        let program = Self { file: file.into(), id, settings: Config::of(&[file.into()]) };
        let is_kind = program.settings.local(GROUP, "Type").is_none_or(|t| matches!(&*t, "" | "Application" | "Service"));
        let is_there = |name: &str| name.is_empty() || executable(name).is_some();
        (!program.is("Hidden") && is_kind && is_there(&program.text("TryExec"))).then_some(program)
    }

    /// In the user's language, if it has that
    pub fn text(&self, key: &str) -> String { self.settings.translated(GROUP, key).unwrap_or_default() }

    pub fn is(&self, key: &str) -> bool { self.settings.get(GROUP, key, false) }

    pub fn has(&self, key: &str) -> bool { self.settings.text(GROUP, key).is_some() }

    pub fn list(&self, key: &str) -> Vec<String> { list(&self.text(key)) }

    /// The name of the file without its ending
    pub fn short(&self) -> String { short(&self.file.to_string_lossy()) }

    pub fn name(&self) -> String { Some(self.text("Name")).filter(|n| !n.is_empty()).unwrap_or_else(|| self.short()) }

    /// Whether it is for this desktop
    pub fn is_shown(&self) -> bool {
        let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let mut desktops: Vec<_> = desktops.split(':').filter(|d| !d.is_empty()).collect();
        if desktops.is_empty() {
            desktops.push("KDE");
        }
        let names = |key: &str| self.text(key).split(';').any(|d| desktops.contains(&d));
        if self.has("OnlyShowIn") { names("OnlyShowIn") } else { !self.has("NotShowIn") || !names("NotShowIn") }
    }
}

/// Without the folder and the last ending
pub fn short(file: &str) -> String {
    let name = file.rsplit('/').next().unwrap_or_default();
    name.rsplit_once('.').map_or(name, |(name, _)| name).into()
}

/// A list as the freedesktop.org writes them. A backslash comes before what belongs to a part.
pub fn list(text: &str) -> Vec<String> {
    let (mut all, mut now, mut letters) = (Vec::new(), String::new(), text.chars());
    while let Some(c) = letters.next() {
        match c {
            '\\' => now.extend(letters.next()),
            ';' => all.push(std::mem::take(&mut now)),
            _ => now.push(c),
        }
    }
    if !now.is_empty() {
        all.push(now);
    }
    all
}

/// Without `//`, `.` and `..`, as Qt writes a path. It doesn't look at links.
pub fn tidy(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => _ = parts.pop(),
            _ => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

/// Where a program is: this path, or a name in one of the usual folders
pub fn executable(name: &str) -> Option<PathBuf> {
    let can_run = |p: &Path| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) && rustix::fs::access(p, rustix::fs::Access::EXEC_OK).is_ok();
    if name.starts_with('/') {
        return Some(PathBuf::from(tidy(name))).filter(|p| can_run(p));
    }
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path).filter(|f| f.is_absolute()).map(|f| f.join(name)).find(|p| can_run(p))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Offer {
    program: usize,
    preference: i32,
    /// How many steps of kinds are between what is asked for and what the program names
    level: i32,
}

#[derive(Default)]
struct Offers {
    all: Vec<Offer>,
    /// Taken away by a list. They don't come back through a more general kind.
    gone: HashSet<usize>,
}

impl Offers {
    fn add(&mut self, new: Offer) {
        match self.all.iter_mut().find(|o| o.program == new.program) {
            Some(old) => (old.preference, old.level) = (old.preference.max(new.preference), old.level.min(new.level)),
            None => self.all.push(new),
        }
    }
}

pub struct Openers {
    pub all: Vec<Program>,
    kinds: HashMap<String, Offers>,
    /// All kinds of files that the system knows
    known: HashSet<String>,
    /// All kinds of links that the entry of a program names. For KDE these are files in the end, too, but not those that only
    /// a list names.
    links: HashSet<String>,
}

impl Openers {
    /// Only the programs, without what they open
    pub fn programs() -> Self {
        let mut all = Vec::new();
        data_folders().iter().for_each(|f| collect(&f.join("applications"), "", &mut all));
        Self { all, kinds: HashMap::new(), known: HashSet::new(), links: HashSet::new() }
    }

    pub fn load(types: &Types) -> Self {
        let folders = data_folders();
        let mut known = HashSet::new();
        for text in folders.iter().filter_map(|f| fs::read_to_string(f.join("mime/types")).ok()) {
            known.extend(text.lines().map(str::to_owned));
        }
        let mut openers = Self { known, ..Self::programs() };
        openers.offer(types);
        for (n, file) in lists().iter().rev().enumerate() {
            openers.read(file, 1000 + 50 * n as i32, types);
        }
        openers
    }

    /// Its proper name, if the system knows it
    pub fn kind(&self, name: &str, types: &Types) -> Option<String> { Some(types.name(name).to_owned()).filter(|n| self.known.contains(n)) }

    /// What the programs themselves say
    fn offer(&mut self, types: &Types) {
        for (n, program) in self.all.iter().enumerate().filter(|(_, p)| p.is_shown()) {
            let names = program.list("MimeType");
            for name in &names {
                let kind = match self.kind(name, types) {
                    Some(kind) => kind,
                    None if name.starts_with(SCHEME) => {
                        self.links.insert(name.clone());
                        name.clone()
                    }
                    None => continue,
                };
                // Something more general that it names, too, is enough.
                if self.known.contains(&kind) && names.iter().any(|other| other != name && types.name(other) != kind && types.is(&kind, other)) {
                    continue;
                }
                self.kinds.entry(kind).or_default().add(Offer { program: n, preference: 1, level: 0 });
            }
        }
    }

    /// One of the lists. Those that are read later count more.
    fn read(&mut self, file: &Path, preference: i32, types: &Types) {
        let settings = Config::of(&[file.into()]);
        let entries = |group: &str| -> Vec<(String, Vec<String>)> { settings.keys(group).into_iter().map(|k| (k.clone(), list(&settings.local(group, &k).unwrap_or_default()))).collect() };
        let add = |openers: &mut Self, group: &str, preference: i32| {
            for (name, programs) in entries(group) {
                let Some(kind) = Some(name.clone()).filter(|n| n.starts_with(SCHEME)).or_else(|| openers.kind(&name, types)) else { continue };
                for (n, program) in programs.iter().filter_map(|p| openers.find(p)).collect::<Vec<_>>().into_iter().enumerate() {
                    openers.kinds.entry(kind.clone()).or_default().add(Offer { program, preference: preference - n as i32, level: 0 });
                }
            }
        };
        // Those of single desktops only have the first choice for a kind.
        if file.file_name().is_some_and(|n| n == "mimeapps.list") {
            for more in ["", "KDE Service "] {
                add(self, &format!("Added {more}Associations"), preference);
                for (name, programs) in entries(&format!("Removed {more}Associations")) {
                    let gone: Vec<_> = programs.iter().filter_map(|p| self.find(p)).collect();
                    let offers = self.kinds.entry(name).or_default();
                    offers.all.retain(|o| !gone.contains(&o.program));
                    offers.gone.extend(gone);
                }
            }
        }
        add(self, "Default Applications", preference + 25);
    }

    /// By its id, its path, or the name of its file
    pub fn find(&self, id: &str) -> Option<usize> {
        let place = |fits: &dyn Fn(&Program) -> bool| self.all.iter().position(fits);
        place(&|p| p.id == id).or_else(|| place(&|p| p.file.as_os_str() == id)).or_else(|| {
            let name = id.rsplit('/').next().unwrap_or_default();
            // They had another ending once.
            self.named([ENDING, ".kdelnk"].iter().find_map(|e| name.strip_suffix(e)).unwrap_or(name))
        })
    }

    /// By the name of its file without the ending. One that isn't in a folder of its own is better.
    pub fn named(&self, name: &str) -> Option<usize> {
        let all = || self.all.iter().enumerate().filter(|(_, p)| p.short() == name);
        all().find(|(_, p)| p.id == format!("{name}{ENDING}")).or_else(|| all().next()).map(|(n, _)| n)
    }

    /// All for this kind, the best one first
    pub fn of(&self, name: &str, types: &Types) -> Vec<&Program> {
        let kind = match self.kind(name, types) {
            Some(kind) => kind,
            None if name.starts_with(SCHEME) => name.into(),
            None => return Vec::new(),
        };
        let mut all = self.offers(&kind, types, &mut HashSet::new());
        let id = |o: &Offer| &self.all[o.program].id;
        all.sort_by(|a, b| (a.level, -a.preference, id(a)).cmp(&(b.level, -b.preference, id(b))));
        all.iter().map(|o| &self.all[o.program]).collect()
    }

    pub fn best(&self, name: &str, types: &Types) -> Option<&Program> { self.of(name, types).into_iter().next() }

    /// With those of more general kinds
    fn offers(&self, kind: &str, types: &Types, seen: &mut HashSet<String>) -> Vec<Offer> {
        let none = Offers::default();
        let own = self.kinds.get(kind).unwrap_or(&none);
        let mut all = Offers { all: own.all.clone(), gone: HashSet::new() };
        if !seen.insert(kind.into()) {
            return all.all;
        }
        let is_link = kind.starts_with(SCHEME) && !self.known.contains(kind);
        let parents = if !is_link { types.parents(kind) } else if self.links.contains(kind) { vec!["application/octet-stream".into()] } else { Vec::new() };
        for offer in parents.iter().flat_map(|p| self.offers(p, types, &mut seen.clone())) {
            if !own.gone.contains(&offer.program) {
                all.add(Offer { level: offer.level + 1, ..offer });
            }
        }
        all.all
    }
}

fn collect(folder: &Path, before: &str, out: &mut Vec<Program>) {
    let mut all: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().collect();
    all.sort_by_key(fs::DirEntry::file_name);
    for entry in all {
        let (file, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            collect(&file, &format!("{before}{name}-"), out);
        } else if name.ends_with(ENDING) && file.is_file() {
            let id = format!("{before}{name}");
            // The user's come before the system's.
            if out.iter().all(|p| p.id != id) {
                out.extend(Program::read(&file, id));
            }
        }
    }
}

/// The lists that say who opens what, the most important one first
fn lists() -> Vec<PathBuf> {
    let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let names: Vec<_> = desktops.split(':').filter(|d| !d.is_empty()).map(|d| format!("{}-mimeapps.list", d.to_lowercase())).chain(["mimeapps.list".into()]).collect();
    let folders = std::iter::once(user_folder()).chain(system_folders()).chain(data_folders().into_iter().map(|f| f.join("applications")));
    let mut all = Vec::new();
    for file in folders.flat_map(|f| names.iter().map(move |n| f.join(n)).collect::<Vec<_>>()).filter_map(|f| f.canonicalize().ok()) {
        if !all.contains(&file) {
            all.push(file);
        }
    }
    all
}

/// Whether a file that says what to start may do so without a question. Those of the menu may, and those that somebody has
/// made executable.
pub fn is_trusted(file: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(real) = file.canonicalize() else { return false };
    let starts = |folder: PathBuf| folder.canonicalize().is_ok_and(|f| real.starts_with(&f) || file.starts_with(&f));
    data_folders().iter().any(|f| starts(f.join("applications")))
        || std::iter::once(user_folder()).chain(system_folders()).any(|f| f.canonicalize().is_ok_and(|f| real.starts_with(f.join("autostart"))))
        || rustix::fs::access(file, rustix::fs::Access::EXEC_OK).is_ok()
        || real.metadata().is_ok_and(|m| m.uid() == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_of_names() {
        assert_eq!(list("a;b\\;c;;d\\e;"), ["a", "b;c", "", "de"]);
        assert_eq!(list("a"), ["a"]);
        assert!(list("").is_empty() && list(";") == [""]);
        assert_eq!((short("/a/org.kde.kate.desktop"), short("x")), ("org.kde.kate".into(), "x".into()));
    }
}
