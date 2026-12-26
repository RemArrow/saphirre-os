// SPDX-FileCopyrightText: 2011 Lionel Chauvin <megabigbug@yahoo.fr>
// SPDX-FileCopyrightText: 2011, 2012 Cédric Bellegarde <gnumdk@gmail.com>
// SPDX-FileCopyrightText: 2016 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT AND GPL-3.0-or-later

//! Menu bars outside of the windows: programs say here where their menus are, and the button in the title bar opens them.
//! The panel's menu bar reads them by itself.
use anyhow::{Context, Result};
use async_io::Timer;
use blocking::Unblock;
use enumflags2::BitFlags;
use futures_lite::io::{AsyncBufReadExt, BufReader};
use futures_lite::{StreamExt, future, stream};
use std::collections::BTreeMap;
use std::env;
use std::io::Write;
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
use x11rb::wrapper::ConnectionExt as _;
use zbus::fdo::{DBusProxy, RequestNameFlags};
use zbus::message::{Header, Type};
use zbus::names::{BusName, OwnedUniqueName};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath};
use zbus::{Connection, MatchRule, MessageStream, interface};

const NAME: &str = "org.kde.kappmenu";
const PATH: &str = "/KAppMenu";
/// There while a panel or the title bars show menus.
const VIEW: &str = "org.kde.kappmenuview";
const REGISTRAR: &str = "com.canonical.AppMenu.Registrar";
const LIST: &str = "/com/canonical/AppMenu/Registrar";
/// How long the window waits for the next menu
const REST: Duration = Duration::from_secs(5 * 60);

/// Which program has the menu of a window, and where.
type Windows = BTreeMap<u32, (OwnedUniqueName, OwnedObjectPath)>;

#[derive(Clone, Default)]
struct Registrar(Arc<Mutex<Windows>>);

impl Registrar {
    fn windows(&self) -> MutexGuard<'_, Windows> { self.0.lock().unwrap_or_else(PoisonError::into_inner) }
}

/// The compositor looks at the window for this.
fn mark(window: u32, program: &str, path: &str) -> Result<()> {
    let (x, _) = x11rb::connect(None)?;
    for (name, text) in [("_KDE_NET_WM_APPMENU_SERVICE_NAME", program), ("_KDE_NET_WM_APPMENU_OBJECT_PATH", path)] {
        let name = x.intern_atom(false, name.as_bytes())?.reply()?.atom;
        x.change_property8(PropMode::REPLACE, window, name, AtomEnum::STRING, text.as_bytes())?.check()?;
    }
    Ok(x.flush()?)
}

#[interface(name = "com.canonical.AppMenu.Registrar")]
impl Registrar {
    async fn register_window(&self, #[zbus(header)] header: Header<'_>, window_id: u32, menu_object_path: OwnedObjectPath) {
        let Some(program) = header.sender() else { return };
        self.windows().insert(window_id, (program.to_owned().into(), menu_object_path.clone()));
        let program = program.to_string();
        if let Err(e) = blocking::unblock(move || mark(window_id, &program, &menu_object_path)).await {
            eprintln!("window {window_id} doesn't get its menu: {e:#}");
        }
    }

    fn unregister_window(&self, window_id: u32) { self.windows().remove(&window_id); }

    #[zbus(out_args("service", "menuObjectPath"))]
    fn get_menu_for_window(&self, window_id: u32) -> (String, OwnedObjectPath) {
        self.windows().get(&window_id).map(|(program, path)| (program.to_string(), path.clone())).unwrap_or_default()
    }
}

/// The program that draws the menu. It comes with the first one, and stays for a while so that the next is there at once.
struct Window {
    number: u32,
    /// It ends when this is closed.
    orders: ChildStdin,
    /// It has said so.
    shows: bool,
}

#[derive(Clone, Default)]
struct Menus {
    /// Somebody has a use for menus.
    wanted: Arc<Mutex<bool>>,
    window: Arc<Mutex<Option<Window>>>,
    count: Arc<AtomicU32>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> { what.lock().unwrap_or_else(PoisonError::into_inner) }

impl Menus {
    /// Tells the window what to do. False if there is none.
    fn order(&self, what: &str) -> bool { lock(&self.window).as_mut().is_some_and(|w| w.orders.write_all(format!("{what}\n").as_bytes()).is_ok()) }

    fn open_window(&self, bus: &Connection) -> Result<()> {
        let program = env::current_exe()?.with_file_name("menu-window");
        let mut child = Command::new(&program).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().with_context(|| format!("can't run {}", program.display()))?;
        let (orders, news) = (child.stdin.take().context("no way in")?, child.stdout.take().context("no way out")?);
        // If it hangs, we go on without it.
        rustix::io::ioctl_fionbio(&orders, true)?;
        let number = self.count.fetch_add(1, Ordering::Relaxed);
        *lock(&self.window) = Some(Window { number, orders, shows: false });
        let (menus, emitter) = (self.clone(), SignalEmitter::new(bus, PATH)?.into_owned());
        crate::begin(bus, "menu window", async move {
            let done = menus.follow(number, news, &emitter).await;
            lock(&menus.window).take_if(|w| w.number == number);
            blocking::unblock(move || child.wait()).await?;
            done
        });
        Ok(())
    }

    /// Passes on what the window says, until it ends or nobody has needed it for a while.
    async fn follow(&self, number: u32, news: ChildStdout, emitter: &SignalEmitter<'_>) -> Result<()> {
        let mut lines = BufReader::new(Unblock::new(news)).lines();
        let mut open = None::<(String, OwnedObjectPath)>;
        loop {
            let rest = async {
                if open.is_some() { future::pending().await } else { Timer::after(REST).await };
                None
            };
            let Some(line) = future::or(lines.next(), rest).await.transpose()? else {
                lock(&self.window).take_if(|w| w.number == number);
                break;
            };
            let words: Vec<_> = line.split(' ').collect();
            let [what, program, path] = words[..] else { continue };
            if let Some(window) = lock(&self.window).as_mut().filter(|w| w.number == number) {
                window.shows = what == "shown";
            }
            let path = OwnedObjectPath::try_from(path)?;
            if what == "shown" {
                Self::menu_shown(emitter, program, &path).await?;
                open = Some((program.into(), path));
            } else {
                Self::menu_hidden(emitter, program, &path).await?;
                open = None;
            }
        }
        // It ended without closing the menu.
        if let Some((program, path)) = open {
            Self::menu_hidden(emitter, &program, &path).await?;
        }
        Ok(())
    }
}

#[interface(name = "org.kde.kappmenu")]
impl Menus {
    /// Next to the title bar's button, or wherever the compositor thinks best if nobody knows the place. A second time closes it.
    #[zbus(name = "showMenu")]
    #[allow(clippy::too_many_arguments)]
    async fn show_menu(&self, x: i32, y: i32, service: String, object_path: OwnedObjectPath, action_id: i32, #[zbus(connection)] bus: &Connection, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        if !*lock(&self.wanted) {
            return;
        }
        if lock(&self.window).as_ref().is_some_and(|w| w.shows) {
            self.order("hide");
        } else if x == -1 || y == -1 {
            let _ = Self::show_request(&emitter, &service, &object_path, action_id).await;
        } else if BusName::try_from(&*service).is_ok() {
            let order = format!("show {x} {y} {action_id} {service} {object_path}");
            if !self.order(&order) {
                match self.open_window(bus) {
                    Ok(()) => _ = self.order(&order),
                    Err(e) => eprintln!("no menu: {e:#}"),
                }
            }
        }
    }

    #[zbus(name = "reconfigure")]
    async fn reconfigure(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) { let _ = Self::reconfigured(&emitter).await; }

    #[zbus(signal, name = "reconfigured")]
    async fn reconfigured(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal, name = "showRequest")]
    async fn show_request(emitter: &SignalEmitter<'_>, service: &str, object_path: &ObjectPath<'_>, action_id: i32) -> zbus::Result<()>;
    #[zbus(signal, name = "menuShown")]
    async fn menu_shown(emitter: &SignalEmitter<'_>, service: &str, object_path: &ObjectPath<'_>) -> zbus::Result<()>;
    #[zbus(signal, name = "menuHidden")]
    async fn menu_hidden(emitter: &SignalEmitter<'_>, service: &str, object_path: &ObjectPath<'_>) -> zbus::Result<()>;
}

/// Programs keep their menus to themselves while nobody has this name.
async fn offer(bus: &Connection, registrar: &Registrar, wanted: bool) -> Result<()> {
    if wanted {
        bus.object_server().at(LIST, registrar.clone()).await?;
        // Some people have a panel of another desktop, with its own list.
        if let Err(e) = bus.request_name_with_flags(REGISTRAR, RequestNameFlags::DoNotQueue.into()).await {
            eprintln!("somebody else looks after menu bars: {e}");
        }
    } else {
        bus.release_name(REGISTRAR).await?;
        bus.object_server().remove::<Registrar, _>(LIST).await?;
        registrar.windows().clear();
    }
    Ok(())
}

enum News {
    /// Somebody has a name now, or nobody has it any more.
    Owner(String, bool),
    /// Alt and a letter: the program wants one of its menus to open.
    Open(OwnedUniqueName, OwnedObjectPath, i32),
}

pub async fn run(bus: Connection) -> Result<()> {
    let (menus, registrar) = (Menus::default(), Registrar::default());
    let names = DBusProxy::new(&bus).await?;
    let views = names.receive_name_owner_changed_with_args(&[(0, VIEW)]).await?;
    let endings = names.receive_name_owner_changed_with_args(&[(2, "")]).await?;
    let owners = stream::or(views, endings).filter_map(|change| {
        let change = change.args().ok()?;
        Some(News::Owner(change.name().to_string(), change.new_owner().is_some()))
    });
    let rule = MatchRule::builder().msg_type(Type::Signal).interface("com.canonical.dbusmenu")?.member("ItemActivationRequested")?.build();
    let wishes = MessageStream::for_match_rule(rule, &bus, None).await?.filter_map(|message| {
        let message = message.ok()?;
        let (id, _): (i32, u32) = message.body().deserialize().ok()?;
        let header = message.header();
        Some(News::Open(header.sender()?.to_owned().into(), header.path()?.to_owned().into(), id))
    });
    bus.object_server().at(PATH, menus.clone()).await?;
    bus.request_name_with_flags(NAME, BitFlags::from(RequestNameFlags::DoNotQueue)).await?;
    let emitter = SignalEmitter::new(&bus, PATH)?;
    if names.name_has_owner(VIEW.try_into()?).await? {
        *lock(&menus.wanted) = true;
        offer(&bus, &registrar, true).await?;
    }
    let mut news = std::pin::pin!(stream::or(owners, wishes));
    while let Some(news) = news.next().await {
        match news {
            News::Owner(name, there) if name == VIEW => {
                let before = std::mem::replace(&mut *lock(&menus.wanted), there);
                if before != there {
                    offer(&bus, &registrar, there).await?;
                }
            }
            News::Owner(name, _) => registrar.windows().retain(|_, (program, _)| program.as_str() != name),
            News::Open(program, path, id) => {
                if *lock(&menus.wanted) {
                    Menus::show_request(&emitter, &program, &path, id).await?;
                }
            }
        }
    }
    Ok(())
}
