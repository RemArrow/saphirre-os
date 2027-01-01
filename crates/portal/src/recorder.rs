// SPDX-FileCopyrightText: 2020 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only AND GPL-3.0-or-later

//! What there is to record, and recordings. The compositor makes them, and PipeWire carries them. Each session has a
//! connection to the compositor of its own: when that ends, for whatever reason, all recordings of the session end. So
//! none can be forgotten, also when this program dies.
use crate::line::order::kde_output_order_v1::{self, KdeOutputOrderV1};
use crate::line::places::zxdg_output_manager_v1::{self, ZxdgOutputManagerV1};
use crate::line::places::zxdg_output_v1::{self, ZxdgOutputV1};
use crate::line::screencast::zkde_screencast_stream_unstable_v1::{self, ZkdeScreencastStreamUnstableV1};
use crate::line::screencast::zkde_screencast_unstable_v1::{self, ZkdeScreencastUnstableV1};
use crate::line::windows::org_kde_plasma_window::{self, OrgKdePlasmaWindow};
use crate::line::windows::org_kde_plasma_window_management::{self, OrgKdePlasmaWindowManagement, State};
use crate::line::{End, Line};
use anyhow::{Context, Result, bail};
use async_io::Timer;
use futures_lite::future;
use saphirre_portal::restore::Area;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{Connection, Dispatch, QueueHandle};
use zbus::zvariant::Value;

/// A compositor that needs longer doesn't work any more.
const LIMIT: Duration = Duration::from_secs(20);
/// Our questions, which nobody wants to share
const QUESTIONS: &str = "org.freedesktop.impl.portal.desktop.saphirre.window";
/// Longer ones don't fit into a message to the compositor.
const LONGEST: usize = 200;

/// The kinds of things that a program can ask for
pub const MONITOR: u32 = 1;
pub const WINDOW: u32 = 2;
pub const VIRTUAL: u32 = 4;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    /// Like "DP-1"
    pub name: String,
    pub maker: String,
    pub model: String,
    pub area: Area,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub id: String,
    pub program: String,
    pub title: String,
    pub icon: String,
    pub area: Area,
    pub state: u32,
}

impl Window {
    /// Windows that aren't in the panel are parts of the desktop.
    fn can_be_shared(&self) -> bool { self.state & (u32::from(State::Skiptaskbar) | u32::from(State::Skipswitcher)) == 0 && self.program != QUESTIONS }
}

/// Something to record
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Screen(String),
    Workspace,
    Region(Area),
    Virtual(i32, i32),
    Window(String),
}

/// What there is to record
#[derive(Clone, Debug, Default)]
pub struct Now {
    pub screens: Vec<Screen>,
    pub windows: Vec<Window>,
}

impl Now {
    /// All screens together
    pub fn workspace(&self) -> Area { self.screens.iter().fold(Area::default(), |all, s| all.with(s.area)) }

    /// Whether this is there, and makes sense
    pub fn has(&self, wish: &Wish) -> bool {
        match wish {
            Wish::Screen(name) => self.screens.iter().any(|s| s.name == *name),
            Wish::Workspace => !self.workspace().is_empty(),
            Wish::Region(area) => !area.is_empty() && self.workspace().has(area) && self.screens.iter().any(|s| s.area.touches(area)),
            Wish::Virtual(width, height) => [width, height].iter().all(|n| (1..=16384).contains(*n)),
            Wish::Window(id) => self.windows.iter().any(|w| w.id == *id),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Progress {
    Waiting,
    Runs(u32),
    Failed(String),
    Over,
}

struct Stream {
    object: ZkdeScreencastStreamUnstableV1,
    progress: Progress,
    serial: Option<u64>,
    about: HashMap<&'static str, Value<'static>>,
}

/// With the number that the compositor has for it, and its object
struct Output(u32, WlOutput, Option<ZxdgOutputV1>, Screen);

#[derive(Default)]
struct All {
    outputs: Vec<Output>,
    places: Option<ZxdgOutputManagerV1>,
    windows: Vec<(OrgKdePlasmaWindow, Window, bool)>,
    camera: Option<ZkdeScreencastUnstableV1>,
    order: Vec<String>,
    next_order: Vec<String>,
    streams: Vec<Stream>,
    is_settled: bool,
}

impl All {
    /// Whichever of the two comes first
    fn find_places(&mut self, queue: &QueueHandle<Self>) {
        let Some(places) = &self.places else { return };
        for Output(number, output, place, _) in self.outputs.iter_mut().filter(|o| o.2.is_none()) {
            *place = Some(places.get_xdg_output(output, queue, *number));
        }
    }

    fn screen(&mut self, number: u32) -> Option<&mut Screen> { self.outputs.iter_mut().find(|o| o.0 == number).map(|o| &mut o.3) }
}

impl Dispatch<WlRegistry, ()> for All {
    fn event(all: &mut Self, registry: &WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, queue: &QueueHandle<Self>) {
        match event {
            wl_registry::Event::Global { name, interface, version } => match (&*interface, version) {
                ("wl_output", 4..) => all.outputs.push(Output(name, registry.bind(name, 4, queue, name), None, Screen::default())),
                ("zxdg_output_manager_v1", 3..) => all.places = Some(registry.bind(name, 3, queue, ())),
                ("org_kde_plasma_window_management", 13..) => _ = registry.bind::<OrgKdePlasmaWindowManagement, _, _>(name, 13, queue, ()),
                ("zkde_screencast_unstable_v1", 6..) => all.camera = Some(registry.bind(name, 6, queue, ())),
                ("kde_output_order_v1", 1..) => _ = registry.bind::<KdeOutputOrderV1, _, _>(name, 1, queue, ()),
                _ => {}
            },
            wl_registry::Event::GlobalRemove { name } => all.outputs.retain(|o| o.0 != name),
            _ => {}
        }
        all.find_places(queue);
    }
}

impl Dispatch<WlCallback, ()> for All {
    fn event(all: &mut Self, _: &WlCallback, _: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) { all.is_settled = true; }
}

impl Dispatch<WlOutput, u32> for All {
    fn event(all: &mut Self, _: &WlOutput, event: wl_output::Event, number: &u32, _: &Connection, _: &QueueHandle<Self>) {
        let Some(screen) = all.screen(*number) else { return };
        match event {
            wl_output::Event::Geometry { make, model, .. } => (screen.maker, screen.model) = (make, model),
            wl_output::Event::Name { name } => screen.name = name,
            _ => {}
        }
    }
}

impl Dispatch<ZxdgOutputManagerV1, ()> for All {
    fn event(_: &mut Self, _: &ZxdgOutputManagerV1, _: zxdg_output_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZxdgOutputV1, u32> for All {
    fn event(all: &mut Self, _: &ZxdgOutputV1, event: zxdg_output_v1::Event, number: &u32, _: &Connection, _: &QueueHandle<Self>) {
        let Some(screen) = all.screen(*number) else { return };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => (screen.area.x, screen.area.y) = (x, y),
            zxdg_output_v1::Event::LogicalSize { width, height } => (screen.area.width, screen.area.height) = (width, height),
            _ => {}
        }
    }
}

impl Dispatch<KdeOutputOrderV1, ()> for All {
    fn event(all: &mut Self, _: &KdeOutputOrderV1, event: kde_output_order_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            kde_output_order_v1::Event::Output { output_name } => all.next_order.push(output_name),
            kde_output_order_v1::Event::Done => all.order = std::mem::take(&mut all.next_order),
        }
    }
}

impl Dispatch<OrgKdePlasmaWindowManagement, ()> for All {
    fn event(all: &mut Self, manager: &OrgKdePlasmaWindowManagement, event: org_kde_plasma_window_management::Event, _: &(), _: &Connection, queue: &QueueHandle<Self>) {
        if let org_kde_plasma_window_management::Event::WindowWithUuid { uuid, .. } = event {
            all.windows.push((manager.get_window_by_uuid(uuid.clone(), queue, ()), Window { id: uuid, ..Window::default() }, false));
        }
    }
}

impl Dispatch<OrgKdePlasmaWindow, ()> for All {
    fn event(all: &mut Self, object: &OrgKdePlasmaWindow, event: org_kde_plasma_window::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use org_kde_plasma_window::Event;
        let Some((_, window, is_known)) = all.windows.iter_mut().find(|(o, ..)| o == object) else { return };
        match event {
            Event::AppIdChanged { app_id } => window.program = app_id,
            Event::TitleChanged { title } => window.title = title,
            Event::ThemedIconNameChanged { name } => window.icon = name,
            Event::StateChanged { flags } => window.state = flags,
            Event::Geometry { x, y, width, height } => window.area = Area { x, y, width: width.cast_signed(), height: height.cast_signed() },
            Event::InitialState => *is_known = true,
            Event::Unmapped => {
                object.destroy();
                all.windows.retain(|(o, ..)| o != object);
            }
            _ => {}
        }
    }
}

impl Dispatch<ZkdeScreencastUnstableV1, ()> for All {
    fn event(_: &mut Self, _: &ZkdeScreencastUnstableV1, _: zkde_screencast_unstable_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZkdeScreencastStreamUnstableV1, ()> for All {
    fn event(all: &mut Self, object: &ZkdeScreencastStreamUnstableV1, event: zkde_screencast_stream_unstable_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use zkde_screencast_stream_unstable_v1::Event;
        let Some(stream) = all.streams.iter_mut().find(|s| s.object == *object) else { return };
        match event {
            Event::Serial { object_serial_hi, object_serial_low } => stream.serial = Some(u64::from(object_serial_hi) << 32 | u64::from(object_serial_low)),
            Event::Created { node } if stream.progress == Progress::Waiting => stream.progress = Progress::Runs(node),
            Event::Failed { error } => stream.progress = Progress::Failed(error),
            Event::Closed => stream.progress = Progress::Over,
            Event::Created { .. } => {}
        }
    }
}

/// How a virtual screen is called for programs, and for people
pub struct Names {
    pub id: String,
    pub text: String,
}

/// Of all virtual screens that somebody of us has asked for. The others only see one when the compositor has made it, and two
/// sessions of a program can ask at the same time.
static NAMES: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Nobody else of us gets this name as long as it's here.
struct Name(String);

impl Name {
    /// Two virtual screens can't have the same one.
    fn find(id: &str, is_taken: impl Fn(&str) -> bool) -> Self {
        let id = short(id);
        let mut names = Self::all();
        let name = std::iter::once(id.clone()).chain((1..).map(|n| format!("{id}-{n}"))).find(|name| !names.contains(name) && !is_taken(name)).unwrap_or(id);
        names.insert(name.clone());
        Self(name)
    }

    fn all() -> MutexGuard<'static, BTreeSet<String>> { NAMES.lock().unwrap_or_else(PoisonError::into_inner) }
}

impl Drop for Name {
    fn drop(&mut self) { Self::all().remove(&self.0); }
}

/// The number of a recording, and what there is to know about it
pub type Running = (u32, HashMap<&'static str, Value<'static>>);

pub struct Recorder {
    line: Line<All>,
    all: All,
    names: Vec<Name>,
}

/// Not for longer than a compositor that works would need
async fn soon<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    let limit = async {
        Timer::after(LIMIT).await;
        bail!("the compositor doesn't answer")
    };
    future::or(work, limit).await
}

impl Recorder {
    /// With everything that there is at the moment
    pub async fn new() -> Result<Self> {
        let connection = Connection::connect_to_env()?;
        let queue = connection.new_event_queue::<All>();
        connection.display().get_registry(&queue.handle(), ());
        let mut me = Self { line: Line::new(connection, queue)?, all: All::default(), names: Vec::new() };
        // First come the names of services, then the windows, and then what they are.
        for _ in 0..3 {
            me.settle().await?;
        }
        Ok(me)
    }

    async fn settle(&mut self) -> Result<()> {
        self.all.is_settled = false;
        self.line.connection().display().sync(&self.line.queue().handle(), ());
        soon(async {
            while !self.all.is_settled {
                self.line.next(&mut self.all).await?;
            }
            Ok(())
        }).await
    }

    /// Whether the compositor can record anything
    pub fn works(&self) -> bool { self.all.camera.is_some() }

    /// Whoever has this can end everything, at once.
    pub fn end(&self) -> Result<End> { self.line.end() }

    /// Waits until something may be new.
    pub async fn next(&mut self) -> Result<()> { self.line.next(&mut self.all).await }

    /// What there is at the moment, with the screens in the order that people have given them
    pub fn now(&self) -> Now {
        let mut screens: Vec<_> = self.all.outputs.iter().map(|o| o.3.clone()).filter(|s| !s.name.is_empty() && !s.area.is_empty()).collect();
        screens.sort_by_key(|s| self.all.order.iter().position(|name| *name == s.name).unwrap_or(usize::MAX));
        Now { screens, windows: self.all.windows.iter().filter(|(_, w, is_known)| *is_known && w.can_be_shared()).map(|(_, w, _)| w.clone()).collect() }
    }

    /// Records all of that, or nothing. Or says why the compositor doesn't want to. `pointer` is how the pointer is in it.
    pub async fn record(&mut self, wishes: &[Wish], pointer: u32, names: &Names) -> Result<Result<Vec<Running>, String>> {
        for wish in wishes {
            self.begin(wish, pointer, names)?;
        }
        soon(async {
            loop {
                if let Some(why) = self.all.streams.iter().find_map(|s| if let Progress::Failed(why) = &s.progress { Some(why.clone()) } else { None }) {
                    return Ok(Err(why));
                }
                if self.all.streams.iter().any(|s| s.progress == Progress::Over) {
                    bail!("a recording is over before it has begun");
                }
                let all: Vec<_> = self.all.streams.iter().filter_map(|s| if let Progress::Runs(node) = s.progress { Some((node, about(s))) } else { None }).collect();
                if all.len() == wishes.len() {
                    return Ok(Ok(all));
                }
                self.line.next(&mut self.all).await?;
            }
        }).await
    }

    fn begin(&mut self, wish: &Wish, pointer: u32, names: &Names) -> Result<()> {
        let now = self.now();
        if !now.has(wish) {
            bail!("{wish:?} is gone");
        }
        let (camera, queue) = (self.all.camera.clone().context("this compositor can't record")?, self.line.queue().handle());
        let size = |a: Area| ("size", Value::from((a.width, a.height)));
        let region = |a: Area, scale: f64| (camera.stream_region(a.x, a.y, a.width.cast_unsigned(), a.height.cast_unsigned(), scale, pointer, &queue, ()), HashMap::from([size(a), ("source_type", MONITOR.into())]));
        let (object, about) = match wish {
            Wish::Screen(name) => {
                let Output(_, output, _, screen) = self.all.outputs.iter().find(|o| o.3.name == *name).context("no screen")?;
                let about = HashMap::from([("position", Value::from((screen.area.x, screen.area.y))), size(screen.area), ("source_type", MONITOR.into()), ("mapping_id", name.clone().into())]);
                (camera.stream_output(output, pointer, &queue, ()), about)
            }
            Wish::Workspace => region(now.workspace(), 1.0),
            // With as many points as the sharpest of its screens
            Wish::Region(area) => region(*area, 0.0),
            Wish::Virtual(width, height) => {
                let name = Name::find(&names.id, |id| self.all.outputs.iter().any(|o| o.3.name.strip_prefix("Virtual-") == Some(id)));
                let (id, text) = (name.0.clone(), short(&names.text));
                self.names.push(name);
                let about = HashMap::from([size(Area { width: *width, height: *height, ..Area::default() }), ("source_type", VIRTUAL.into()), ("mapping_id", format!("Virtual-{id}").into())]);
                (camera.stream_virtual_output_with_description(id, text, *width, *height, 1.0, pointer, &queue, ()), about)
            }
            Wish::Window(id) => (camera.stream_window(id.clone(), pointer, &queue, ()), HashMap::from([("source_type", WINDOW.into())])),
        };
        self.all.streams.push(Stream { object, progress: Progress::Waiting, serial: None, about });
        Ok(())
    }

    /// Waits until all recordings are over: the windows are closed, for example, or the compositor is gone.
    pub async fn watch(&mut self) {
        loop {
            self.all.streams.retain(|s| {
                let is_over = matches!(s.progress, Progress::Over | Progress::Failed(_));
                if is_over {
                    s.object.close();
                }
                !is_over
            });
            if self.all.streams.is_empty() || self.line.next(&mut self.all).await.is_err() {
                return;
            }
        }
    }
}

fn about(stream: &Stream) -> HashMap<&'static str, Value<'static>> {
    let mut all: HashMap<_, _> = stream.about.iter().map(|(k, v)| (*k, v.try_clone().unwrap_or(Value::from(0u32)))).collect();
    all.extend(stream.serial.map(|serial| ("pipewire-serial", serial.into())));
    all
}

fn short(text: &str) -> String { text.chars().take(LONGEST).collect() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_virtual_screens_have_the_same_name() {
        let nobody = |_: &str| false;
        let first = Name::find("test", nobody);
        // The compositor hasn't made the first one yet, and there is one that isn't ours.
        let second = Name::find("test", |id| id == "test-1");
        assert_eq!((&*first.0, &*second.0), ("test", "test-2"));
        let third = Name::find("test", nobody);
        assert_eq!(third.0, "test-1");
        // What is over can be had again.
        drop(first);
        assert_eq!(Name::find("test", nobody).0, "test");
        let long = "ä".repeat(LONGEST + 5);
        let [one, two] = [Name::find(&long, nobody), Name::find(&long, nobody)];
        assert_eq!((one.0.chars().count(), &*two.0), (LONGEST, &*format!("{}-1", one.0)));
    }
}
