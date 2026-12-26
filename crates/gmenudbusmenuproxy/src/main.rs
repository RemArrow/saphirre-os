// SPDX-FileCopyrightText: 2018 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later

//! GTK programs describe their menus in another way than the panel's global menu wants it. This goes in between, in place
//! of KDE's gmenudbusmenuproxy. It only does something while a global menu is there.
mod desktop;
mod gtk;
mod icons;
mod menu;

use anyhow::{Context, Result};
use async_io::Timer;
use desktop::{Desktop, Program};
use event_listener::Event as Notice;
use futures_lite::{StreamExt, future};
use menu::{Action, Actions, Change, Entry, Menu, Properties, Section};
use saphirre_kde::service;
use saphirre_kde::watch::Watch;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use zbus::fdo::DBusProxy;
use zbus::message::{Message, Sequence, Type};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, Task, fdo, interface};

const NAME: &str = "org.kde.plasma.gmenu_dbusmenu_proxy";
/// There while a panel or window decoration shows menus.
const REGISTRAR: &str = "com.canonical.AppMenu.Registrar";
const ACTIONS: &str = "org.gtk.Actions";
const MENUS: &str = "org.gtk.Menus";
const STARTS: [&str; 3] = ["app.", "unity.", "win."];
const BAR: usize = 1;

/// The menus of one window.
#[derive(Default)]
struct State {
    menus: [Menu; 2],
    actions: Actions,
    /// The one that is shown.
    current: Option<usize>,
    revision: u32,
    /// Groups that the panel waits for, and those that the program doesn't want to tell.
    wanted: BTreeSet<u32>,
    refused: BTreeSet<u32>,
    /// Nobody follows it any more.
    lost: bool,
}

struct Shown {
    bus: Connection,
    desktop: Arc<Desktop>,
    window: u32,
    path: String,
    program: Program,
    state: Mutex<State>,
    asked: Notice,
    answered: Notice,
}

impl Shown {
    fn state(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(PoisonError::into_inner) }

    async fn call(&self, path: &str, interface: &str, method: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> zbus::Result<Message> {
        self.bus.call_method(Some(&*self.program.service), path, Some(interface), method, body).await
    }

    fn emitter(&self) -> Result<SignalEmitter<'_>> { Ok(SignalEmitter::new(&self.bus, &*self.path)?) }

    async fn hide(&self) -> Result<()> {
        match self.bus.object_server().remove::<Bar, _>(&*self.path).await {
            // Its program never told us what it can do.
            Ok(_) | Err(zbus::Error::InterfaceNotFound) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// These menus have other items now.
    async fn menus_changed(&self, menus: BTreeSet<i32>) -> Result<()> {
        for menu in menus {
            let revision = {
                let mut s = self.state();
                s.revision += 1;
                s.revision
            };
            Bar::layout_updated(&self.emitter()?, revision, menu).await?;
        }
        Ok(())
    }

    async fn items_changed(&self, items: BTreeSet<i32>) -> Result<()> {
        let new: Vec<_> = {
            let s = self.state();
            let Some(menu) = s.current.map(|c| &s.menus[c]) else { return Ok(()) };
            items.into_iter().filter_map(|id| Some((id, s.actions.properties(menu.item(id)?)))).collect()
        };
        if new.is_empty() {
            return Ok(());
        }
        // They may have had these before.
        let without = |p: &Properties| ["icon-name", "shortcut", "toggle-state"].into_iter().filter(|name| !p.contains_key(name)).collect::<Vec<_>>();
        let gone = new.iter().map(|(id, p)| (*id, without(p))).filter(|(_, gone)| !gone.is_empty()).collect();
        Ok(Bar::items_properties_updated(&self.emitter()?, new, gone).await?)
    }
}

struct Bar(Arc<Shown>);

#[interface(name = "com.canonical.dbusmenu")]
impl Bar {
    #[zbus(property)]
    fn version(&self) -> u32 { 4 }

    #[zbus(property)]
    fn status(&self) -> &str { "normal" }

    /// The panel hears about every change, so it never has to ask again.
    fn about_to_show(&self, _id: i32) -> bool { false }

    fn get_group_properties(&self, _ids: Vec<i32>, _property_names: Vec<String>) -> Vec<(i32, Properties)> { Vec::new() }

    fn get_property(&self, _id: i32, _property: &str) -> fdo::Result<OwnedValue> { Err(fdo::Error::NotSupported("ask for the layout".into())) }

    /// One level of a menu. If the program has not told us about it yet, the panel has to wait.
    #[zbus(out_args("revision", "item"))]
    async fn get_layout(&self, parent_id: i32, _recursion_depth: i32, _property_names: Vec<String>) -> (u32, Entry) {
        let nothing = || (1, (parent_id, Properties::new(), Vec::new()));
        let mut asked = None;
        loop {
            let answered = self.0.answered.listen();
            {
                let mut s = self.0.state();
                let Some(current) = s.current else { return nothing() };
                let group = s.menus[current].needs(parent_id);
                if s.menus[current].groups.contains(&group) {
                    return s.menus[current].layout(parent_id, &s.actions).map_or_else(nothing, |entry| (s.revision.max(1), entry));
                }
                if asked != Some(group) {
                    asked = Some(group);
                    s.refused.remove(&group);
                    s.wanted.insert(group);
                    self.0.asked.notify(usize::MAX);
                } else if s.refused.contains(&group) {
                    return nothing();
                }
            }
            answered.await;
        }
    }

    #[zbus(name = "Event")]
    async fn event(&self, id: i32, event_id: &str, _data: Value<'_>, timestamp: u32) {
        if event_id != "clicked" {
            return;
        }
        let (action, target) = {
            let s = self.0.state();
            let Some(item) = s.current.and_then(|c| s.menus[c].item(id)) else { return };
            let Some(action) = item.get("action").and_then(|a| a.downcast_ref::<&str>().ok()).filter(|a| s.actions.0.contains_key(*a)) else { return };
            (action.to_owned(), item.get("target").and_then(|t| t.try_clone().ok()))
        };
        let Some((path, name)) = STARTS.iter().zip(&self.0.program.actions).find_map(|(start, path)| Some((path.as_ref()?, action.strip_prefix(start)?))) else { return };
        // So that a new window may come to the front.
        let platform = (timestamp != 0).then(|| ("desktop-startup-id", Value::from(format!("_TIME{timestamp}"))));
        let done = self.0.call(path, ACTIONS, "Activate", &(name, Vec::from_iter(target), HashMap::<_, _>::from_iter(platform))).await;
        if let Err(e) = done {
            eprintln!("{} did not do {action}: {e}", self.0.program.service);
        }
    }

    #[zbus(signal)]
    async fn items_properties_updated(emitter: &SignalEmitter<'_>, updated: Vec<(i32, Properties)>, removed: Vec<(i32, Vec<&'static str>)>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent_id: i32) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn item_activation_requested(emitter: &SignalEmitter<'_>, id: i32, time_stamp: u32) -> zbus::Result<()>;
}

/// Keeps up with one window, as long as it is there.
struct Follower {
    shown: Arc<Shown>,
    /// When the program told us everything about a group. News from before that are old.
    since: BTreeMap<(usize, u32), Sequence>,
}

impl Follower {
    async fn run(mut self) -> Result<()> {
        let shown = self.shown.clone();
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(&*shown.program.service)?.member("Changed")?.build();
        let mut signals = service::listen(&shown.bus, rule).await?;
        let mut since = [None; 3];
        for (i, path) in shown.program.actions.iter().enumerate() {
            let Some(path) = path else { continue };
            match shown.call(path, ACTIONS, "DescribeAll", &()).await {
                Ok(reply) => {
                    let all: HashMap<String, Action> = reply.body().deserialize()?;
                    shown.state().actions.0.extend(all.into_iter().map(|(name, action)| (format!("{}{name}", STARTS[i]), action)));
                    since[i] = Some(reply.recv_position());
                }
                Err(e) => eprintln!("{} at {path} doesn't say what it can do: {e}", shown.program.service),
            }
        }
        if since == [None; 3] {
            return Ok(());
        }
        shown.bus.object_server().at(&*shown.path, Bar(shown.clone())).await?;
        // Most say that they have a menu bar, even if there is nothing in it.
        for menu in 0..shown.program.menus.len() {
            self.start(menu, 0).await?;
        }
        loop {
            let asked = shown.asked.listen();
            let (current, wanted) = {
                let mut s = shown.state();
                (s.current, std::mem::take(&mut s.wanted))
            };
            if let Some(current) = current && !wanted.is_empty() {
                for group in wanted {
                    self.start(current, group).await?;
                }
                continue;
            }
            let asked = async {
                asked.await;
                None
            };
            let signal = async { Some(signals.next().await.context("the session is over")) };
            let Some(message) = future::or(signal, asked).await else { continue };
            let message = message??;
            let header = message.header();
            let (Some(path), Some(interface)) = (header.path(), header.interface()) else { continue };
            // The same place can have more than one role.
            let at = |list: &[Option<String>]| -> Vec<usize> { list.iter().enumerate().filter(|(_, p)| p.as_deref() == Some(path.as_str())).map(|(i, _)| i).collect() };
            match interface.as_str() {
                ACTIONS => {
                    for i in at(&shown.program.actions) {
                        if since[i].is_none_or(|s| message.recv_position() > s) {
                            self.actions_changed(STARTS[i], &message).await?;
                        }
                    }
                }
                MENUS => {
                    for i in at(&shown.program.menus) {
                        self.menu_changed(i, &message).await?;
                    }
                }
                _ => {}
            }
        }
    }

    async fn actions_changed(&self, start: &str, message: &Message) -> Result<()> {
        let body = message.body();
        let (removed, enabled, states, added) = body.deserialize()?;
        let items = {
            let mut s = self.shown.state();
            let dirty = s.actions.change(start, removed, enabled, states, added);
            s.current.map(|c| s.menus[c].with(&dirty)).unwrap_or_default()
        };
        self.shown.items_changed(items).await
    }

    async fn menu_changed(&mut self, menu: usize, message: &Message) -> Result<()> {
        let body = message.body();
        let mut changes: Vec<Change> = body.deserialize()?;
        changes.retain(|c| self.since.get(&(menu, c.0)).is_none_or(|s| message.recv_position() > *s));
        let (news, shown) = {
            let mut s = self.shown.state();
            (s.menus[menu].change(changes), s.current == Some(menu))
        };
        for group in news.unknown {
            self.start(menu, group).await?;
        }
        if shown {
            self.shown.items_changed(news.items).await?;
            self.shown.menus_changed(news.menus).await?;
        }
        Ok(())
    }

    /// Let the program tell what is in a group, now and whenever it changes.
    async fn start(&mut self, menu: usize, group: u32) -> Result<()> {
        let shown = &self.shown;
        let Some(path) = &shown.program.menus[menu] else { return Ok(()) };
        if shown.state().menus[menu].groups.contains(&group) {
            return Ok(());
        }
        let reply = shown.call(path, MENUS, "Start", &(vec![group],)).await;
        let sections = reply.and_then(|r| Ok((r.recv_position(), r.body().deserialize::<Vec<Section>>()?)));
        let mut late = BTreeSet::new();
        let first = match sections {
            // LibreOffice isn't ready when it starts. It tells when something is there, and then we ask again.
            Ok((at, sections)) if sections.is_empty() => {
                self.since.insert((menu, group), at);
                let mut s = shown.state();
                if s.current == Some(menu) {
                    s.refused.insert(group);
                }
                false
            }
            Ok((at, sections)) => {
                self.since.insert((menu, group), at);
                let mut s = shown.state();
                s.menus[menu].add(group, sections);
                // The menu bar is better than the small menu.
                let first = s.current.is_none() || (menu == BAR && s.current != Some(BAR));
                if first {
                    s.current = Some(menu);
                } else if s.current == Some(menu) && s.refused.remove(&group) {
                    late = s.menus[menu].openers((group, 0));
                }
                first
            }
            Err(e) => {
                eprintln!("{} at {path} doesn't tell what is in menu {group}: {e}", shown.program.service);
                shown.state().refused.insert(group);
                false
            }
        };
        if first {
            shown.desktop.announce(shown.window, Some((NAME, &shown.path)))?;
            shown.menus_changed([0].into()).await?;
        }
        // The panel has shown them without anything in them.
        shown.menus_changed(late).await?;
        shown.answered.notify(usize::MAX);
        Ok(())
    }
}

/// Every window that we have looked at. Most have no menus for us.
type Windows = Mutex<BTreeMap<u32, Option<(Arc<Shown>, Task<()>)>>>;

/// The menus of all windows, until somebody drops this.
async fn follow(bus: &Connection, desktop: &Arc<Desktop>, all: &Windows, count: &Cell<u32>) -> Result<()> {
    let lock = || all.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        let now = desktop.windows()?;
        let is_lost = |s: &Option<(Arc<Shown>, Task<()>)>| s.as_ref().is_some_and(|(shown, _)| shown.state().lost);
        let gone: Vec<_> = lock().extract_if(.., |w, s| !now.contains(w) || is_lost(s)).collect();
        for (shown, task) in gone.into_iter().filter_map(|(_, s)| s) {
            drop(task);
            shown.hide().await?;
        }
        for window in now {
            if lock().contains_key(&window) {
                continue;
            }
            // It may be gone again.
            let new = desktop.program(window).ok().flatten().map(|program| {
                count.set(count.get() + 1);
                let path = format!("/MenuBar/{}", count.get());
                let shown = Arc::new(Shown { bus: bus.clone(), desktop: desktop.clone(), window, path, program, state: Mutex::default(), asked: Notice::new(), answered: Notice::new() });
                let follower = Follower { shown: shown.clone(), since: BTreeMap::new() };
                let lost = shown.clone();
                let task = async move {
                    if let Err(e) = follower.run().await {
                        eprintln!("Lost a window's menus: {e:#}");
                        // The next time something happens to a window, it gets another try.
                        let mut s = lost.state();
                        (s.current, s.lost) = (None, true);
                        lost.answered.notify(usize::MAX);
                    }
                };
                (shown, bus.executor().spawn(task, "window"))
            });
            lock().insert(window, new);
        }
        desktop.windows_changed().await?;
    }
}

async fn work(bus: &Connection) -> Result<()> {
    if !service::register(bus, "org.kde.gmenudbusmenuproxy").await? {
        return Ok(());
    }
    let names = DBusProxy::new(bus).await?;
    let mut owners = service::owners(bus, &[(0, REGISTRAR)]).await?;
    let on = Cell::new(names.name_has_owner(REGISTRAR.try_into()?).await?);
    // Other programs write GTK's settings anew, a few lines at a time.
    let watch = Watch::new(&[gtk::old_file()])?;
    let settings = async {
        loop {
            watch.next().await?;
            Timer::after(Duration::from_secs(1)).await;
            gtk::set_old(on.get())?;
        }
    };
    let menus = async {
        let (desktop, count) = (Arc::new(Desktop::new()?), Cell::new(0));
        loop {
            gtk::set_old(on.get())?;
            gtk::set(on.get())?;
            let changed = async { Ok(owners.next().await.context("the session is over")?.args()?.new_owner().is_some()) };
            let there = if on.get() {
                // Before the first menu, there is nothing to ask for, but everybody gets an answer.
                bus.object_server();
                bus.request_name(NAME).await?;
                let all = Windows::default();
                let there = future::or(changed, async { follow(bus, &desktop, &all, &count).await.map(|()| false) }).await?;
                for (window, (shown, task)) in all.into_inner().unwrap_or_else(PoisonError::into_inner).into_iter().filter_map(|(w, s)| Some((w, s?))) {
                    drop(task);
                    desktop.announce(window, None)?;
                    shown.hide().await?;
                }
                bus.release_name(NAME).await?;
                there
            } else {
                changed.await?
            };
            on.set(there);
        }
    };
    future::or(settings, menus).await
}

fn main() -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus)).await
    })
}
