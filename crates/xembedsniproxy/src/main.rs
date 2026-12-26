// SPDX-FileCopyrightText: 2015 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2019 Konrad Materka <materka@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Old programs put a small X11 window into the tray. The panel wants org.kde.StatusNotifierItem on D-Bus. This goes in
//! between, in place of KDE's xembedsniproxy.
mod picture;
mod tray;

use anyhow::{Context, Result, bail};
use async_io::{Async, Timer};
use event_listener::Event as Notice;
use futures_lite::{StreamExt, future};
use picture::Picture;
use saphirre_kde::service;
use std::collections::BTreeMap;
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tray::{Button, Icon, Tray};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ConfigWindow, Window};
use zbus::fdo::DBusProxy;
use zbus::object_server::SignalEmitter;
use zbus::{Connection, Task, interface};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const PATH: &str = "/StatusNotifierItem";
/// Nobody says when a window has drawn itself for the first time.
const FIRST_LOOK: Duration = Duration::from_millis(500);
const CLICK: Duration = Duration::from_millis(300);

struct Entry {
    icon: Icon,
    /// The panel only notices that an icon is gone when its connection ends. So each has its own.
    bus: Connection,
    _served: Task<()>,
    picture: Picture,
    look: Option<Instant>,
    rest: Option<Instant>,
}

struct State {
    tray: Tray,
    /// Its tasks run as long as we do.
    session: Connection,
    entries: Mutex<BTreeMap<Window, Entry>>,
    changed: Notice,
}

impl State {
    fn entries(&self) -> MutexGuard<'_, BTreeMap<Window, Entry>> { self.entries.lock().unwrap_or_else(PoisonError::into_inner) }

    fn click(&self, window: Window, button: Button, x: i32, y: i32) {
        let Some(icon) = self.entries().get(&window).map(|e| e.icon) else { return };
        match self.tray.click(&icon, button, x, y) {
            Ok(true) => {
                if let Some(e) = self.entries().get_mut(&window) {
                    e.rest = Some(Instant::now() + CLICK);
                }
            }
            Ok(false) => {}
            Err(e) => eprintln!("Can't click on an icon: {e:#}"),
        }
        // While waiting for answers, events may have come in.
        self.changed.notify(usize::MAX);
    }
}

struct Item {
    state: Arc<State>,
    window: Window,
}

#[interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str { "ApplicationStatus" }

    #[zbus(property)]
    fn id(&self) -> String { Some(self.title()).filter(|t| !t.is_empty()).unwrap_or_else(|| self.window.to_string()) }

    #[zbus(property)]
    fn title(&self) -> String {
        let title = self.state.tray.title(self.window).unwrap_or_default();
        self.state.changed.notify(usize::MAX);
        title
    }

    #[zbus(property)]
    fn status(&self) -> &str { "Active" }

    #[zbus(property)]
    fn window_id(&self) -> i32 { self.window as i32 }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool { false }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Picture> { vec![self.state.entries().get(&self.window).map(|e| e.picture.clone()).unwrap_or_default()] }

    fn context_menu(&self, x: i32, y: i32) { self.state.click(self.window, Button::Right, x, y); }

    fn activate(&self, x: i32, y: i32) { self.state.click(self.window, Button::Left, x, y); }

    fn secondary_activate(&self, x: i32, y: i32) { self.state.click(self.window, Button::Middle, x, y); }

    fn scroll(&self, delta: i32, orientation: &str) {
        let button = match (orientation.eq_ignore_ascii_case("vertical"), delta > 0) {
            (true, true) => Button::Up,
            (true, false) => Button::Down,
            (false, true) => Button::ScrollLeft,
            (false, false) => Button::ScrollRight,
        };
        self.state.click(self.window, button, 0, 0);
    }

    #[zbus(signal)]
    async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn new_attention_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn new_overlay_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn new_status(emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;
}

async fn announce(bus: &Connection) {
    let Some(name) = bus.unique_name() else { return };
    let done = bus.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierItem", &name.as_str()).await;
    if let Err(e) = done {
        eprintln!("The panel doesn't take the icon: {e}");
    }
}

async fn look(state: &State, window: Window) -> Result<()> {
    let Some(picture) = state.tray.picture(window)? else { return Ok(()) };
    let bus = {
        let mut entries = state.entries();
        let Some(entry) = entries.get_mut(&window) else { return Ok(()) };
        // Many draw the same again and again.
        if entry.picture == picture {
            return Ok(());
        }
        entry.picture = picture;
        entry.bus.clone()
    };
    let emitter = SignalEmitter::new(&bus, PATH)?;
    Item::new_icon(&emitter).await?;
    Item::new_tool_tip(&emitter).await?;
    Ok(())
}

async fn dock(state: &Arc<State>, window: Window) -> Result<()> {
    if state.entries().contains_key(&window) {
        return Ok(());
    }
    let icon = state.tray.embed(window)?;
    let bus = service::session().await?;
    bus.object_server().at(PATH, Item { state: state.clone(), window }).await?;
    let mine = bus.clone();
    let served = state.session.executor().spawn(async move { service::drive(&mine, register(&mine)).await }, "icon");
    state.entries().insert(window, Entry { icon, bus, _served: served, picture: Picture::default(), look: Some(Instant::now() + FIRST_LOOK), rest: None });
    Ok(())
}

/// Tell the panel, and again whenever it was started anew.
async fn register(bus: &Connection) {
    let owners = async { DBusProxy::new(bus).await?.receive_name_owner_changed_with_args(&[(0, WATCHER)]).await }.await;
    announce(bus).await;
    if let Ok(mut owners) = owners {
        while let Some(change) = owners.next().await {
            if change.args().is_ok_and(|a| a.new_owner().is_some()) {
                announce(bus).await;
            }
        }
    }
    future::pending().await
}

async fn undock(state: &State, window: Window) -> Result<()> {
    let Some(Entry { icon, bus, .. }) = state.entries().remove(&window) else { return Ok(()) };
    state.tray.release(&icon)?;
    Ok(bus.close().await?)
}

async fn handle(state: &Arc<State>, event: Event) -> Result<()> {
    match event {
        // 0 is "please take this window". Others are for messages that nobody sends any more.
        Event::ClientMessage(e) if e.type_ == state.tray.atoms._NET_SYSTEM_TRAY_OPCODE && e.data.as_data32()[1] == 0 => {
            if let Err(e) = dock(state, e.data.as_data32()[2]).await {
                eprintln!("Can't show an icon: {e:#}");
            }
        }
        Event::UnmapNotify(e) => undock(state, e.window).await?,
        Event::DestroyNotify(e) if e.window == state.tray.owner => bail!("another program is the tray now"),
        Event::DestroyNotify(e) => undock(state, e.window).await?,
        Event::SelectionClear(_) => bail!("another program is the tray now"),
        Event::SelectionRequest(e) => state.tray.refuse(&e)?,
        Event::DamageNotify(e) => {
            let icon = state.entries().get(&e.drawable).map(|e| e.icon);
            if let Some(icon) = icon {
                look(state, e.drawable).await?;
                state.tray.seen(&icon)?;
            }
        }
        // It can have another size, but not another place.
        Event::ConfigureRequest(e) if e.value_mask.intersects(ConfigWindow::WIDTH | ConfigWindow::HEIGHT) && state.entries().contains_key(&e.window) => state.tray.resize(e.window, e.width, e.height)?,
        _ => {}
    }
    Ok(())
}

/// Everything that X11 says, and what has to happen a little later.
async fn events(state: &Arc<State>) -> Result<()> {
    let socket = Async::new(state.tray.x.stream().as_fd().try_clone_to_owned()?)?;
    loop {
        let changed = state.changed.listen();
        while let Some(event) = state.tray.x.poll_for_event()? {
            handle(state, event).await?;
        }
        let now = Instant::now();
        let (mut looks, mut rests) = (Vec::new(), Vec::new());
        for (window, entry) in state.entries().iter_mut() {
            looks.extend(entry.look.take_if(|t| *t <= now).map(|_| *window));
            rests.extend(entry.rest.take_if(|t| *t <= now).map(|_| entry.icon));
        }
        for icon in &rests {
            state.tray.rest(icon)?;
        }
        for window in &looks {
            look(state, *window).await?;
        }
        state.tray.x.flush()?;
        if !looks.is_empty() {
            // Events may have come in between the answers.
            continue;
        }
        let next = state.entries().values().flat_map(|e| [e.look, e.rest]).flatten().min();
        let timer = async {
            match next {
                Some(next) => _ = Timer::at(next).await,
                None => future::pending().await,
            }
        };
        let readable = async { _ = socket.readable().await };
        future::or(future::or(readable, changed), timer).await;
    }
}

async fn work(bus: &Connection) -> Result<()> {
    if !service::register(bus, "org.kde.xembedsniproxy").await? {
        return Ok(());
    }
    let tray = Tray::new()?.context("another program is the tray already")?;
    events(&Arc::new(State { tray, session: bus.clone(), entries: Mutex::default(), changed: Notice::new() })).await
}

fn main() -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus)).await
    })
}
