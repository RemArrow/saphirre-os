// SPDX-FileCopyrightText: 1999-2002 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2002-2020 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! Everything that is in the file: kinds of files, menus, programs, and when each of their files was changed.
use crate::dict::Dict;
use crate::menu::{LONGEST, Menu, Menus};
use crate::out::Out;
use crate::places::{self, Places, all, entries, real};
use crate::service::{Group, Item, Rules, Service};
use crate::table::Table;
use saphirre_kde::config::Config;
use saphirre_kde::mime::Types;
use saphirre_kde::openers::{SCHEME, list};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, Write};
use std::path::Path;
use std::{env, fs};

/// Of this kind of file. The programs refuse older ones.
pub const VERSION: i32 = 308;
/// The numbers of the parts, in their order
const PARTS: [i32; 4] = [6, 3, 1, 100];
const KIND: i32 = 6;

struct Kind {
    /// Below the folder for kinds. A kind that only a program names has none, and KDE's writes its name here.
    file: String,
    name: String,
    /// Where its programs are, counted from the first one of all
    offers: i32,
}

#[derive(Clone)]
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

/// Things with a name, and where they are in the file
#[derive(Default)]
struct Part {
    known: Table<usize>,
    dict: Dict,
    places: Vec<i32>,
}

impl Part {
    /// The last one with a name counts.
    fn add(&mut self, name: &str, number: usize) {
        if self.known.has(name) {
            self.known.remove(name);
            self.dict.remove(name);
        }
        self.known.insert(name, number);
        self.dict.add(name, number);
    }

    /// Leaves room for `more` numbers after the three at the beginning, and gives back where that is.
    fn save(&mut self, out: &mut Out, more: usize, count: usize, mut save: impl FnMut(&mut Out, usize)) -> usize {
        let head = out.0.len();
        (0..3 + more).for_each(|_| out.count(0));
        let first = out.place();
        self.places = vec![0; count];
        for n in self.known.values() {
            self.places[*n] = out.place();
            save(out, *n);
        }
        let end = out.place();
        out.count(self.known.len());
        self.known.values().for_each(|n| out.number(self.places[*n]));
        let names = out.place();
        self.dict.save(out, &self.places);
        out.numbers_at(head, &[names, first, end]);
        head
    }
}

pub struct Builder {
    rules: Rules,
    pub services: Vec<Service>,
    /// What they are called in the menu
    pub ids: Vec<String>,
    programs: Part,
    kinds: Vec<Kind>,
    known_kinds: Part,
    groups: Vec<Group>,
    menus: Part,
    /// For the menu that belongs to a name
    bases: Dict,
    times: Table<u32>,
}

/// The kinds that the system knows
struct Known {
    types: Types,
    names: HashSet<String>,
}

impl Known {
    /// Its proper name, or nothing if there is no such kind
    fn name(&self, name: &str) -> &str { self.names.get(self.types.name(name)).map_or("", |n| n) }

    fn parents(&self, name: &str) -> Vec<String> {
        // For KDE's, what nobody knows is some kind of file as well.
        if self.name(name).is_empty() { vec!["application/octet-stream".into()] } else { self.types.parents(name) }.iter().map(|p| self.name(p).to_owned()).collect()
    }
}

/// All below a folder, also behind links. A folder that is there twice counts once.
fn below(folder: &str, before: &str, seen: &mut HashSet<String>, all: &mut Table<()>) {
    if !real(folder).is_some_and(|f| seen.insert(f)) {
        return;
    }
    // KDE's has these in its table as well.
    [".", ".."].iter().for_each(|n| all.insert(&format!("{before}{n}"), ()));
    for (path, name, is_folder, _) in entries(folder) {
        all.insert(&format!("{before}{name}"), ());
        if is_folder {
            below(&path, &format!("{before}{name}/"), seen, all);
        }
    }
}

/// The sum of all times of a file with this name: another one if somebody puts a new one before it.
fn time_of(places: &Places, folder: &str, name: &str) -> u32 {
    if name.starts_with('/') { places::time(name) } else { all(&places.data, &format!("{folder}/{name}"), false).iter().fold(0, |sum: u32, f| sum.wrapping_add(places::time(f))) }
}

/// The lists that say who opens what, the most important one first
pub fn lists(places: &Places) -> Vec<String> {
    let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let names: Vec<_> = desktops.split(':').filter(|d| !d.is_empty()).map(|d| format!("{}-mimeapps.list", d.to_lowercase())).chain(["mimeapps.list".into()]).collect();
    let mut all = Vec::new();
    for folder in places.settings.iter().cloned().chain(places.data.iter().map(|f| format!("{f}/applications"))) {
        for file in names.iter().filter_map(|n| real(&format!("{folder}/{n}"))) {
            if !all.contains(&file) {
                all.push(file);
            }
        }
    }
    all
}

/// Texts in the order of Qt, and their times
#[derive(Default)]
struct Stamps(BTreeMap<Vec<u16>, (String, i64)>);

impl Stamps {
    fn add(&mut self, name: &str, stamp: impl FnOnce() -> i64) { self.0.entry(name.encode_utf16().collect()).or_insert_with(|| (name.into(), stamp())); }

    fn save(&self, out: &mut Out) {
        out.count(self.0.len());
        self.0.values().for_each(|(name, _)| out.text(name));
        self.0.values().for_each(|(_, stamp)| out.long(*stamp));
    }
}

/// What somebody wants to see instead of a new file
pub struct Wish<'a> {
    pub shows_menu: bool,
    pub track: Option<&'a str>,
}

pub enum Made {
    File(Vec<u8>),
    /// Only the menu was to be shown.
    Nothing,
    /// There is something that only KDE's program can read.
    Foreign,
}

pub fn build(places: &Places, language: &str, now: i64, wish: &Wish) -> Made {
    let mut b = Builder { rules: Rules::new(places), services: Vec::new(), ids: Vec::new(), programs: Part::default(), kinds: Vec::new(), known_kinds: Part::default(), groups: Vec::new(), menus: Part::default(), bases: Dict::default(), times: Table::default() };
    // Before anybody reads what is in there. What changes later is found the next time.
    let (mut folders, mut files) = (Stamps::default(), Stamps::default());
    for name in ["mime", "applications"] {
        for folder in places.data.iter().map(|f| format!("{f}/{name}")) {
            folders.add(&folder, || places::newest(&folder));
        }
    }
    let lists = lists(places);
    lists.iter().for_each(|f| files.add(f, || places::stamp(f).unwrap_or_default()));
    b.find_kinds(places);
    let (mut menus, root) = Menus::read(places, &mut b, wish.track);
    if menus.is_foreign {
        eprintln!("Something in here is left to KDE's program.");
        return Made::Foreign;
    }
    for folder in menus.folders() {
        let folder = folder.strip_suffix('/').unwrap_or(&folder);
        folders.add(folder, || places::newest(folder));
    }
    let all = menus.all;
    b.add_group(places, "/", &all[root].file, false, &all[root].layout);
    b.make_menus(places, &all, root, "", "", wish.shows_menu);
    if wish.shows_menu {
        return Made::Nothing;
    }
    let mut out = Out::default();
    out.number(VERSION);
    PARTS.iter().for_each(|n| {
        out.number(*n);
        out.count(0);
    });
    out.count(0);
    out.text(&places.data.join(":"));
    out.long(now);
    out.text(language);
    out.number(time_of(places, "kservices6", "update_ksycoca").cast_signed());
    folders.save(&mut out);
    files.save(&mut out);
    b.save(&mut out, places, &lists);
    Made::File(out.0)
}

impl Builder {
    fn find_kinds(&mut self, places: &Places) {
        let mut files = Table::default();
        all(&places.data, "mime", true).iter().for_each(|f| below(f, "", &mut HashSet::new(), &mut files));
        for (file, ()) in files.iter() {
            let Some(name) = file.strip_suffix(".xml") else { continue };
            let time = time_of(places, "mime", file);
            if time == 0 {
                continue;
            }
            self.times.insert(&format!("xdgdata-mime|{file}"), time);
            if name.rsplit_once('/').is_some_and(|(folder, _)| folder != "packages") {
                self.add_kind(file, name);
            }
        }
    }

    fn add_kind(&mut self, file: &str, name: &str) {
        let name = name.to_lowercase();
        self.known_kinds.add(&name, self.kinds.len());
        self.kinds.push(Kind { file: file.into(), name, offers: -1 });
    }

    /// A kind of link that no file describes. If it is known already, KDE's puts it at the end.
    fn make_kind(&mut self, name: &str) {
        match self.known_kinds.known.get(name).copied() {
            Some(n) => self.known_kinds.add(&self.kinds[n].name.clone(), n),
            None => self.add_kind(name, name),
        }
    }

    /// Reads the entry of a program, and gives it this name in the menu.
    pub fn service(&mut self, file: &str, id: &str) -> Option<usize> {
        let time = places::time(file);
        if time == 0 {
            return None;
        }
        self.times.insert(&format!("apps|{file}"), time);
        let mut service = match Service::read(file, &self.rules) {
            Ok(service) => service,
            Err(why) => {
                if !why.is_empty() {
                    eprintln!("{why}");
                }
                return None;
            }
        };
        service.id = Some(id.into());
        let number = self.services.len();
        self.programs.add(service.key(), number);
        self.services.push(service);
        self.ids.push(id.into());
        Some(number)
    }

    fn add_group(&mut self, places: &Places, path: &str, file: &str, is_deleted: bool, layout: &[String]) -> usize {
        if let Some(n) = self.menus.known.get(path).copied() {
            eprintln!("There are two menus {path}.");
            self.groups[n].layout = layout.into();
            return n;
        }
        let mut group = Group::read(path, file, &places.data[0]);
        group.layout = layout.into();
        let number = self.groups.len();
        self.menus.add(path, number);
        self.bases.add(group.base.as_deref().unwrap_or_default(), number);
        let is_deleted = is_deleted || group.is_deleted;
        self.groups.push(group);
        if path != "/" && !is_deleted {
            let inner = path.strip_suffix('/').unwrap_or(path);
            let up = inner.rfind('/').filter(|n| *n > 0).map_or("/", |n| &inner[..=n]);
            match self.menus.known.get(up) {
                Some(up) => self.groups[*up].items.push(Item::Group(number)),
                None => eprintln!("The menu {path} is nowhere."),
            }
        }
        number
    }

    fn make_menus(&mut self, places: &Places, all: &[Menu], menu: usize, caption: &str, name: &str, shows: bool) {
        for inner in &all[menu].menus {
            let inner_menu = &all[*inner];
            let path = format!("{name}{}/", inner_menu.name);
            // Each menu has the names of those around it in its path, so a small file could fill the memory.
            if path.len() > LONGEST {
                eprintln!("The name of a menu is too long: {}...", path.chars().take(60).collect::<String>());
                continue;
            }
            let file = if inner_menu.file.is_empty() { format!("{path}.directory") } else { inner_menu.file.clone() };
            let key = format!("apps|{file}");
            let time = self.times.get(&key).copied().unwrap_or_else(|| time_of(places, "applications", &file));
            if time != 0 {
                self.times.insert(&key, time);
            }
            let group = self.add_group(places, &path, &inner_menu.file, inner_menu.is_deleted, &inner_menu.layout);
            if !(shows && self.groups[group].is_hidden()) {
                let caption = format!("{caption}{}/", self.groups[group].caption.as_deref().unwrap_or_default());
                self.make_menus(places, all, *inner, &caption, &path, shows);
            }
        }
        let place = if name.is_empty() { "/" } else { name };
        for n in all[menu].programs.values() {
            let service = &self.services[*n];
            if !shows {
                match self.menus.known.get(place) {
                    Some(group) => self.groups[*group].items.push(Item::Service(*n)),
                    None => eprintln!("There is no menu {place}."),
                }
            } else if !all[menu].is_deleted && !service.is_hidden() {
                // A byte with the number zero in a name is its end there.
                let shown = caption.split('\0').next().filter(|_| !caption.is_empty()).unwrap_or("/");
                _ = writeln!(io::stdout(), "{shown}\t{}\t{}", self.ids[*n], service.file);
            }
        }
    }

    fn save(&mut self, out: &mut Out, places: &Places, lists: &[String]) {
        let mut names = [Dict::default(), Dict::default(), Dict::default()];
        let finder = self.name_all(&mut names);
        let mut strangers = Vec::new();
        let offers = self.offer(&finder, places, lists, &mut strangers);
        let mut heads = Vec::new();

        let kinds = &self.kinds;
        heads.push(self.known_kinds.save(out, 0, kinds.len(), |out, n| {
            out.number(KIND);
            out.text(&kinds[n].file);
            out.text(&kinds[n].name);
            out.number(kinds[n].offers);
        }));
        out.count(0);

        let (groups, services) = (&self.groups, &self.services);
        let mut counts = vec![None; groups.len()];
        heads.push(self.menus.save(out, 1, groups.len(), |out, n| groups[n].save(out, count(n, groups, services, &mut counts), services, groups)));
        let bases = out.place();
        self.bases.save(out, &self.menus.places);
        out.numbers_at(heads[1] + 12, &[bases]);

        heads.push(self.programs.save(out, 4, services.len(), |out, n| services[n].save(out)));
        let mut more = Vec::new();
        for (n, dict) in names.iter().enumerate() {
            if n == 2 {
                more.push(out.place());
                self.save_offers(out, &offers, &strangers);
            }
            more.push(out.place());
            dict.save(out, &self.programs.places);
        }
        out.numbers_at(heads[2] + 12, &more);

        // This part has nothing but its table of times.
        heads.push(Part::default().save(out, 1, 0, |_, _| {}));
        let times = out.place();
        for (name, time) in self.times.iter() {
            out.text(name);
            out.number(time.cast_signed());
        }
        out.maybe(&None);
        out.count(0);
        out.numbers_at(heads[3] + 12, &[times]);
        PARTS.iter().zip(heads).enumerate().for_each(|(n, (part, head))| out.numbers_at(4 + n * 8, &[*part, head as i32]));
    }

    /// The lists by name of the file, by path, and by name in the menu
    fn name_all(&self, [short, path, id]: &mut [Dict; 3]) -> Finder {
        let mut finder = Finder::default();
        for n in self.programs.known.values().copied() {
            let service = &self.services[n];
            let old = finder.short.get(&service.short).copied();
            // `x.desktop` comes before `folder-x.desktop`.
            let is_better = old.is_some_and(|o| self.services[o].key().ends_with(service.key()));
            if is_better {
                short.remove(&service.short);
            }
            if is_better || old.is_none() {
                short.add(&service.short, n);
                finder.short.insert(service.short.clone(), n);
            }
            path.add(&service.file, n);
            finder.path.insert(service.file.clone(), n);
            if !self.ids[n].is_empty() {
                id.add(&self.ids[n], n);
                finder.id.insert(self.ids[n].clone(), n);
            }
        }
        finder
    }

    /// Who opens what: by what the programs say, by the lists, and by more general kinds
    fn offer(&mut self, finder: &Finder, places: &Places, lists: &[String], strangers: &mut Vec<String>) -> Table<Offers> {
        let folders: Vec<_> = places.data.iter().map(Into::into).collect();
        let mut known = Known { types: Types::from(&folders), names: HashSet::new() };
        for text in places.data.iter().filter_map(|f| fs::read_to_string(format!("{f}/mime/types")).ok()) {
            known.names.extend(text.lines().map(str::to_owned));
        }
        let mut all = Table::default();
        for n in self.programs.known.values().copied().collect::<Vec<_>>() {
            if !self.services[n].is_shown() {
                continue;
            }
            for name in self.services[n].kinds.clone() {
                let kind = known.name(&name).to_owned();
                let offer = Offer { program: n, preference: 1, level: 0 };
                if kind.is_empty() {
                    if name.starts_with(SCHEME) {
                        self.make_kind(&name);
                        add(&mut all, &name, offer);
                    }
                // Something more general that it names, too, is enough.
                } else if !self.services[n].kinds.iter().any(|other| *other != name && known.name(other) != kind && !known.name(other).is_empty() && known.types.is(&kind, other)) {
                    add(&mut all, &kind, offer);
                }
            }
        }
        for (n, file) in lists.iter().rev().enumerate() {
            self.read_list(file, 1000 + 50 * n as i32, &known, finder, &mut all, strangers);
        }
        let mut seen = HashSet::new();
        for n in self.known_kinds.known.values() {
            inherit(&self.kinds[*n].name, &known, &mut all, &mut seen, 0);
        }
        // Where the programs of each kind will be
        let mut place = 0;
        let counts: Vec<_> = all.iter().map(|(name, o): (&str, &Offers)| (name.to_owned(), o.all.len() as i32)).collect();
        for (name, count) in counts {
            let find = |b: &Self| b.known_kinds.known.get(&name.to_lowercase()).copied();
            let kind = find(self).or_else(|| {
                if name.starts_with(SCHEME) {
                    self.make_kind(&name);
                }
                find(self)
            });
            if let Some(kind) = kind {
                self.kinds[kind].offers = place;
                place += 16 * count;
            }
        }
        all
    }

    /// One of the lists. Those that are read later count more.
    fn read_list(&self, file: &str, preference: i32, known: &Known, finder: &Finder, all: &mut Table<Offers>, strangers: &mut Vec<String>) {
        let settings = Config::of(&[file.into()]);
        let entries = |group: &str| -> Vec<(String, Vec<String>)> { settings.entries(group).into_iter().map(|(k, v)| (k, list(&v))).collect() };
        let find = |id: &String, strangers: &mut Vec<String>| finder.find(id).or_else(|| {
            // It is a program, but it has no place in the file. Nobody can look it up, and KDE's names it all the same.
            (id.starts_with('/') && Path::new(id).exists()).then(|| strangers.push(id.clone())).map(|()| self.services.len() + strangers.len() - 1)
        }).or_else(|| finder.find_short(id));
        let offer = |all: &mut Table<Offers>, group: &str, preference: i32, strangers: &mut Vec<String>| {
            for (name, programs) in entries(group) {
                let kind = if name.starts_with(SCHEME) { &name } else { known.name(&name) };
                if !kind.is_empty() {
                    programs.iter().filter_map(|p| find(p, strangers)).enumerate().for_each(|(n, program)| add(all, kind, Offer { program, preference: preference - n as i32, level: 0 }));
                }
            }
        };
        // Those of single desktops only have the first choice for a kind.
        if file.ends_with("/mimeapps.list") {
            for more in ["", "KDE Service "] {
                offer(all, &format!("Added {more}Associations"), preference, strangers);
                for (name, programs) in entries(&format!("Removed {more}Associations")) {
                    for program in &programs {
                        let Some(gone) = find(program, strangers) else { continue };
                        let offers = all.entry(&name);
                        offers.gone.insert(gone);
                        offers.all.retain(|o| self.key(o.program, strangers) != self.key(gone, strangers));
                    }
                }
            }
        }
        offer(all, "Default Applications", preference + 25, strangers);
    }

    /// What KDE's calls its storage id
    fn key<'a>(&'a self, program: usize, strangers: &'a [String]) -> &'a str { self.services.get(program).map_or_else(|| &*strangers[program - self.services.len()], Service::key) }

    fn save_offers(&self, out: &mut Out, offers: &Table<Offers>, strangers: &[String]) {
        for (name, offers) in offers.iter() {
            let Some(kind) = self.known_kinds.known.get(&name.to_lowercase()) else { continue };
            let key = |o: &Offer| self.key(o.program, strangers).encode_utf16().collect::<Vec<_>>();
            let mut all: Vec<_> = offers.all.iter().collect();
            all.sort_by_cached_key(|o| (o.level, -o.preference, key(o)));
            for offer in all {
                [self.known_kinds.places[*kind], self.programs.places.get(offer.program).copied().unwrap_or_default(), offer.preference, offer.level].iter().for_each(|n| out.number(*n));
            }
        }
        out.count(0);
    }
}

/// How many programs are to be seen in a menu
fn count(n: usize, groups: &[Group], services: &[Service], known: &mut [Option<usize>]) -> usize {
    if let Some(count) = known[n] {
        return count;
    }
    // A menu can't be in itself, but nothing else here would notice.
    known[n] = Some(0);
    let sum = groups[n].items.iter().map(|i| match i {
        Item::Service(s) => usize::from(!services[*s].is_hidden()),
        Item::Group(g) => count(*g, groups, services, known),
    }).sum();
    known[n] = Some(sum);
    sum
}

fn add(all: &mut Table<Offers>, kind: &str, new: Offer) {
    let offers = all.entry(kind);
    match offers.all.iter_mut().find(|o| o.program == new.program) {
        Some(old) => (old.preference, old.level) = (old.preference.max(new.preference), old.level.min(new.level)),
        None => offers.all.push(new),
    }
}

/// Adds the programs of all more general kinds, which have to have theirs before.
fn inherit(kind: &str, known: &Known, all: &mut Table<Offers>, seen: &mut HashSet<String>, depth: usize) {
    // Nothing is that special.
    if depth > 100 || !seen.insert(kind.into()) {
        return;
    }
    for parent in known.parents(kind) {
        inherit(&parent, known, all, seen, depth + 1);
        for offer in all.get(&parent).map(|o| o.all.clone()).unwrap_or_default() {
            if !all.get(kind).is_some_and(|o| o.gone.contains(&offer.program)) {
                add(all, kind, Offer { level: offer.level + 1, ..offer });
            }
        }
    }
}

#[derive(Default)]
struct Finder {
    short: HashMap<String, usize>,
    path: HashMap<String, usize>,
    id: HashMap<String, usize>,
}

impl Finder {
    fn find(&self, id: &str) -> Option<usize> { self.id.get(id).or_else(|| self.path.get(id)).copied() }

    fn find_short(&self, id: &str) -> Option<usize> {
        let name = id.rsplit('/').next().unwrap_or_default();
        let name = name.strip_suffix(".desktop").unwrap_or(name);
        self.short.get(name.strip_suffix(".kdelnk").unwrap_or(name)).copied()
    }
}
