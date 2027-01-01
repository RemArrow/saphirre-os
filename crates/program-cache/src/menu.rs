// SPDX-FileCopyrightText: 2000-2008 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! The menu as freedesktop.org describes it: files that take in other files, and say which programs are in which menu.
use crate::cache::Builder;
use crate::places::{self, Places, all, entries, has_kinds, real};
use crate::table::Table;
use crate::xml::{End, Node, TOP, Tree, What};
use saphirre_kde::mime::names_in;
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::path::Path;
use std::rc::Rc;
use std::{env, fs};

/// If the system has no menu, everything is in one.
const USUAL: &[u8] = include_bytes!("usual.menu");
/// A few files that take in each other can become very many.
const MOST_FILES: usize = 500;
/// So many menus are enough, and so many are enough for folders that are menus themselves.
const MOST_MENUS: usize = 8000;
const MOST_OLD: usize = 4000;
/// So many parts in the name of a place for a menu
const DEEPEST: usize = 200;
/// Every menu inside gets the layout of the one around it. A small file could make one of gigabytes that way. After so many
/// bytes, the rest of the menus have the usual one.
const MOST_LAYOUT: usize = 8 << 20;
/// No path of a menu is longer, and that also says how deep they go.
pub const LONGEST: usize = 4096;
/// No menu file has so many bytes.
const MOST_BYTES: u64 = 8 << 20;

type Programs = Table<usize>;

/// A menu while it is put together
pub struct Menu {
    pub name: String,
    pub file: String,
    pub menus: Vec<usize>,
    pub programs: Programs,
    without: Programs,
    usual_layout: Option<Node>,
    own_layout: Option<Node>,
    pub is_deleted: bool,
    pub layout: Rc<[String]>,
    /// Which programs its folders have
    apps: Option<usize>,
}

impl Menu {
    fn new(name: &str) -> Self { Self { name: name.into(), file: String::new(), menus: Vec::new(), programs: Table::default(), without: Table::default(), usual_layout: None, own_layout: None, is_deleted: false, layout: Rc::default(), apps: None } }
}

/// KDE's has room for so many programs from the start, and the order of its tables comes from that.
const PROGRAMS: usize = 997;

struct Apps {
    all: Programs,
    kinds: HashMap<String, Vec<usize>>,
}

/// The file that is being read
#[derive(Clone, Default, PartialEq)]
struct Source {
    /// Its folder, below that for menus
    base: String,
    path: String,
}

pub struct Menus<'a> {
    places: &'a Places,
    pub out: &'a mut Builder,
    tree: Tree,
    source: Source,
    /// All files that were taken in, each with the one that wanted it
    files: Vec<(Source, Option<usize>)>,
    /// From which of them an element comes that takes in others
    from: HashMap<Node, usize>,
    merged: Vec<String>,
    folders: Vec<String>,
    /// Where files say what menus are called. The last one comes first.
    names: Vec<String>,
    pub all: Vec<Menu>,
    apps: Vec<Apps>,
    /// Which of these count now, the closest first
    open: Vec<usize>,
    app: Option<usize>,
    now: Option<usize>,
    used: HashSet<String>,
    /// By the menu that names the folder. KDE's only goes by the folder. If a menu inside names the same one, KDE's puts a menu
    /// into this one that it has deleted already, and crashes or never ends.
    old: HashMap<(usize, String), usize>,
    /// When there were too many
    skipped: HashSet<Node>,
    /// The program that somebody wants to know about
    track: Option<&'a str>,
    /// What to say about it
    told: String,
    /// Whether there is something that only KDE's program can read
    pub is_foreign: bool,
    /// Whether KDE's would never end with this
    is_endless: bool,
}

fn add_all(to: &mut Programs, new: &Programs, ids: &[String]) { new.values().for_each(|n| to.insert(&ids[*n], *n)); }

fn take_all(from: &mut Programs, gone: &Programs, ids: &[String]) { gone.values().for_each(|n| from.remove(&ids[*n])); }

fn keep_only(from: &mut Programs, these: &Programs, ids: &[String]) { from.clone().values().filter(|n| !these.has(&ids[**n])).for_each(|n| from.remove(&ids[*n])); }

fn slash(folder: &str) -> String { if folder.ends_with('/') { folder.into() } else { format!("{folder}/") } }

fn is_relative(path: &str) -> bool { !path.starts_with('/') }

/// As Qt writes a path below a folder: also without `..` where something is before that
fn short_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/').filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." && parts.last().is_some_and(|p| *p != "..") {
            parts.pop();
        } else {
            parts.push(part);
        }
    }
    if parts.is_empty() && !path.is_empty() { ".".into() } else { parts.join("/") }
}

impl<'a> Menus<'a> {
    /// The menu `applications.menu`, and which folders matter for it
    pub fn read(places: &'a Places, out: &'a mut Builder, track: Option<&'a str>) -> (Self, usize) {
        let mut menus = Self {
            places,
            out,
            tree: Tree::default(),
            source: Source::default(),
            files: Vec::new(),
            from: HashMap::new(),
            merged: Vec::new(),
            folders: all(&places.settings, "menus", true),
            names: Vec::new(),
            all: Vec::new(),
            apps: Vec::new(),
            open: Vec::new(),
            app: None,
            now: None,
            used: HashSet::new(),
            old: HashMap::new(),
            skipped: HashSet::new(),
            track,
            told: String::new(),
            is_foreign: !has_kinds(places),
            is_endless: false,
        };
        let before = std::mem::take(&mut menus.source);
        menus.enter("applications.menu", "");
        menus.merged = vec!["applications-merged/".into()];
        let top = menus.load(None);
        menus.source = before;
        let root = menus.tree.elements(top).next().unwrap_or(TOP);
        menus.merge(root);
        for pass in 0..3 {
            menus.go(root, pass);
            // First the programs of all menus are known, then those that nobody wants.
            if pass < 2 {
                menus.sort(pass == 1);
            }
        }
        let first = menus.all.iter().position(|_| true).unwrap_or_default();
        menus.arrange(first, &simple(), &mut 0, 0);
        menus.is_foreign &= !menus.is_endless;
        if !menus.is_foreign {
            _ = io::stdout().write_all(menus.told.as_bytes());
        }
        (menus, first)
    }

    /// Without those inside others
    pub fn folders(&mut self) -> Vec<String> {
        let mut all: Vec<_> = std::mem::take(&mut self.folders);
        all.sort_by_cached_key(|f| f.encode_utf16().collect::<Vec<_>>());
        let mut out: Vec<String> = Vec::new();
        for folder in all {
            if out.last().is_none_or(|f| !folder.starts_with(&**f)) {
                out.push(folder);
            }
        }
        out
    }

    // Files

    fn locate(&self, name: &str) -> Option<String> { all(&self.places.settings, &format!("menus/{name}"), false).into_iter().next() }

    fn locate_menu(&self, name: &str) -> Option<String> {
        if !is_relative(name) {
            return Some(name.to_owned()).filter(|n| Path::new(n).exists());
        }
        let prefix = env::var_os("XDG_MENU_PREFIX").map(|p| places::text(&p)).unwrap_or_default();
        let special = || {
            let (folder, name) = name.rsplit_once('/').unwrap_or((".", name));
            let name = if name.starts_with(&prefix) { name.to_owned() } else { format!("{prefix}{name}") };
            self.locate(&short_path(&format!("{}{folder}/{name}", self.source.base)))
        };
        Some(()).filter(|()| !prefix.is_empty()).and_then(|()| special()).or_else(|| self.locate(&short_path(&format!("{}{name}", self.source.base))))
    }

    /// The next file. If it isn't there, the usual one is meant.
    fn enter(&mut self, name: &str, base: &str) {
        if !base.is_empty() {
            self.source.base = if is_relative(base) { base.into() } else { self.below_settings(base) };
        }
        let whole = if is_relative(name) {
            format!("{}{name}", self.source.base)
        } else {
            self.folders.extend(name.rfind('/').map(|n| name[..=n].to_owned()));
            name.to_owned()
        };
        let Some(path) = self.locate_menu(name) else {
            self.source.path = String::new();
            return;
        };
        self.source = Source { base: whole.rfind('/').filter(|n| *n > 0).map(|n| whole[..=n].to_owned()).unwrap_or_default(), path };
    }

    fn below_settings(&self, folder: &str) -> String {
        let path = real(folder).unwrap_or_default();
        all(&self.places.settings, "menus", true).iter().find_map(|b| Some(path.strip_prefix(&**b)?.get(1..).unwrap_or_default().to_owned())).unwrap_or_else(|| folder.into())
    }

    /// The same file of somebody less important
    fn parent(&self, path: &str, base: &str) -> Option<String> {
        let name = path.rsplit('/').next().unwrap_or_default();
        let found = all(&self.places.settings, &format!("menus/{}", short_path(&format!("{base}{name}"))), false);
        found.into_iter().skip_while(|f| f != path).nth(1)
    }

    fn load(&mut self, by: Option<usize>) -> Node {
        let source = Source { base: short_path(&self.source.base), path: self.source.path.clone() };
        let path = &source.path;
        let bytes = if std::iter::successors(by, |n| self.files[*n].1).any(|n| self.files[n].0 == source) {
            // KDE's goes on with that until the memory is full, or the name of the folder is too long. So nothing is left to it.
            self.is_endless = true;
            eprintln!("{} takes in itself.", if path.is_empty() { "The usual menu" } else { path });
            Vec::new()
        } else if path.is_empty() {
            USUAL.to_vec()
        } else if self.files.len() >= MOST_FILES || fs::metadata(path).is_ok_and(|m| !m.is_file() || m.len() > MOST_BYTES) {
            eprintln!("{path} is too much for a menu.");
            Vec::new()
        } else {
            fs::read(path).unwrap_or_else(|e| {
                eprintln!("{path}: {e}");
                Vec::new()
            })
        };
        let (top, end) = self.tree.read(&bytes);
        for node in self.tree.below(top) {
            if ["MergeFile", "MergeDir", "DefaultMergeDirs"].contains(&self.tree.name(node)) {
                self.from.insert(node, self.files.len());
            }
        }
        self.files.push((source, by));
        self.is_foreign |= end == End::Foreign;
        if end != End::Good {
            if !bytes.is_empty() {
                eprintln!("{} has a mistake in it.", self.source.path);
            }
            return top;
        }
        for node in self.tree.below(top) {
            let name = self.tree.name(node);
            let (is_file, is_folder) = (name == "MergeFile", ["MergeDir", "DirectoryDir", "AppDir", "LegacyDir"].contains(&name));
            if is_file || is_folder {
                self.tree.set(node, "__BaseDir", &self.source.base);
            }
            if is_file {
                self.tree.set(node, "__BasePath", &self.source.path);
            }
        }
        top
    }

    /// Everything in a file comes after this place, but not its name.
    fn insert(&mut self, up: Node, place: Node) {
        let top = self.load(self.from.get(&place).copied());
        let Some(root) = self.tree.elements(top).next() else { return };
        let mut last = place;
        for node in self.tree.elements(root).collect::<Vec<_>>() {
            if self.tree.name(node) != "Name" {
                self.tree.insert_after(up, node, last);
                last = node;
            }
        }
    }

    // Putting the files together

    /// The last one of the same counts.
    fn fold(&mut self, up: Node, node: Node, known: &mut HashMap<String, Node>, name: String) {
        // An empty name stands for what is in the element.
        let name = if name.is_empty() { self.tree.text(node) } else { name };
        if let Some(old) = known.insert(name, node) {
            self.tree.remove(up, old);
        }
    }

    fn replace(&mut self, up: Node, node: Node, texts: &[String], name: &str) -> Option<Node> {
        for text in texts {
            let (new, inside) = (self.tree.make(What::Element(name.into(), Vec::new())), self.tree.make(What::Text(text.clone())));
            self.tree.add(new, inside);
            self.tree.insert_after(up, new, node);
            self.from.get(&node).copied().map(|from| self.from.insert(new, from));
        }
        let next = self.tree.after(node);
        self.tree.remove(up, node);
        next
    }

    /// Gives back the name of the menu.
    fn merge(&mut self, up: Node) -> String {
        let (mut menus, mut names, mut apps, mut folders, mut old) = (HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
        let (mut usual_layout, mut layout, mut own_name) = (None, None, String::new());
        let mut next = self.tree.first(up);
        while let Some(node) = next {
            next = self.tree.after(node);
            match self.tree.name(node).to_owned().as_str() {
                "DefaultAppDirs" => {
                    let all: Vec<_> = self.places.data.iter().map(|f| format!("{f}/applications")).collect();
                    next = self.replace(up, node, &all, "AppDir");
                }
                "DefaultDirectoryDirs" => next = self.replace(up, node, &all(&self.places.data, "desktop-directories", true), "DirectoryDir"),
                "DefaultMergeDirs" => next = self.replace(up, node, &self.merged.clone(), "MergeDir"),
                "AppDir" => self.fold(up, node, &mut apps, String::new()),
                "DirectoryDir" => self.fold(up, node, &mut folders, String::new()),
                "LegacyDir" => self.fold(up, node, &mut old, String::new()),
                "Directory" => self.fold(up, node, &mut names, String::new()),
                "Move" => {
                    let from = self.tree.elements(node).find(|n| self.tree.name(*n) == "Old").map(|n| self.tree.text(n)).unwrap_or_default();
                    self.fold(up, node, &mut apps, from);
                }
                "Menu" => {
                    let name = self.merge(node);
                    if let Some(older) = menus.get(&name).copied() {
                        let first = self.tree.first(node);
                        for n in self.tree.all(older).collect::<Vec<_>>() {
                            self.tree.insert_before(node, n, first);
                        }
                        self.tree.remove(up, older);
                    }
                    menus.insert(name, node);
                }
                "MergeFile" => {
                    let before = self.source.clone();
                    let (base, path) = (self.tree.attribute(node, "__BaseDir").to_owned(), self.tree.attribute(node, "__BasePath").to_owned());
                    if self.tree.attribute(node, "type") == "parent" {
                        if let Some(parent) = self.parent(&path, &base) {
                            self.source = Source { base, path: parent };
                            self.insert(up, node);
                        }
                    } else {
                        self.enter(&self.tree.text(node), &base);
                        self.insert(up, node);
                    }
                    self.source = before;
                    next = self.tree.after(node);
                    self.tree.remove(up, node);
                }
                "MergeDir" => {
                    let folder = self.folder(node, true);
                    let found = all(&self.places.settings, &format!("menus/{folder}"), true);
                    self.folders.extend(found.iter().cloned());
                    let mut files: Vec<String> = Vec::new();
                    for there in &found {
                        let is_menu = |f: &Path| f.to_string_lossy().to_lowercase().ends_with(".menu") && (f.is_file() || f.is_dir());
                        for name in names_in(Path::new(there), false, is_menu) {
                            let file = if is_relative(&folder) { format!("{folder}{name}") } else { format!("{there}{name}") };
                            if !files.contains(&file) {
                                files.push(file);
                            }
                        }
                    }
                    for file in files {
                        let before = self.source.clone();
                        self.enter(&file, "");
                        self.insert(up, node);
                        self.source = before;
                    }
                    next = self.tree.after(node);
                    self.tree.remove(up, node);
                }
                "Name" => own_name = self.tree.text(node),
                "DefaultLayout" => {
                    if let Some(old) = usual_layout.replace(node) {
                        self.tree.remove(up, old);
                    }
                }
                "Layout" => {
                    if let Some(old) = layout.replace(node) {
                        self.tree.remove(up, old);
                    }
                }
                _ => {}
            }
        }
        own_name
    }

    /// The folder that an element names, with a slash at the end
    fn folder(&self, node: Node, stays_relative: bool) -> String {
        let text = self.tree.text(node);
        let mut folder = if is_relative(&text) { format!("{}{text}", self.tree.attribute(node, "__BaseDir")) } else { text };
        let is_open = is_relative(&folder) && stays_relative;
        if is_relative(&folder) && !stays_relative {
            folder = all(&self.places.settings, &format!("menus/{folder}"), true).into_iter().next().unwrap_or_default();
        }
        if !is_open {
            // Nothing stands for the folder that the program runs in.
            folder = real(if folder.is_empty() { "." } else { &folder }).unwrap_or(folder);
        }
        slash(&folder)
    }

    // Menus in menus

    fn find(&self, up: usize, name: &str) -> Option<usize> { self.all[up].menus.iter().copied().find(|m| self.all[*m].name == name) }

    fn make(&mut self, name: &str) -> usize {
        self.all.push(Menu::new(name));
        self.all.len() - 1
    }

    fn take(&mut self, mut up: usize, name: &str) -> Option<usize> {
        let mut rest = name;
        loop {
            match rest.find('/') {
                Some(n) if n > 0 => {
                    up = self.find(up, &rest[..n])?;
                    rest = &rest[n + 1..];
                }
                // KDE's looks for a menu whose name has the slash in it, and then goes into it without a name.
                Some(_) => {
                    up = self.find(up, rest)?;
                    rest = &rest[1..];
                }
                None => {
                    let menu = self.find(up, rest)?;
                    self.all[up].menus.retain(|m| *m != menu);
                    return Some(menu);
                }
            }
        }
    }

    fn put(&mut self, mut up: usize, name: &str, new: usize, mut first_wins: bool) {
        let mut rest = name;
        while let Some((first, more)) = rest.split_once('/') {
            up = self.find(up, first).unwrap_or_else(|| {
                let menu = self.make(first);
                self.all[up].menus.push(menu);
                first_wins = false;
                menu
            });
            rest = more;
        }
        if let Some(menu) = self.find(up, rest) {
            self.join(menu, new, first_wins);
        } else {
            self.all[new].name = rest.into();
            self.all[up].menus.push(new);
        }
    }

    fn join(&mut self, one: usize, two: usize, first_wins: bool) {
        if one == two {
            return;
        }
        let new = std::mem::replace(&mut self.all[two], Menu::new(""));
        let (mut programs, mut without) = (new.programs, new.without);
        let ids = &self.out.ids;
        let old = &mut self.all[one];
        self.track.iter().for_each(|id| {
            say(&mut self.told, id, old, &programs, &format!("Before MenuMerge w. {} (incl)", new.name));
            say(&mut self.told, id, old, &without, &format!("Before MenuMerge w. {} (excl)", new.name));
        });
        if first_wins {
            take_all(&mut programs, &old.without, ids);
            add_all(&mut old.programs, &programs, ids);
            take_all(&mut without, &old.programs, ids);
            add_all(&mut old.without, &without, ids);
        } else {
            take_all(&mut old.programs, &without, ids);
            add_all(&mut old.programs, &programs, ids);
            add_all(&mut old.without, &without, ids);
            old.is_deleted = new.is_deleted;
        }
        for menu in new.menus {
            let name = self.all[menu].name.clone();
            self.put(one, &name, menu, first_wins);
        }
        let old = &mut self.all[one];
        if old.file.is_empty() || !first_wins && !new.file.is_empty() {
            old.file = new.file;
        }
        let pick = |old: Option<Node>, new: Option<Node>| if first_wins { old.or(new) } else { new.or(old) };
        old.usual_layout = pick(old.usual_layout, new.usual_layout);
        old.own_layout = pick(old.own_layout, new.own_layout);
        self.track.iter().for_each(|id| {
            say(&mut self.told, id, old, &programs, &format!("After MenuMerge w. {} (incl)", new.name));
            say(&mut self.told, id, old, &without, &format!("After MenuMerge w. {} (excl)", new.name));
        });
    }

    // Programs

    fn add_program(&mut self, id: &str, path: &str) -> Option<usize> {
        let service = self.out.service(path, id)?;
        if let Some(apps) = self.app {
            self.apps[apps].all.insert(id, service);
        }
        Some(service)
    }

    fn load_folder(&mut self, folder: &str, before: &str) {
        for (path, name, is_folder, is_link) in entries(folder) {
            if is_folder && !is_link {
                self.load_folder(&path, &format!("{before}{name}-"));
            } else if !is_folder && name.ends_with(".desktop") {
                self.add_program(&format!("{before}{name}"), &path);
            }
        }
    }

    /// Folders from before there were such menus. They are menus themselves.
    fn load_old(&mut self, folder: &str, before: &str) {
        let mut found = Table::default();
        for (path, name, is_folder, _) in entries(folder) {
            let Some(now) = self.now else { return };
            if is_folder {
                // The system follows 40 links that lead back up. Two of them in one folder double the menus with each step.
                if self.all.len() < MOST_OLD {
                    let menu = self.make(&name);
                    self.all[menu].file = format!("{path}/.directory");
                    self.all[now].menus.push(menu);
                    self.now = Some(menu);
                    self.load_old(&path, before);
                    self.now = Some(now);
                }
            } else if name.ends_with(".desktop") {
                let id = format!("{before}{name}");
                if let Some(service) = self.add_program(&id, &path) {
                    found.insert(&id, service);
                    if self.out.services[service].categories.is_empty() {
                        self.all[now].programs.insert(&id, service);
                    }
                }
            }
        }
        self.use_all(&found);
    }

    fn use_all(&mut self, these: &Programs) { self.used.extend(these.values().map(|n| self.out.ids[*n].clone())); }

    fn sort(&mut self, only_unused: bool) {
        for apps in &mut self.apps {
            if only_unused {
                apps.all.retain(|n| !self.used.contains(&self.out.ids[*n]));
            }
            apps.kinds.clear();
            for n in apps.all.values() {
                self.out.services[*n].categories.iter().for_each(|c| apps.kinds.entry(c.clone()).or_default().push(*n));
            }
        }
    }

    fn everything(&self, to: &mut Programs) { self.open.iter().flat_map(|a| self.apps[*a].all.values()).for_each(|n| to.insert(&self.out.ids[*n], *n)); }

    /// Which programs fit
    fn fitting(&self, node: Node, to: &mut Programs) {
        let ids = &self.out.ids;
        let of = |node: Node| {
            let mut found = Table::default();
            self.fitting(node, &mut found);
            found
        };
        let mut inside = self.tree.elements(node);
        match self.tree.name(node) {
            "And" => {
                inside.next().iter().for_each(|n| self.fitting(*n, to));
                for n in inside {
                    if self.tree.name(n) == "Not" {
                        self.tree.elements(n).for_each(|n| take_all(to, &of(n), ids));
                    } else {
                        keep_only(to, &of(n), ids);
                    }
                }
            }
            "Or" => {
                inside.next().iter().for_each(|n| self.fitting(*n, to));
                inside.for_each(|n| add_all(to, &of(n), ids));
            }
            "Not" => {
                self.everything(to);
                inside.for_each(|n| take_all(to, &of(n), ids));
            }
            "All" => self.everything(to),
            "Category" => {
                let name = self.tree.text(node);
                self.open.iter().filter_map(|a| self.apps[*a].kinds.get(&name)).flatten().for_each(|n| to.insert(&ids[*n], *n));
            }
            "Filename" => {
                let name = self.tree.text(node);
                if let Some(n) = self.open.iter().find_map(|a| self.apps[*a].all.get(&name)) {
                    to.insert(&name, *n);
                }
            }
            _ => {}
        }
    }

    // The three times through all menus

    fn make_apps(&mut self, menu: usize) {
        if self.app.is_none() {
            self.apps.push(Apps { all: Table::with_room(PROGRAMS), kinds: HashMap::new() });
            let apps = self.apps.len() - 1;
            self.app = Some(apps);
            self.open.insert(0, apps);
            self.all[menu].apps = self.app;
        }
    }

    /// First all programs, then the menus with what they want, and at last those for what is left over
    fn go(&mut self, node: Node, pass: usize) {
        if pass == 0 && self.all.len() >= MOST_MENUS {
            self.skipped.insert(node);
        }
        if self.skipped.contains(&node) {
            return;
        }
        let up = self.now;
        let known = self.names.len();
        let (mut name, mut file, mut is_rest, mut is_deleted, mut usual_layout, mut own_layout) = (String::new(), String::new(), false, false, None, None);
        let inside: Vec<Node> = self.tree.elements(node).collect();
        for n in &inside {
            match self.tree.name(*n) {
                "Name" => name = self.tree.text(*n),
                "Directory" => file = self.tree.text(*n),
                "DirectoryDir" => self.names.push(self.folder(*n, false)),
                "OnlyUnallocated" => is_rest = true,
                "NotOnlyUnallocated" => is_rest = false,
                "Deleted" => is_deleted = true,
                "NotDeleted" => is_deleted = false,
                "DefaultLayout" => usual_layout = Some(*n),
                "Layout" => own_layout = Some(*n),
                _ => {}
            }
        }
        let found = up.map_or_else(|| (pass > 0).then_some(0), |u| self.find(u, &name));
        let now = match (found, up) {
            (Some(menu), _) => menu,
            (None, Some(up)) if pass > 0 => up,
            (None, up) => {
                let menu = self.make(&name);
                up.iter().for_each(|u| self.all[*u].menus.push(menu));
                menu
            }
        };
        self.now = Some(now);
        if pass == 0 {
            let file = if is_relative(&file) { self.names.iter().rev().map(|f| format!("{f}{file}")).find(|f| !file.is_empty() && Path::new(f).exists()) } else { Some(file).filter(|f| Path::new(f).exists()) };
            let menu = &mut self.all[now];
            menu.file = file.unwrap_or_else(|| std::mem::take(&mut menu.file));
            (menu.is_deleted, menu.usual_layout, menu.own_layout) = (is_deleted, usual_layout, own_layout);
            for n in &inside {
                let is_old = self.tree.name(*n) == "LegacyDir";
                if !is_old && self.tree.name(*n) != "AppDir" {
                    continue;
                }
                self.make_apps(now);
                let folder = self.folder(*n, false);
                self.folders.push(folder.clone());
                if is_old {
                    let menu = self.make("");
                    self.now = Some(menu);
                    let prefix = self.tree.attribute(*n, "prefix").to_owned();
                    self.load_old(&folder, &prefix);
                    self.old.insert((now, folder), menu);
                    self.now = Some(now);
                } else {
                    self.load_folder(&folder, "");
                }
            }
        }
        self.app = self.all[now].apps;
        if let Some(apps) = self.app.filter(|a| self.open.first() != Some(a)) {
            self.open.insert(0, apps);
        }
        if pass == if is_rest { 2 } else { 1 } {
            self.fill(now, &inside);
        }
        for n in &inside {
            if self.tree.name(*n) == "Menu" {
                self.go(*n, pass);
            } else if pass == 0 && self.tree.name(*n) == "LegacyDir" {
                let folder = self.folder(*n, false);
                if let Some(menu) = self.old.remove(&(now, folder)) {
                    self.join(now, menu, false);
                }
            }
        }
        if pass == 2 {
            for n in &inside {
                if self.tree.name(*n) != "Move" {
                    continue;
                }
                let text = |name: &str| self.tree.elements(*n).filter(|n| self.tree.name(*n) == name).last().map(|n| self.tree.text(n)).filter(|t| !t.is_empty());
                let (from, to) = (text("Old"), text("New"));
                if let (Some(from), Some(to)) = (from, to.filter(|t| t.matches('/').count() < DEEPEST && self.all.len() < MOST_MENUS)) && let Some(menu) = self.take(now, &from) {
                    self.put(now, &to, menu, true);
                }
            }
        }
        self.app = self.all[now].apps;
        if let Some(apps) = self.app.filter(|a| self.open.first() == Some(a)) {
            self.open.retain(|a| *a != apps);
            self.app = None;
        }
        self.names.truncate(known);
        self.now = up;
    }

    fn fill(&mut self, now: usize, inside: &[Node]) {
        for n in inside {
            let adds = self.tree.name(*n) == "Include";
            if !adds && self.tree.name(*n) != "Exclude" {
                continue;
            }
            for condition in self.tree.all(*n).collect::<Vec<_>>() {
                let mut found = Table::default();
                self.fitting(condition, &mut found);
                let (ids, menu, name) = (&self.out.ids, &mut self.all[now], if adds { "<Include>" } else { "<Exclude>" });
                self.track.iter().for_each(|id| say(&mut self.told, id, menu, &found, &format!("Before {name}")));
                let (more, less) = if adds { (&mut menu.programs, &mut menu.without) } else { (&mut menu.without, &mut menu.programs) };
                if adds {
                    add_all(more, &found, ids);
                    take_all(less, &found, ids);
                } else {
                    take_all(less, &found, ids);
                    add_all(more, &found, ids);
                }
                self.track.iter().for_each(|id| say(&mut self.told, id, menu, &found, &format!("After {name}")));
                if adds {
                    self.use_all(&found);
                }
            }
        }
    }

    // In which order things are shown

    fn arrange(&mut self, menu: usize, usual: &Rc<[String]>, bytes: &mut usize, depth: usize) {
        let usual = self.all[menu].usual_layout.map_or_else(|| usual.clone(), |n| self.layout(n));
        let own = self.all[menu].own_layout.map(|n| self.layout(n)).filter(|l| !l.is_empty()).unwrap_or_else(|| usual.clone());
        *bytes += own.iter().map(|part| part.len() + 8).sum::<usize>();
        self.all[menu].layout = if *bytes > MOST_LAYOUT { simple() } else { own };
        for n in self.all[menu].menus.clone().into_iter().filter(|_| depth < LONGEST) {
            self.arrange(n, &usual, bytes, depth + 1);
        }
    }

    fn layout(&self, node: Node) -> Rc<[String]> {
        let mut all = Vec::new();
        if self.tree.name(node) == "DefaultLayout" {
            all.extend(self.options(node));
        }
        let mut has_rest = false;
        for n in self.tree.elements(node) {
            match self.tree.name(n) {
                "Separator" => all.push(":S".into()),
                "Filename" => all.push(self.tree.text(n)),
                "Menuname" => {
                    all.push(format!("/{}", self.tree.text(n)));
                    all.extend(self.options(n));
                }
                "Merge" => {
                    has_rest = true;
                    let kinds = [("files", ":F"), ("menus", ":M"), ("all", ":A")];
                    all.extend(kinds.iter().find(|(k, _)| *k == self.tree.attribute(n, "type")).map(|(_, s)| (*s).into()));
                }
                _ => {}
            }
        }
        if !has_rest {
            all.extend([":M".into(), ":F".into()]);
        }
        all.into()
    }

    fn options(&self, node: Node) -> Option<String> {
        let mut out = String::new();
        let yes_or_no = |key: &str, yes: &'static str, no: &'static str| match self.tree.attribute(node, key) { "true" => yes, "false" => no, _ => "" };
        out += yes_or_no("show_empty", "ME ", "NME ");
        out += yes_or_no("inline", "I ", "NI ");
        if let Some(n) = whole_number(self.tree.attribute(node, "inline_limit")) {
            out += &format!("IL[{n}] ");
        }
        out += yes_or_no("inline_header", "IH ", "NIH ");
        out += yes_or_no("inline_alias", "IA", "");
        (!out.is_empty()).then(|| format!(":O{out}"))
    }
}

/// The layout if nothing says another one: first the menus, then the programs
fn simple() -> Rc<[String]> { [":M".into(), ":F".into()].into() }

/// As Qt reads a number: with spaces around it and a sign
fn whole_number(text: &str) -> Option<i32> { text.trim().parse().ok() }

/// Tells whether a menu has a program, for whoever looks for a mistake in a menu file.
fn say(told: &mut String, id: &str, menu: &Menu, these: &Programs, when: &str) {
    if these.has(id) {
        *told += &format!("{}: {when} INCL {} EXCL {}\n", menu.name, u8::from(menu.programs.has(id)), u8::from(menu.without.has(id)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        for (path, wanted) in [("a/./b//c", "a/b/c"), ("a/../b", "b"), ("../a", "../a"), ("./a.menu", "a.menu"), ("a/..", "."), ("", "")] {
            assert_eq!(short_path(path), wanted, "{path}");
        }
        assert_eq!((whole_number(" 7 "), whole_number("+3"), whole_number("x"), whole_number("")), (Some(7), Some(3), None, None));
    }
}
