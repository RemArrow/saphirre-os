// SPDX-FileCopyrightText: 2009 Canonical
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! The program whose menu is open: what is in it, and what the user does with it.
use crate::menu::{Item, Layout};
use crate::talk::ToWindow;
use anyhow::Result;
use async_channel::{Receiver, Sender};
use async_io::Timer;
use futures_lite::{StreamExt, future};
use saphirre_kde::service;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{env, fs, process};
use zbus::message::Type;
use zbus::zvariant::Value;
use zbus::{Connection, MatchRule, MessageStream, Task};

const INTERFACE: &str = "com.canonical.dbusmenu";
/// The whole menu
const ROOT: i32 = 0;
/// Some programs fill a menu when they hear that it opens. Those that don't answer get no more time than this.
const PATIENCE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub service: String,
    pub path: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    Ready,
    Show { x: i32, y: i32, chosen: i32, place: Place },
    Hide,
    /// What the user sees and does, by the item's number
    Opened(i32),
    Closed(i32),
    Clicked(i32),
    /// From the program, about the menu that was wanted at this turn
    News(u32),
    Loaded(u32, i32, Option<Item>),
}

pub fn order(line: &str) -> Option<Input> {
    let words: Vec<_> = line.split(' ').collect();
    match words[..] {
        ["hide"] => Some(Input::Hide),
        ["show", x, y, chosen, service, path] => Some(Input::Show { x: x.parse().ok()?, y: y.parse().ok()?, chosen: chosen.parse().ok()?, place: Place { service: service.into(), path: path.into() } }),
        _ => None,
    }
}

/// The menu that is wanted, and whether it can be seen already.
struct Menu {
    turn: u32,
    at: (i32, i32),
    chosen: i32,
    place: Place,
    all: Item,
    open: BTreeSet<i32>,
    /// Those that are being asked for, and those that have changed again since then.
    asked: BTreeSet<i32>,
    stale: BTreeSet<i32>,
    _news: Task<()>,
}

struct Work<F: Fn(ToWindow)> {
    bus: Connection,
    inputs: Sender<Input>,
    tell: F,
    turns: u32,
    menu: Option<Menu>,
    /// Waits for the other one to close.
    next: Option<Input>,
    pictures: PathBuf,
}

async fn say(bus: &Connection, place: &Place, id: i32, what: &str) {
    if let Err(e) = service::tell(bus, [&place.service, &place.path, INTERFACE], "Event", &(id, what, Value::from(""), 0u32)).await {
        eprintln!("{}: {e}", place.service);
    }
}

async fn layout(bus: &Connection, place: &Place, id: i32) -> zbus::Result<Item> {
    // Two levels, so that the next menu is there before the mouse is.
    let reply = service::ask(bus, [&place.service, &place.path, INTERFACE], "GetLayout", &(id, 2, <Vec<&str>>::new())).await?;
    let (_, all): (u32, Layout) = reply.body().deserialize()?;
    Ok(all.into())
}

impl<F: Fn(ToWindow)> Work<F> {
    /// Asks what is in a menu. The answer comes as an input.
    fn load(&mut self, id: i32, opens: bool) {
        let Some(menu) = &mut self.menu else { return };
        if !menu.asked.insert(id) {
            menu.stale.insert(id);
            return;
        }
        let (bus, inputs, place, turn) = (self.bus.clone(), self.inputs.clone(), menu.place.clone(), menu.turn);
        self.bus.executor().spawn(async move {
            if opens {
                // Firefox only listens to one of them, and Qt's programs only to the other.
                say(&bus, &place, id, "opened").await;
                let about = async { service::ask(&bus, [&place.service, &place.path, INTERFACE], "AboutToShow", &id).await.is_ok() };
                let late = async { Timer::after(PATIENCE).await < Instant::now() };
                future::or(about, late).await;
            }
            let all = layout(&bus, &place, id).await.inspect_err(|e| eprintln!("{} {}: {e}", place.service, place.path)).ok();
            let _ = inputs.send(Input::Loaded(turn, id, all)).await;
        }, "menu").detach();
    }

    async fn show(&mut self, x: i32, y: i32, chosen: i32, place: Place) -> Result<()> {
        self.turns += 1;
        let turn = self.turns;
        let rule = MatchRule::builder().msg_type(Type::Signal).path(place.path.clone())?.interface(INTERFACE)?.sender(place.service.clone())?.build();
        let mut signals = MessageStream::for_match_rule(rule, &self.bus, None).await?;
        let inputs = self.inputs.clone();
        let news = self.bus.executor().spawn(async move {
            while let Some(Ok(signal)) = signals.next().await {
                if matches!(signal.header().member().map(|m| m.as_str()), Some("LayoutUpdated" | "ItemsPropertiesUpdated")) {
                    let _ = inputs.send(Input::News(turn)).await;
                }
            }
        }, "news of a menu");
        let empty = BTreeSet::new;
        self.menu = Some(Menu { turn, at: (x, y), chosen, place, all: Item::default(), open: empty(), asked: empty(), stale: empty(), _news: news });
        self.load(ROOT, true);
        Ok(())
    }

    /// The window finds pictures in files.
    fn items(&self, menu: &mut Item) -> Result<String> {
        fn save(folder: &PathBuf, item: &mut Item) -> Result<()> {
            if item.icon.is_empty() && !item.picture.is_empty() {
                fs::create_dir_all(folder)?;
                let file = folder.join(item.id.to_string());
                fs::write(&file, &item.picture)?;
                item.icon = format!("file://{}", file.display());
            }
            item.items.iter_mut().try_for_each(|i| save(folder, i))
        }
        save(&self.pictures, menu)?;
        Ok(serde_json::to_string(&menu.items)?)
    }

    fn loaded(&mut self, turn: u32, id: i32, all: Option<Item>) -> Result<()> {
        let Some(menu) = self.menu.as_mut().filter(|m| m.turn == turn) else { return Ok(()) };
        menu.asked.remove(&id);
        let again = menu.stale.remove(&id);
        if let Some(mut new) = all {
            let is_shown = menu.open.contains(&ROOT);
            let old = menu.all.find(id).map(|i| std::mem::take(&mut i.items));
            let changed = old.as_ref().is_some_and(|old| *old != new.items);
            if let Some(item) = menu.all.find(id) {
                item.items.clone_from(&new.items);
            }
            let ((x, y), chosen) = (menu.at, menu.chosen);
            if !is_shown && id == ROOT && !new.is_empty() {
                let items = self.items(&mut new)?;
                (self.tell)(ToWindow::Show { x, y, chosen, items });
            } else if is_shown && changed {
                let items = self.items(&mut new)?;
                (self.tell)(ToWindow::Fill { id, items });
            }
        }
        if again {
            self.load(id, false);
        }
        Ok(())
    }

    async fn step(&mut self, input: Input) -> Result<()> {
        match input {
            Input::Ready => {}
            Input::Show { x, y, chosen, place } => {
                if self.menu.as_ref().is_some_and(|m| !m.open.is_empty()) {
                    self.next = Some(Input::Show { x, y, chosen, place });
                    (self.tell)(ToWindow::Hide);
                } else {
                    self.show(x, y, chosen, place).await?;
                }
            }
            Input::Hide => {
                self.next = None;
                match &self.menu {
                    Some(menu) if !menu.open.is_empty() => (self.tell)(ToWindow::Hide),
                    _ => self.menu = None,
                }
            }
            Input::Opened(id) => {
                let Some(menu) = &mut self.menu else { return Ok(()) };
                menu.open.insert(id);
                if id == ROOT {
                    println!("shown {} {}", menu.place.service, menu.place.path);
                } else {
                    self.load(id, true);
                }
            }
            Input::Closed(id) => {
                let Some(menu) = &mut self.menu else { return Ok(()) };
                menu.open.remove(&id);
                say(&self.bus, &menu.place, id, "closed").await;
                if id == ROOT {
                    println!("hidden {} {}", menu.place.service, menu.place.path);
                    self.menu = None;
                    let _ = fs::remove_dir_all(&self.pictures);
                    if let Some(next) = self.next.take() {
                        self.inputs.send(next).await?;
                    }
                }
            }
            Input::Clicked(id) => {
                if let Some(menu) = &self.menu {
                    say(&self.bus, &menu.place, id, "clicked").await;
                }
            }
            Input::News(turn) => {
                let open = self.menu.as_ref().filter(|m| m.turn == turn).map(|m| m.open.clone()).unwrap_or_default();
                open.into_iter().for_each(|id| self.load(id, false));
            }
            Input::Loaded(turn, id, all) => self.loaded(turn, id, all)?,
        }
        Ok(())
    }
}

pub fn run(send: Sender<Input>, inputs: Receiver<Input>, tell: impl Fn(ToWindow)) -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        let folder = env::var_os("XDG_RUNTIME_DIR").map_or_else(env::temp_dir, PathBuf::from);
        let pictures = folder.join(format!("saphirre-menu-{}", process::id()));
        let mut work = Work { bus: bus.clone(), inputs: send, tell, turns: 0, menu: None, next: None, pictures };
        service::drive(&bus, async {
            // Nobody listens before that.
            let mut early = Vec::new();
            while let Ok(input) = inputs.recv().await {
                if input == Input::Ready {
                    break;
                }
                early.push(input);
            }
            for input in early {
                work.step(input).await?;
            }
            while let Ok(input) = inputs.recv().await {
                work.step(input).await?;
            }
            Ok(())
        }).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders() {
        let place = Place { service: ":1.5".into(), path: "/MenuBar/1".into() };
        assert_eq!(order("show 10 -20 0 :1.5 /MenuBar/1"), Some(Input::Show { x: 10, y: -20, chosen: 0, place }));
        assert_eq!(order("hide"), Some(Input::Hide));
        assert!(["", "show", "show 1 2 3 a", "show 1 b 3 a /", "show 1 2 3 a / c"].iter().all(|l| order(l).is_none()));
    }
}
