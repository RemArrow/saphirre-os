// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our helper next to KDE's. Only for tests/services/compare.sh, which sets everything up.
//! Different on purpose: sections in sections are shown, the panel also hears about changes in menus that it knows by
//! the item that opens them, all items with the same action change together, and the rest of ~/.gtkrc-2.0 stays.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World, interface};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use zbus::blocking::{Connection, MessageIterator, connection};
use zbus::zvariant::{OwnedValue, Signature, Value};
use zbus::{MatchRule, interface};

const PROGRAMS: [&str; 2] = ["/usr/bin/gmenudbusmenuproxy", "/work/target/release/saphirre-gmenudbusmenuproxy"];
const NAME: &str = "org.kde.gmenudbusmenuproxy";
const PROXY: &str = "org.kde.plasma.gmenu_dbusmenu_proxy";
const REGISTRAR: &str = "com.canonical.AppMenu.Registrar";
const MENU: &str = "com.canonical.dbusmenu";
const PATHS: [&str; 5] = ["/app", "/app/unity", "/app/window/1", "/app/menus/appmenu", "/app/menus/menubar"];

type Item = HashMap<String, OwnedValue>;
type Section = (u32, u32, Vec<Item>);
type Action = (bool, Signature, Vec<OwnedValue>);

/// What an item is made from.
#[derive(Clone, Debug, Default, PartialEq)]
struct Plan {
    texts: Vec<(&'static str, String)>,
    section: Option<(u32, u32)>,
    submenu: Option<(u32, u32)>,
}

impl Plan {
    fn new(r: &mut Random, count: &mut u32) -> Self {
        *count += 1;
        let mut texts = vec![("label", format!("Item _{count}"))];
        // Each action only once, because KDE only updates the first item.
        let name = r.one(&["quit", "Save-As", ".uno:Bold", "edit-copy", "x", "Common-Paste", "P-references--", "OpenFromHere", "copy?slot=5"]);
        match r.below(8) {
            0 => {}
            1 => texts.push(("submenu-action", format!("app.{name}{count}"))),
            2 => texts.push(("action", format!("app.missing{count}"))),
            3 => texts.push(("action", r.one(&["quit", "none.quit", "app.quit", "unity.-Q-uit", "win.cut", "unity.dup:1:edit-undo"]).into())),
            _ => texts.push(("action", format!("{}{name}{count}", r.one(&["app.", "unity.", "win."])))),
        }
        if r.below(3) == 0 {
            texts.push(("target", r.one(&["big", "small", ""]).into()));
        }
        if r.below(3) == 0 {
            texts.push(("accel", r.one(&["<Primary>s", "<Shift><Control>plus", "<Alt>", "F5", "<Super><Alt>Left", "<Meta>k", "", "<Primary><Control>x"]).into()));
        }
        if r.below(4) == 0 {
            texts.push(("hidden-when", r.one(&["action-disabled", "action-missing", "macos-menubar", "never"]).into()));
        }
        if r.below(6) == 0 {
            texts.push(("icon", "folder".into()));
        }
        Self { texts, section: None, submenu: None }
    }

    fn item(&self) -> Item {
        let texts = self.texts.iter().map(|(k, v)| ((*k).to_owned(), Value::from(v.as_str())));
        let links = [(":section", self.section), (":submenu", self.submenu)].into_iter().filter_map(|(k, l)| Some((k.to_owned(), Value::from(l?))));
        texts.chain(links).map(|(k, v)| (k, v.try_to_owned().unwrap())).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Doing {
    enabled: bool,
    state: Option<Result<bool, &'static str>>,
}

fn state_of(state: Result<bool, &'static str>) -> OwnedValue { state.map_or_else(Value::from, Value::from).try_to_owned().unwrap() }

impl Doing {
    fn new(r: &mut Random) -> Self { Self { enabled: r.below(4) != 0, state: r.one(&[None, None, Some(Ok(true)), Some(Ok(false)), Some(Err("big")), Some(Err("small"))]) } }

    fn action(&self) -> Action { (self.enabled, Signature::Unit, self.state.map(state_of).into_iter().collect()) }
}

/// A GTK program with one window.
#[derive(Clone, Debug, Default)]
struct Model {
    /// For the small menu and the menu bar.
    menus: [BTreeMap<(u32, u32), Vec<Plan>>; 2],
    actions: [BTreeMap<String, Doing>; 3],
    /// Not ready yet.
    empty: bool,
    done: Vec<String>,
    count: u32,
}

impl Model {
    fn new(r: &mut Random) -> Self {
        let mut m = Self::default();
        for which in 0..2 {
            for group in 0..4 {
                let sections = r.below(4) as u32;
                for section in 0..=sections {
                    let items = (0..r.below(4)).map(|_| Plan::new(r, &mut m.count)).collect();
                    m.menus[which].insert((group, section), items);
                }
                // The first one shows the others. One may only be there to show another.
                for section in 1..=sections {
                    let mut to = section;
                    if r.below(4) == 0 {
                        to = section + 10;
                        m.menus[which].insert((group, to), vec![Plan { section: Some((group, section)), ..Plan::default() }]);
                    }
                    m.menus[which].get_mut(&(group, 0)).unwrap().push(Plan { section: Some((group, to)), ..Plan::default() });
                }
                if group > 0 {
                    let from = (r.below(group.into()) as u32, 0);
                    m.menus[which].get_mut(&from).unwrap().insert(0, Plan { texts: vec![("label", format!("Menu {group}"))], submenu: Some((group, 0)), ..Plan::default() });
                }
            }
        }
        // Every group exists. If the first item is only a section, KDE leaves the others out.
        let names: Vec<_> = m.menus.iter().flat_map(|menu| menu.values().flatten()).flat_map(|i| &i.texts).filter(|(k, _)| k.ends_with("action")).map(|(_, v)| v.clone()).collect();
        for name in names {
            for (i, start) in ["app.", "unity.", "win."].iter().enumerate() {
                if let Some(name) = name.strip_prefix(start).filter(|n| !n.starts_with("missing")) {
                    m.actions[i].insert(name.into(), Doing::new(r));
                }
            }
        }
        m
    }
}

type Shared = Arc<Mutex<Model>>;
struct Menus(Shared, usize);
struct Actions(Shared, usize);

#[interface(name = "org.gtk.Menus")]
impl Menus {
    fn start(&self, groups: Vec<u32>) -> Vec<Section> {
        let m = self.0.lock().unwrap();
        m.menus[self.1].iter().filter(|((g, _), _)| groups.contains(g) && !m.empty).map(|((g, s), items)| (*g, *s, items.iter().map(Plan::item).collect())).collect()
    }
    fn end(&self, _groups: Vec<u32>) {}
}

#[interface(name = "org.gtk.Actions")]
impl Actions {
    fn describe_all(&self) -> HashMap<String, Action> { self.0.lock().unwrap().actions[self.1].iter().map(|(n, d)| (n.clone(), d.action())).collect() }
    fn activate(&self, name: String, parameter: Vec<OwnedValue>, platform: HashMap<String, OwnedValue>) { self.0.lock().unwrap().done.push(format!("{} {name} {parameter:?} {platform:?}", self.1)); }
}

struct Side {
    world: World,
    bus: Connection,
    panel: Option<Connection>,
    server: Child,
    x: RustConnection,
    root: Window,
    windows: Vec<Window>,
}

impl Drop for Side {
    fn drop(&mut self) {
        self.world.stop();
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

fn wait<T>(what: &str, mut ready: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(out) = ready()? {
            return Ok(out);
        }
        ensure!(start.elapsed() < Duration::from_secs(5), "waited for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// An entry of a menu: properties, and what is in it.
type Tree = BTreeMap<i32, (BTreeMap<String, String>, Vec<i32>)>;
type Raw = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);
/// Items that look different, and those that don't have something any more.
type News = (Vec<(i32, HashMap<String, OwnedValue>)>, Vec<(i32, Vec<String>)>);

fn looks(properties: HashMap<String, OwnedValue>) -> BTreeMap<String, String> { properties.into_iter().map(|(k, v)| (k, format!("{:?}", *v))).collect() }

impl Side {
    fn new() -> Result<Self> {
        let mut world = World::new("UTC")?;
        let mut server = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", "320x240x24", "-nolisten", "tcp", "-noreset"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let mut number = String::new();
        BufReader::new(server.stdout.take().context("no output")?).read_line(&mut number)?;
        let display = format!(":{}", number.trim());
        world.variables = vec![("DISPLAY".into(), display.clone())];
        let (x, _) = x11rb::connect(Some(&display))?;
        let root = x.setup().roots[0].root;
        let bus = world.session.connect()?;
        let mut side = Self { world, bus, panel: None, server, x, root, windows: Vec::new() };
        side.global_menu(true)?;
        Ok(side)
    }

    fn start(&mut self, program: &str) -> Result<()> {
        self.bus = self.world.start(program, NAME)?;
        Ok(())
    }

    fn global_menu(&mut self, on: bool) -> Result<()> {
        self.panel = None;
        if on {
            self.panel = Some(connection::Builder::address(&*self.world.session.address)?.name(REGISTRAR)?.build()?);
        }
        Ok(())
    }

    fn atom(&self, name: &str) -> Result<Atom> { Ok(self.x.intern_atom(false, name.as_bytes())?.reply()?.atom) }

    fn list(&self) -> Result<()> {
        self.x.change_property32(PropMode::REPLACE, self.root, self.atom("_NET_CLIENT_LIST")?, AtomEnum::WINDOW, &self.windows)?.check()?;
        Ok(())
    }

    fn window(&mut self, program: &Connection, paths: &[bool; 5], types: &[&str]) -> Result<Window> {
        let window = self.x.generate_id()?;
        self.x.create_window(x11rb::COPY_DEPTH_FROM_PARENT, window, self.root, 0, 0, 9, 9, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new())?.check()?;
        let text = self.atom("UTF8_STRING")?;
        let names = ["_GTK_APPLICATION_OBJECT_PATH", "_UNITY_OBJECT_PATH", "_GTK_WINDOW_OBJECT_PATH", "_GTK_APP_MENU_OBJECT_PATH", "_GTK_MENUBAR_OBJECT_PATH"];
        for ((name, path), _) in names.iter().zip(PATHS).zip(paths).filter(|(_, there)| **there) {
            self.x.change_property8(PropMode::REPLACE, window, self.atom(name)?, text, path.as_bytes())?;
        }
        self.x.change_property8(PropMode::REPLACE, window, self.atom("_GTK_UNIQUE_BUS_NAME")?, text, program.inner().unique_name().context("no name")?.as_bytes())?;
        if !types.is_empty() {
            let types = types.iter().map(|t| self.atom(t)).collect::<Result<Vec<_>>>()?;
            self.x.change_property32(PropMode::REPLACE, window, self.atom("_NET_WM_WINDOW_TYPE")?, AtomEnum::ATOM, &types)?.check()?;
        }
        self.windows.push(window);
        self.list()?;
        Ok(window)
    }

    fn property(&self, window: Window, name: &str) -> Result<String> { Ok(String::from_utf8(self.x.get_property(false, window, self.atom(name)?, AtomEnum::STRING, 0, 1000)?.reply()?.value)?) }

    /// Where the panel finds the menu.
    fn menu(&self, window: Window) -> Result<Option<String>> {
        let read = || Ok::<_, anyhow::Error>((self.property(window, "_KDE_NET_WM_APPMENU_SERVICE_NAME")?, self.property(window, "_KDE_NET_WM_APPMENU_OBJECT_PATH")?));
        let mut both = read()?;
        if both.0.is_empty() != both.1.is_empty() {
            // They are written one after the other.
            thread::sleep(Duration::from_millis(20));
            both = read()?;
        }
        let (service, path) = both;
        ensure!(service.is_empty() == path.is_empty() && (service.is_empty() || service == PROXY), "{service} {path}");
        Ok(Some(path).filter(|p| !p.is_empty()))
    }

    fn layout(&self, path: &str, id: i32) -> Result<Raw> {
        let reply = self.bus.call_method(Some(PROXY), path, Some(MENU), "GetLayout", &(id, 1, Vec::<String>::new()))?;
        Ok(reply.body().deserialize::<(u32, Raw)>()?.1)
    }

    fn load(&self, path: &str, id: i32, tree: &mut Tree) -> Result<()> {
        let mut children = Vec::new();
        for child in self.layout(path, id)?.2 {
            let (child, properties, _): Raw = child.try_into()?;
            children.push(child);
            let menu = properties.contains_key("children-display");
            let old = tree.insert(child, (looks(properties), Vec::new()));
            if menu {
                match old {
                    Some((_, below)) => tree.get_mut(&child).unwrap().1 = below,
                    None => self.load(path, child, tree)?,
                }
            }
        }
        tree.entry(id).or_default().1 = children;
        Ok(())
    }

    fn tree(&self, path: &str) -> Result<Tree> {
        let mut tree = Tree::new();
        self.load(path, 0, &mut tree)?;
        Ok(tree)
    }
}

/// The program, on the bus of one side.
fn program(side: &Side, model: &Shared) -> Result<Connection> {
    let mut builder = connection::Builder::address(&*side.world.session.address)?;
    for (i, path) in PATHS.into_iter().enumerate() {
        builder = if i < 3 { builder.serve_at(path, Actions(model.clone(), i))? } else { builder.serve_at(path, Menus(model.clone(), i - 3))? };
    }
    Ok(builder.build()?)
}

fn both<A, B>(a: &mut [A; 2], mut work: impl FnMut(&mut A, usize) -> Result<B>) -> Result<[B; 2]> {
    let [k, o] = a;
    Ok([work(k, 0).context("KDE's")?, work(o, 1).context("ours")?])
}

fn sides() -> Result<[Side; 2]> {
    let mut sides = [Side::new()?, Side::new()?];
    both(&mut sides, |s, i| s.start(PROGRAMS[i]))?;
    Ok(sides)
}

/// Something changes in the program.
fn change(r: &mut Random, m: &mut Model, connections: &[Connection; 2]) -> Result<String> {
    if r.below(2) == 0 {
        let which = r.below(2) as usize;
        let mut changes = Vec::new();
        for _ in 0..1 + r.below(2) {
            let place = *r.one(&m.menus[which].keys().collect::<Vec<_>>());
            let mut count = m.count;
            let items = m.menus[which].get_mut(&place).unwrap();
            // Items that open others stay where they are.
            let plain: Vec<_> = (0..=items.len()).filter(|i| items.get(*i).is_none_or(|p| p.section.is_none() && p.submenu.is_none())).collect();
            // KDE shows a section wrongly after it was only there for another one.
            if items.len() == 1 && items[0].section.is_some() {
                continue;
            }
            let at = r.one(&plain);
            let most = (at..items.len()).take_while(|i| plain.contains(i)).count();
            let removed = r.below(most as u64 + 1) as usize;
            let new: Vec<_> = (0..r.below(3)).map(|_| Plan::new(r, &mut count)).collect();
            changes.push((place.0, place.1, at as u32, removed as u32, new.clone()));
            items.splice(at..at + removed, new);
            m.count = count;
        }
        for c in connections {
            let body: Vec<_> = changes.iter().map(|(g, s, at, removed, new)| (*g, *s, *at, *removed, new.iter().map(Plan::item).collect::<Vec<_>>())).collect();
            c.emit_signal(None::<&str>, PATHS[3 + which], "org.gtk.Menus", "Changed", &(body,))?;
        }
        return Ok(format!("menu {which}: {changes:?}"));
    }
    let which = r.below(3) as usize;
    let names: Vec<_> = m.actions[which].keys().cloned().chain(["quit".into(), "new".into()]).collect();
    let (mut removed, mut enabled, mut states, mut added) = (Vec::new(), BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    for _ in 0..1 + r.below(3) {
        let name = r.one(&names);
        let new = Doing::new(r);
        // One thing for each, as GTK does it.
        if removed.contains(&name) || enabled.contains_key(&name) || states.contains_key(&name) || added.contains_key(&name) {
            continue;
        }
        let there = m.actions[which].get_mut(&name);
        match (r.below(4), there) {
            (0, there) => {
                if there.is_some() {
                    m.actions[which].remove(&name);
                }
                removed.push(name);
            }
            (1, there) => {
                if let Some(d) = there {
                    d.enabled = new.enabled;
                }
                enabled.insert(name, new.enabled);
            }
            (2, there) => {
                let state = new.state.unwrap_or(Ok(true));
                if let Some(d) = there {
                    d.state = Some(state);
                }
                states.insert(name, state);
            }
            _ => {
                m.actions[which].insert(name.clone(), new.clone());
                added.insert(name, new);
            }
        }
    }
    for c in connections {
        let states: HashMap<_, _> = states.iter().map(|(n, s)| (n, state_of(*s))).collect();
        let added: HashMap<_, _> = added.iter().map(|(n, d)| (n, d.action())).collect();
        c.emit_signal(None::<&str>, PATHS[which], "org.gtk.Actions", "Changed", &(&removed, &enabled, states, added))?;
    }
    Ok(format!("actions {which}: {removed:?} {enabled:?} {states:?} {added:?}"))
}

/// What the panel would do with our news.
fn follow(side: &Side, path: &str, news: &mut MessageIterator, tree: &mut Tree) -> Result<()> {
    // An answer to a question comes after everything that was sent before.
    let end = side.bus.call_method(Some(PROXY), path, Some(MENU), "AboutToShow", &0)?.recv_position();
    loop {
        // There is always one more: this.
        side.bus.emit_signal(None::<&str>, "/test", "com.canonical.dbusmenu", "Mark", &())?;
        let message = news.next().context("no more")??;
        if message.recv_position() > end {
            return Ok(());
        }
        match message.header().member().map(|m| m.to_string()).as_deref() {
            Some("LayoutUpdated") => {
                let (_, id): (u32, i32) = message.body().deserialize()?;
                if tree.contains_key(&id) {
                    side.load(path, id, tree)?;
                }
            }
            Some("ItemsPropertiesUpdated") => {
                let body = message.body();
                let (new, gone): News = body.deserialize()?;
                for (id, properties) in new {
                    if let Some((known, _)) = tree.get_mut(&id) {
                        known.extend(looks(properties));
                    }
                }
                for (id, names) in gone {
                    if let Some((known, _)) = tree.get_mut(&id) {
                        names.iter().for_each(|n| _ = known.remove(n));
                    }
                }
            }
            _ => {}
        }
    }
}

/// Only what is still in a menu.
fn reachable(tree: &Tree) -> Tree {
    let (mut out, mut next) = (Tree::new(), vec![0]);
    while let Some(id) = next.pop() {
        if let Some(entry) = tree.get(&id).filter(|_| !out.contains_key(&id)) {
            next.extend(&entry.1);
            let mut entry = entry.clone();
            // The panel only sees what it is good for. Whether it's a checkbox or a separator can't change there.
            if !entry.0.contains_key("toggle-type") {
                entry.0.remove("toggle-state");
            }
            entry.0.remove("toggle-type");
            out.insert(id, entry);
        }
    }
    out
}

fn one_program(seed: u64) -> Result<u32> {
    let mut r = Random(seed);
    let mut sides = sides()?;
    let mut model = Model::new(&mut r);
    model.empty = r.below(4) == 0;
    let shared = [Arc::new(Mutex::new(model.clone())), Arc::new(Mutex::new(model.clone()))];
    let connections = [program(&sides[0], &shared[0])?, program(&sides[1], &shared[1])?];
    let mut paths = [r.below(4) != 0, r.below(4) != 0, r.below(4) != 0, r.below(2) == 0, r.below(3) != 0];
    paths[2] |= !(paths[0] || paths[1]);
    paths[4] |= !paths[3];
    let shown = usize::from(paths[4]);
    let windows = both(&mut sides, |s, i| s.window(&connections[i], &paths, &["_NET_WM_WINDOW_TYPE_NORMAL"]))?;
    if model.empty {
        thread::sleep(Duration::from_millis(200));
        for (i, side) in sides.iter().enumerate() {
            ensure!(side.menu(windows[i])?.is_none(), "a menu from nothing");
            shared[i].lock().unwrap().empty = false;
            for which in 0..2 {
                connections[i].emit_signal(None::<&str>, PATHS[3 + which], "org.gtk.Menus", "Changed", &(vec![(0u32, 0u32, 0u32, 0u32, Vec::<Item>::new())],))?;
            }
        }
        model.empty = false;
    }
    let menus = both(&mut sides, |s, i| wait("the menu", || s.menu(windows[i])))?;
    // The small menu is only there until the menu bar is.
    thread::sleep(Duration::from_millis(50));
    let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(MENU)?.build();
    let mut news = MessageIterator::for_match_rule(rule, &sides[1].bus, Some(4096))?;
    let mut panel = sides[1].tree(&menus[1])?;
    let mut count = 0;
    let mut what = "the beginning".to_owned();
    for step in 0..40 {
        let [a, b] = both(&mut sides, |s, i| s.tree(&menus[i]))?;
        let different = a.iter().map(|(id, e)| (id, Some(e), b.get(id))).chain(b.iter().filter(|(id, _)| !a.contains_key(id)).map(|(id, e)| (id, None, Some(e)))).find(|(_, a, b)| a != b);
        ensure!(different.is_none(), "program {seed}, paths {paths:?}, after {what} (step {step}):\n  {different:#?}\n{:?}", model.menus[shown]);
        follow(&sides[1], &menus[1], &mut news, &mut panel)?;
        let (seen, fresh) = (reachable(&panel), reachable(&b));
        let different = fresh.iter().find(|(id, e)| seen.get(id) != Some(e));
        ensure!(different.is_none() && seen.len() == fresh.len(), "program {seed}, after {what} (step {step}), the panel doesn't know:\n  {different:#?}\n  but {:#?}", different.and_then(|(id, _)| seen.get(id)));
        count += b.len() as u32;
        let ids: Vec<_> = b.keys().copied().filter(|id| id % 1000 > 0).collect();
        if !ids.is_empty() {
            let (id, time, event) = (r.one(&ids), r.one(&[0u32, 1234]), r.one(&["clicked", "clicked", "clicked", "opened"]));
            let done = both(&mut sides, |s, i| {
                s.bus.call_method(Some(PROXY), &*menus[i], Some(MENU), "Event", &(id, event, Value::from(""), time))?;
                // It is on its way when this is answered.
                s.tree(&menus[i])?;
                thread::sleep(Duration::from_millis(2));
                Ok(std::mem::take(&mut shared[i].lock().unwrap().done))
            })?;
            ensure!(done[0] == done[1], "program {seed}, {event} on {id}: {done:#?}");
        }
        what = change(&mut r, &mut model, &connections)?;
        for s in &shared {
            let done = std::mem::take(&mut s.lock().unwrap().done);
            *s.lock().unwrap() = Model { done, ..model.clone() };
        }
        thread::sleep(Duration::from_millis(15));
    }
    Ok(count)
}

#[test]
#[ignore = "needs KDE's helper"]
fn same_menus() -> Result<()> {
    let mut wrong = 0;
    let mut count = 0;
    for part in 0..5 {
        let results: Vec<_> = thread::scope(|s| {
            let all: Vec<_> = (1..=12).map(|i| s.spawn(move || one_program((part * 12 + i) * 7919))).collect();
            all.into_iter().map(|t| t.join().unwrap()).collect()
        });
        for result in results {
            match result {
                Ok(n) => count += n,
                Err(e) => {
                    println!("{e:#}\n");
                    wrong += 1;
                }
            }
        }
    }
    ensure!(wrong == 0, "{wrong} programs are different");
    println!("60 programs, {count} entries of menus, all the same");
    Ok(())
}

/// A submenu that isn't ready when the panel asks, and a program that says something strange. Only ours.
#[test]
#[ignore = "needs the finished system"]
fn late_and_lost() -> Result<()> {
    let mut side = Side::new()?;
    side.start(PROGRAMS[1])?;
    let item = |name: &str, submenu| Plan { texts: vec![("label", name.into())], submenu, ..Plan::default() };
    let mut model = Model::default();
    model.menus[1].insert((0, 0), vec![item("More", Some((1, 0)))]);
    let shared = Arc::new(Mutex::new(model));
    let program = program(&side, &shared)?;
    let window = side.window(&program, &[true; 5], &["_NET_WM_WINDOW_TYPE_NORMAL"])?;
    let path = wait("the menu", || side.menu(window))?;
    let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(MENU)?.build();
    let mut news = MessageIterator::for_match_rule(rule, &side.bus, Some(1000))?;
    let mut tree = side.tree(&path).context("nobody answers")?;
    let more = tree[&0].1[0];
    ensure!(tree[&more].1.is_empty(), "{tree:?}");
    let new = vec![item("Late", None), item("Later", None)];
    shared.lock().unwrap().menus[1].insert((1, 0), new.clone());
    program.emit_signal(None::<&str>, PATHS[4], "org.gtk.Menus", "Changed", &(vec![(1u32, 0u32, 0u32, 0u32, new.iter().map(Plan::item).collect::<Vec<_>>())],))?;
    wait("the rest of the menu", || {
        follow(&side, &path, &mut news, &mut tree)?;
        Ok((tree[&more].1.len() == 2).then_some(()))
    })?;
    // Nobody can read this. The next window brings the menu back.
    program.emit_signal(None::<&str>, PATHS[4], "org.gtk.Menus", "Changed", &"nonsense")?;
    wait("the end of the menu", || Ok(side.layout(&path, 0)?.2.is_empty().then_some(())))?;
    side.window(&program, &[false; 5], &[])?;
    let again = wait("a new menu", || Ok(side.menu(window)?.filter(|p| *p != path)))?;
    ensure!(side.tree(&again)?.len() == 4, "it isn't whole");
    ensure!(side.layout(&path, 0).is_err(), "the old one is still there");
    Ok(())
}

#[test]
#[ignore = "needs KDE's helper"]
fn windows_and_settings() -> Result<()> {
    // GTK's module has to be there, or ours doesn't ask for it.
    for version in ["2.0", "3.0"] {
        fs::create_dir_all(format!("/usr/lib/gtk-{version}/modules"))?;
        fs::write(format!("/usr/lib/gtk-{version}/modules/libappmenu-gtk-module.so"), "")?;
    }
    let mut sides = [Side::new()?, Side::new()?];
    let settings = "[Settings]\ngtk-font-name=Noto Sans 10\ngtk-modules=colorreload-gtk-module\n";
    for side in &sides {
        side.world.write("home/.gtkrc-2.0", "gtk-theme-name=\"Breeze\"\ngtk-modules=a:b")?;
        fs::create_dir_all(side.world.folder.join("config/gtk-3.0"))?;
        side.world.write("config/gtk-3.0/settings.ini", settings)?;
    }
    both(&mut sides, |s, i| s.start(PROGRAMS[i]))?;
    let model = Model::new(&mut Random(5));
    let shared = [Arc::new(Mutex::new(model.clone())), Arc::new(Mutex::new(model))];
    let connections = [program(&sides[0], &shared[0])?, program(&sides[1], &shared[1])?];
    let normal = "_NET_WM_WINDOW_TYPE_NORMAL";
    let kinds: Vec<([bool; 5], Vec<&str>)> = vec![
        ([true; 5], vec![]),
        ([true; 5], vec![normal]),
        ([true; 5], vec!["_NET_WM_WINDOW_TYPE_DIALOG", normal]),
        ([true; 5], vec!["_SOMETHING", normal]),
        ([true; 5], vec!["_SOMETHING"]),
        ([true; 5], vec!["_NET_WM_WINDOW_TYPE_DROPDOWN_MENU", normal]),
        ([true, true, true, false, false], vec![normal]),
        ([false, false, false, true, true], vec![normal]),
        ([true, false, false, true, false], vec![normal]),
        ([false, true, false, false, true], vec!["_KDE_NET_WM_WINDOW_TYPE_OVERRIDE", normal]),
    ];
    let files = |s: &Side| ["home/.gtkrc-2.0", "config/gtk-3.0/settings.ini"].map(|f| s.world.read(f).unwrap_or_default().trim().to_owned());
    let mut seen = Vec::new();
    let mut windows: Vec<[Window; 2]> = Vec::new();
    for (paths, types) in &kinds {
        windows.push(both(&mut sides, |s, i| s.window(&connections[i], paths, types))?);
    }
    for on in [true, false, true] {
        both(&mut sides, |s, _| if s.panel.is_some() == on { Ok(()) } else { s.global_menu(on) })?;
        thread::sleep(Duration::from_millis(1500));
        let [a, b] = both(&mut sides, |s, i| {
            let service = s.bus.call_method(Some("org.freedesktop.DBus"), "/", Some("org.freedesktop.DBus"), "NameHasOwner", &PROXY)?.body().deserialize::<bool>()?;
            let there = windows.iter().map(|w| s.menu(w[i]).map(|m| m.is_some())).collect::<Result<Vec<_>>>()?;
            Ok((service, there, files(s)))
        })?;
        // KDE's leaves the windows' properties behind.
        ensure!(a.0 == b.0 && (a.1 == b.1 || (!on && b.1.iter().all(|t| !t))) && a.2 == b.2, "global menu {on}:\n  KDE  {a:?}\n  ours {b:?}\n{}", if sides[1].world.running() { String::new() } else { sides[1].world.end() });
        seen.push(b.1);
    }
    ensure!(seen[0] == seen[2] && seen[0].iter().any(|t| *t) && !seen[0].iter().all(|t| *t), "{seen:?}");
    // Another program writes GTK 2's settings.
    for side in &sides {
        side.world.write("home/.gtkrc-2.0", "gtk-theme-name=\"Other\"")?;
    }
    thread::sleep(Duration::from_millis(1600));
    let [a, b] = both(&mut sides, |s, _| Ok(files(s)))?;
    // KDE's puts it behind the last word, without a new line.
    ensure!(a[0].replace("\"gtk-modules", "\"\ngtk-modules") == b[0] && b[0].contains("appmenu"), "{a:?} {b:?}");
    let path = sides[1].menu(windows[1][1])?.context("no menu")?;
    let kde = sides[0].menu(windows[1][0])?.context("no menu")?;
    let [a, b] = [interface(&sides[0].bus, PROXY, &kde)?, interface(&sides[1].bus, PROXY, &path)?];
    ensure!(a == b, "KDE {a:#?}\nours {b:#?}");
    // A window that goes takes its menu with it.
    let side = &mut sides[1];
    let gone = windows[1][1];
    side.windows.retain(|w| *w != gone);
    side.x.destroy_window(gone)?.check()?;
    side.list()?;
    wait("the menu to go", || Ok(side.layout(&path, 0).is_err().then_some(())))?;
    ensure!(side.world.running(), "ended: {}", side.world.end());
    Ok(())
}

#[test]
#[ignore = "needs KDE's helper"]
fn cost() -> Result<()> {
    let sides = sides()?;
    thread::sleep(Duration::from_millis(500));
    for (side, who) in sides.iter().zip(["KDE's", "ours"]) {
        let (own, all, time) = side.world.cost()?;
        println!("{who}: {own} kB of its own, {all} kB in all, {time} ms");
    }
    Ok(())
}
