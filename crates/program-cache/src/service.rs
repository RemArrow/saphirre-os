// SPDX-FileCopyrightText: 1999-2001 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 1999-2005 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! A program or a menu, as KDE's `KService` and `KServiceGroup` read and write them.
use crate::out::{Out, Text, Value};
use crate::places::{Places, home};
use saphirre_kde::config::{Config, Value as _};
use saphirre_kde::openers::{executable, list, short};
use std::collections::BTreeMap;
use std::path::Path;
use std::{env, fs};

const GROUP: &str = "Desktop Entry";
const ENTRY: i32 = 1;
const MENU: i32 = 7;
/// No entry has so many bytes.
const MOST: u64 = 4 << 20;

/// What the administrator allows
pub struct Rules(Option<Config>);

impl Rules {
    pub fn new(places: &Places) -> Self {
        let (user, system) = places.settings.split_first().map(|(u, s)| (u.into(), s.iter().map(Into::into).collect())).unwrap_or_default();
        let settings = Config::at("kbuildsycoca6rc", user, system, true);
        let is_set = settings.groups().iter().any(|g| g == "KDE Action Restrictions");
        Self(is_set.then_some(settings))
    }

    fn allow(&self, action: &str) -> bool { self.0.as_ref().is_none_or(|s| s.get("KDE Action Restrictions", action, true)) }
}

/// One thing that a program can do, besides starting: its name, and nothing more for a line between others
struct Action {
    name: String,
    texts: [Text; 3],
    more: Option<Vec<(String, Value)>>,
    is_hidden: bool,
}

/// A program
pub struct Service {
    pub file: String,
    /// Its name in the menu
    pub id: Text,
    kind: Text,
    name: Text,
    command: Text,
    icon: Text,
    in_terminal: bool,
    terminal_options: Text,
    folder: Text,
    comment: Text,
    more: Vec<(String, Value)>,
    pub short: String,
    keywords: Vec<String>,
    generic: Text,
    pub categories: Vec<String>,
    actions: Vec<Action>,
    first_name: Text,
    first_generic: Text,
    pub kinds: Vec<String>,
    does: Vec<String>,
    supports: Vec<(String, Vec<String>)>,
}

fn settings(file: &str) -> Config {
    // Reading something else with this name could take forever.
    let is_good = fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() < MOST);
    Config::of(&if is_good { vec![file.into()] } else { Vec::new() })
}

/// `~` is the home of the user, and `~name` that of somebody else.
fn whole(path: Text) -> Text {
    let path = path?;
    if let Some(rest) = path.strip_prefix('~') {
        let (user, rest) = rest.find('/').map_or((rest, None), |n| (&rest[..n], Some(&rest[n..])));
        let home = if user.is_empty() { Some(home()) } else { home_of(user) };
        return match (home, rest) {
            (home, Some(rest)) => home.map(|h| h + rest),
            (home, None) => Some(home.filter(|h| !h.is_empty()).unwrap_or(path)),
        };
    }
    Some(path.strip_prefix('\\').filter(|p| p.starts_with('~')).map_or(path.clone(), str::to_owned))
}

fn home_of(user: &str) -> Text { fs::read_to_string("/etc/passwd").ok()?.lines().map(|l| l.split(':').collect::<Vec<_>>()).find(|p| p.first() == Some(&user))?.get(5).map(|h| (*h).into()) }

impl Service {
    /// The complaint is for whoever has made the file. Nothing if somebody has taken it away, or its program isn't there.
    pub fn read(file: &str, rules: &Rules) -> Result<Self, String> {
        let settings = settings(file);
        let get = |key: &str| settings.local(GROUP, key);
        let yes = |key: &str| settings.get(GROUP, key, false);
        let mut all: BTreeMap<Vec<u16>, (String, String)> = settings.entries(GROUP).into_iter().map(|(k, v)| (k.encode_utf16().collect(), (k, v))).collect();
        let mut take = |key: &str| all.remove(&key.encode_utf16().collect::<Vec<_>>()).map(|(_, v)| v);
        ["Encoding", "Version", "Hidden", "Name", "Terminal"].iter().for_each(|k| _ = take(k));
        if yes("Hidden") {
            return Err(String::new());
        }
        let mut name = get("Name");
        if name.as_ref().is_none_or(String::is_empty) {
            name = Some(short(file));
        }
        let mut kind = take("Type");
        if kind.as_ref().is_none_or(String::is_empty) {
            eprintln!("{file} doesn't say Type=Application.");
            kind = Some("Application".into());
        } else if !["Application", "Service"].contains(&kind.as_deref().unwrap_or_default()) {
            return Err(format!("{file} is no program: {}", kind.unwrap_or_default()));
        }
        let command = take("Exec");
        let is_there = get("TryExec").is_none_or(|p| p.is_empty() || executable(&p).is_some());
        let user = || get("X-KDE-Username").filter(|u| !u.is_empty()).or_else(|| env::var("ADMIN_ACCOUNT").ok()).unwrap_or_else(|| "root".into());
        let is_allowed = || settings.get(GROUP, "X-KDE-AuthorizeAction", Vec::new()).iter().all(|a: &String| rules.allow(a.trim())) && (!yes("X-KDE-SubstituteUID") || rules.allow(&format!("user/{}", user())));
        if !is_there || !is_allowed() {
            return Err(String::new());
        }
        let first = |key: &str| settings.plain(GROUP, key).map(|(v, _)| saphirre_kde::qt::text(&v));
        let lists = |key: &str| get(key).map(|t| list(&t)).unwrap_or_default();
        let does = lists("Implements");
        let mut service = Self {
            file: file.into(),
            id: None,
            kind,
            name,
            command,
            icon: take("Icon"),
            in_terminal: yes("Terminal"),
            terminal_options: take("TerminalOptions"),
            folder: whole(take("Path")),
            comment: take("Comment"),
            more: Vec::new(),
            short: short(file),
            keywords: take("Keywords").map(|_| lists("Keywords")).unwrap_or_default(),
            generic: take("GenericName"),
            categories: take("Categories").map(|_| lists("Categories")).unwrap_or_default(),
            actions: Vec::new(),
            first_name: first("Name"),
            first_generic: first("GenericName"),
            kinds: take("MimeType").map(|_| lists("MimeType")).unwrap_or_default(),
            supports: does.iter().map(|d| (d.clone(), settings.local(d, "Supports").map(|t| list(&t)).unwrap_or_default())).filter(|(_, s)| !s.is_empty()).collect(),
            does,
        };
        take("Implements");
        if take("Actions").is_some() {
            service.actions = lists("Actions").iter().filter_map(|name| Action::read(&settings, name, yes("DBusActivatable"))).collect();
        }
        for (key, text) in all.into_values().filter(|(k, _)| !k.contains('[')) {
            let value = if key == "X-Flatpak-RenamedFrom" { Value::List(lists(&key)) } else { Value::Text(Some(text)) };
            service.more.push((key, value));
        }
        Ok(service)
    }

    /// What KDE's calls its storage id
    pub fn key(&self) -> &str { self.id.as_deref().filter(|i| !i.is_empty()).unwrap_or(&self.file) }

    fn property(&self, key: &str) -> Option<&str> { self.more.iter().find(|(k, _)| k == key).and_then(|(_, v)| if let Value::Text(t) = v { t.as_deref() } else { None }) }

    /// Whether it is for this desktop
    pub fn is_shown(&self) -> bool {
        let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let mut desktops: Vec<_> = desktops.split(':').filter(|d| !d.is_empty()).collect();
        if desktops.is_empty() {
            desktops.push("KDE");
        }
        let names = |key: &str| self.property(key).map(|t| t.split(';').any(|d| desktops.contains(&d)));
        names("OnlyShowIn").unwrap_or_else(|| !names("NotShowIn").unwrap_or(false))
    }

    pub fn is_hidden(&self) -> bool { self.property("NoDisplay").and_then(bool::read).unwrap_or(false) || !self.is_shown() }

    pub fn save(&self, out: &mut Out) {
        out.number(ENTRY);
        out.text(&self.file);
        [&self.kind, &self.name, &self.command, &self.icon].into_iter().for_each(|t| out.maybe(t));
        out.byte(self.in_terminal.into());
        [&self.terminal_options, &self.folder, &self.comment].into_iter().for_each(|t| out.maybe(t));
        out.byte(0);
        out.values(&self.more);
        out.maybe(&None);
        out.byte(0);
        out.text(&self.short);
        out.list(&self.keywords);
        out.maybe(&self.generic);
        out.list(&self.categories);
        out.maybe(&self.id);
        out.count(self.actions.len());
        self.actions.iter().for_each(|a| a.save(out));
        out.list(&[]);
        out.maybe(&self.first_name);
        out.maybe(&self.first_generic);
        out.list(&self.kinds);
        out.list(&self.does);
        let mut supports = crate::table::Table::default();
        self.supports.iter().for_each(|(name, all)| supports.insert(name, all));
        out.count(supports.len());
        for (name, all) in supports.iter() {
            out.text(name);
            out.list(all);
        }
    }
}

impl Action {
    /// Nothing if it is only named, or can't do anything
    fn read(settings: &Config, name: &str, is_on_bus: bool) -> Option<Self> {
        if name == "_SEPARATOR_" {
            return Some(Self { name: name.into(), texts: [None, None, None], more: None, is_hidden: false });
        }
        let group = format!("Desktop Action {name}");
        let get = |key: &str| settings.local(&group, key);
        get("Name")?;
        if !is_on_bus {
            get("Exec")?;
        }
        let known = ["Name", "Icon", "Exec", "NoDisplay"];
        let more = settings.entries(&group).into_iter().filter(|(k, _)| !known.contains(&&**k)).map(|(k, v)| (k, Value::Text(Some(v)))).collect();
        Some(Self { name: name.into(), texts: ["Name", "Icon", "Exec"].map(get), more: Some(more), is_hidden: settings.get(&group, "NoDisplay", false) })
    }

    fn save(&self, out: &mut Out) {
        out.text(&self.name);
        self.texts.iter().for_each(|t| out.maybe(t));
        out.map(self.more.as_deref());
        out.byte(self.is_hidden.into());
    }
}

/// What is in a menu
#[derive(Clone, Copy)]
pub enum Item {
    Service(usize),
    Group(usize),
}

/// A menu
pub struct Group {
    /// `/` is the whole one, and `Games/Cards/` one in another.
    pub path: String,
    pub file: String,
    pub caption: Text,
    icon: Text,
    comment: Text,
    pub is_deleted: bool,
    is_hidden: bool,
    pub base: Text,
    without_generic: Vec<String>,
    pub layout: Vec<String>,
    pub items: Vec<Item>,
}

impl Group {
    /// `file` says what it is called. Without one, a folder of the user can have it.
    pub fn read(path: &str, file: &str, own: &str) -> Self {
        let file = if file.is_empty() { format!("{path}.directory") } else { file.to_owned() };
        let settings = settings(&if Path::new(&file).is_absolute() { file.clone() } else { format!("{own}/applications/{file}") });
        let get = |key: &str| settings.local(GROUP, key);
        let filled = |text: Text, usual: &str| text.filter(|t| !t.is_empty()).or_else(|| Some(usual.into()));
        let name = path.strip_suffix('/').unwrap_or(path);
        Self {
            caption: filled(get("Name"), name.rfind('/').filter(|n| *n > 0).map_or(name, |n| &name[n + 1..])),
            icon: filled(get("Icon"), "folder"),
            comment: get("Comment"),
            is_deleted: settings.get(GROUP, "Hidden", false),
            is_hidden: settings.get(GROUP, "NoDisplay", false),
            base: get("X-KDE-BaseGroup"),
            without_generic: settings.get(GROUP, "X-KDE-SuppressGenericNames", Vec::new()),
            path: path.into(),
            file,
            layout: Vec::new(),
            items: Vec::new(),
        }
    }

    pub fn is_hidden(&self) -> bool { self.is_hidden || self.caption.as_ref().is_some_and(|c| c.starts_with('.')) }

    /// `count` is how many programs are to be seen in it and below.
    pub fn save(&self, out: &mut Out, count: usize, services: &[Service], groups: &[Self]) {
        out.number(MENU);
        out.text(&self.path);
        [&self.caption, &self.icon, &self.comment].into_iter().for_each(|t| out.maybe(t));
        let items: Vec<String> = self.items.iter().map(|i| match i {
            Item::Service(n) => services[*n].file.clone(),
            Item::Group(n) => groups[*n].path.clone(),
        }).collect();
        out.list(&items);
        out.maybe(&self.base);
        out.count(count);
        out.byte(self.is_hidden.into());
        out.list(&self.without_generic);
        out.text(&self.file);
        out.list(&self.layout);
        // Four choices that nobody can make here
        out.0.extend([0; 4]);
    }
}
