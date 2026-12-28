// SPDX-FileCopyrightText: 2018 Red Hat Inc
// SPDX-FileCopyrightText: 2022 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! A sign in the panel for as long as a program sees the screen, with a way to end that. Messages wait meanwhile, unless
//! people have chosen otherwise: others would read them. All of it has a connection to the bus of its own, and is gone
//! when that is gone.
use crate::values::Options;
use anyhow::{Result, bail};
use async_channel::Sender;
use futures_lite::stream::{self, Boxed, StreamExt};
use futures_lite::FutureExt;
use saphirre_kde::config::Config;
use saphirre_kde::notify;
use saphirre_kde::service;
use std::collections::HashMap;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{Connection, interface};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const PATH: &str = "/StatusNotifierItem";
const MENU: &str = "/MenuBar";
/// The only thing in the menu
const END: i32 = 1;

/// All in the user's language
#[derive(Clone, Default)]
pub struct Words {
    /// What the panel calls it
    pub id: String,
    pub title: String,
    pub text: String,
    pub icon: &'static str,
    /// The small picture on the other one
    pub mark: &'static str,
    pub end: String,
    /// Who sees the screen, and why messages have to wait
    pub program: String,
    pub quiet: Option<String>,
}

type Pictures = Vec<(i32, i32, Vec<u8>)>;

struct Item(Words);

#[interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str { "ApplicationStatus" }

    #[zbus(property)]
    fn id(&self) -> &str { &self.0.id }

    #[zbus(property)]
    fn title(&self) -> &str { &self.0.title }

    #[zbus(property)]
    fn status(&self) -> &str { "Active" }

    #[zbus(property)]
    fn window_id(&self) -> i32 { 0 }

    #[zbus(property)]
    fn icon_theme_path(&self) -> &str { "" }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> { ObjectPath::from_static_str_unchecked(MENU) }

    /// There is nothing but the menu.
    #[zbus(property)]
    fn item_is_menu(&self) -> bool { true }

    #[zbus(property)]
    fn icon_name(&self) -> &str { self.0.icon }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Pictures { Vec::new() }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> &str { self.0.mark }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Pictures { Vec::new() }

    #[zbus(property)]
    fn attention_icon_name(&self) -> &str { "" }

    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Pictures { Vec::new() }

    #[zbus(property)]
    fn attention_movie_name(&self) -> &str { "" }

    #[zbus(property)]
    fn tool_tip(&self) -> (&str, Pictures, &str, &str) { (self.0.mark, Vec::new(), &self.0.title, &self.0.text) }

    fn activate(&self, _x: i32, _y: i32) {}

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}

    fn provide_xdg_activation_token(&self, _token: &str) {}
}

/// A number, its properties, and what is below it
type Entry = (i32, HashMap<&'static str, Value<'static>>, Vec<Value<'static>>);

struct Menu {
    word: String,
    ended: Sender<()>,
}

impl Menu {
    fn properties(&self, id: i32) -> HashMap<&'static str, Value<'static>> {
        match id {
            0 => HashMap::from([("children-display", "submenu".into())]),
            // One "_" would be the key for it.
            END => HashMap::from([("label", self.word.replace('_', "__").into()), ("icon-name", "process-stop".into())]),
            _ => HashMap::new(),
        }
    }

    fn click(&self, id: i32, event: &str) {
        if id == END && event == "clicked" {
            let _ = self.ended.try_send(());
        }
    }
}

#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 { 3 }

    #[zbus(property)]
    fn text_direction(&self) -> &str { "ltr" }

    #[zbus(property)]
    fn status(&self) -> &str { "normal" }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> { Vec::new() }

    fn get_layout(&self, parent: i32, depth: i32, _names: Vec<String>) -> (u32, Entry) {
        let below = if parent == 0 && depth != 0 { vec![Value::from((END, self.properties(END), Vec::<Value>::new()))] } else { Vec::new() };
        (1, (parent, self.properties(parent), below))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, HashMap<&'static str, Value<'static>>)> {
        let ids = if ids.is_empty() { vec![0, END] } else { ids };
        ids.into_iter().filter(|id| [0, END].contains(id)).map(|id| (id, self.properties(id))).collect()
    }

    fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<Value<'static>> { self.properties(id).remove(name).ok_or_else(|| zbus::fdo::Error::InvalidArgs("no such property".into())) }

    fn event(&self, id: i32, event: &str, _data: Value<'_>, _time: u32) { self.click(id, event); }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        events.iter().for_each(|(id, event, ..)| self.click(*id, event));
        events.into_iter().map(|e| e.0).filter(|id| ![0, END].contains(id)).collect()
    }

    fn about_to_show(&self, _id: i32) -> bool { false }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) { (Vec::new(), Vec::new()) }
}

/// Now, and again whenever this service was started anew
async fn beginnings(bus: &Connection, service: &str) -> Result<Boxed<()>> {
    let owners = service::owners(bus, &[(0, service)]).await?;
    Ok(stream::once(()).chain(owners.filter_map(|change| change.args().is_ok_and(|a| a.new_owner().is_some()).then_some(()))).boxed())
}

async fn announce(bus: &Connection) {
    let Some(name) = bus.unique_name() else { return };
    let done = bus.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierItem", &name.as_str()).await;
    if let Err(e) = done {
        eprintln!("The panel doesn't show that a program sees the screen: {e}");
    }
}

async fn be_quiet(bus: &Connection, words: &Words) {
    let Some(why) = &words.quiet else { return };
    if let Err(e) = service::ask(bus, notify::PLACE, "Inhibit", &(&words.program, why, Options::new())).await {
        eprintln!("Messages don't wait: {e}");
    }
}

/// People can have messages although others see them.
pub fn is_quiet() -> bool { Config::open("plasmanotifyrc").get("DoNotDisturb", "WhenScreenSharing", true) }

/// It's there until somebody ends it, or nobody waits for this any more.
pub async fn show(words: Words) -> Result<()> {
    let bus = service::own_session().await?;
    let (ended, end) = async_channel::bounded(1);
    bus.object_server().at(MENU, Menu { word: words.end.clone(), ended }).await?;
    bus.object_server().at(PATH, Item(words.clone())).await?;
    let shown = async {
        let mut panels = beginnings(&bus, WATCHER).await?;
        while panels.next().await.is_some() {
            announce(&bus).await;
        }
        bail!("the bus is gone")
    };
    let quiet = async {
        let mut servers = beginnings(&bus, notify::PLACE[0]).await?;
        while servers.next().await.is_some() {
            be_quiet(&bus, &words).await;
        }
        bail!("the bus is gone")
    };
    let over = async { Ok(end.recv().await?) };
    service::drive(&bus, over.or(shown).or(quiet)).await
}
