// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our helper next to KDE's. Only for tests/services/compare.sh, which sets everything up.
//! Different on purpose: a new icon is only announced when it looks different, and icons with 16 bits for each point have the
//! right colors.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World, interface};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use zbus::blocking::{Connection, connection};
use zbus::zvariant::OwnedValue;
use zbus::interface;

const PROGRAMS: [&str; 2] = ["/usr/bin/xembedsniproxy", "/work/target/release/saphirre-xembedsniproxy"];
const NAME: &str = "org.kde.xembedsniproxy";
const ITEM: &str = "org.kde.StatusNotifierItem";
type Names = Arc<Mutex<Vec<String>>>;

struct Watcher(Names);

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: &str) { self.0.lock().unwrap().push(service.into()); }
}

/// An X server, a session bus with a panel, and the helper.
struct Side {
    world: World,
    bus: Connection,
    panel: Connection,
    names: Names,
    server: Child,
    x: RustConnection,
    root: Window,
    clear: Visualid,
}

impl Drop for Side {
    fn drop(&mut self) {
        self.world.stop();
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

fn panel(world: &World, names: &Names) -> Result<Connection> {
    Ok(connection::Builder::address(&*world.session.address)?.serve_at("/StatusNotifierWatcher", Watcher(names.clone()))?.name("org.kde.StatusNotifierWatcher")?.build()?)
}

fn wait<T>(what: &str, mut ready: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(out) = ready()? {
            return Ok(out);
        }
        ensure!(start.elapsed() < Duration::from_secs(5), "waited for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

impl Side {
    fn start(program: &str, session: &str) -> Result<Self> {
        let mut world = World::new("UTC")?;
        let mut server = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", "640x480x24", "-nolisten", "tcp", "-noreset"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let mut number = String::new();
        BufReader::new(server.stdout.take().context("no output")?).read_line(&mut number)?;
        let display = format!(":{}", number.trim());
        world.variables = vec![("DISPLAY".into(), display.clone()), ("XDG_SESSION_TYPE".into(), session.into())];
        let names = Names::default();
        let panel = panel(&world, &names)?;
        let (x, _) = x11rb::connect(Some(&display))?;
        let root = x.setup().roots[0].root;
        let bus = world.start(program, NAME)?;
        let selection = x.intern_atom(false, b"_NET_SYSTEM_TRAY_S0")?.reply()?.atom;
        let visual = x.intern_atom(false, b"_NET_SYSTEM_TRAY_VISUAL")?.reply()?.atom;
        let clear = wait("the tray", || {
            let owner = x.get_selection_owner(selection)?.reply()?.owner;
            if owner == 0 {
                return Ok(None);
            }
            Ok(x.get_property(false, owner, visual, AtomEnum::VISUALID, 0, 1)?.reply().ok().and_then(|p| p.value32()?.next()))
        })?;
        Ok(Self { world, bus, panel, names, server, x, root, clear })
    }

    fn atom(&self, name: &str) -> Result<Atom> { Ok(self.x.intern_atom(false, name.as_bytes())?.reply()?.atom) }

    fn get(&self, item: &str, property: &str) -> Result<OwnedValue> {
        let reply = self.bus.call_method(Some(item), "/StatusNotifierItem", Some("org.freedesktop.DBus.Properties"), "Get", &(ITEM, property))?;
        Ok(reply.body().deserialize()?)
    }

    fn call(&self, item: &str, method: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Result<()> {
        self.bus.call_method(Some(item), "/StatusNotifierItem", Some(ITEM), method, body)?;
        Ok(())
    }

    fn picture(&self, item: &str) -> Result<(i32, i32, Vec<u8>)> {
        let all: Vec<(i32, i32, Vec<u8>)> = self.get(item, "IconPixmap")?.try_into()?;
        ensure!(all.len() == 1, "{} pictures", all.len());
        Ok(all.into_iter().next().unwrap())
    }

    fn events(&self) -> Result<Vec<String>> {
        // Everything on its way has arrived after this.
        self.x.get_input_focus()?.reply()?;
        let mut all = Vec::new();
        while let Some(event) = self.x.poll_for_event()? {
            if let Event::ButtonPress(e) | Event::ButtonRelease(e) = event {
                all.push(format!("{} button {} at {},{} on the screen {},{} sent {}", if e.response_type & 0x7f == 4 { "press" } else { "release" }, e.detail, e.event_x, e.event_y, e.root_x, e.root_y, e.response_type & 0x80 != 0));
            }
        }
        Ok(all)
    }
}

/// What a program puts into the tray.
#[derive(Clone, Debug)]
struct Icon {
    width: u16,
    height: u16,
    clear: bool,
    title: Option<(&'static str, &'static str)>,
    clicks: bool,
    shape: Option<(i16, i16)>,
    color: u32,
    drawing: u64,
}

impl Icon {
    fn new(r: &mut Random) -> Self {
        let size = |r: &mut Random| r.one(&[16, 22, 24, 32, 32, 31, 48, 273, 1]);
        let (width, height) = (size(r), size(r));
        Self {
            width,
            height,
            clear: r.below(2) == 0,
            title: r.one(&[None, Some(("WM_NAME", "Old program")), Some(("_NET_WM_NAME", "Grün ✓")), Some(("WM_NAME", "caf\u{e9}")), Some(("_NET_WM_NAME", ""))]),
            clicks: r.below(2) == 0,
            shape: r.one(&[None, None, Some((3, 5)), Some((9, 1))]).filter(|_| width > 9 && height > 9),
            color: r.one(&[0, 0xff_ffff, 0x33_6699]),
            drawing: r.below(1 << 60) + 1,
        }
    }

    /// Points in rows: a background with some things on it.
    fn points(&self, width: usize, height: usize) -> Vec<u8> {
        let mut r = Random(self.drawing);
        let mut points = vec![if self.clear { 0 } else { self.color }; width * height];
        for _ in 0..r.below(5) {
            // Often in a corner, because the corners decide what counts as background.
            let place = |r: &mut Random, size: usize| if r.below(2) == 0 { r.one(&[0, size - 1]) } else { r.below(size as u64) as usize };
            let (x, y, w, h) = (place(&mut r, width), place(&mut r, height), r.below(14) as usize, r.below(14) as usize);
            let color = if self.clear { r.below(1 << 32) as u32 } else { r.below(1 << 24) as u32 };
            for (i, p) in points.iter_mut().enumerate() {
                if (x..x + w).contains(&(i % width)) && (y..y + h).contains(&(i / width)) {
                    *p = color;
                }
            }
        }
        // Where KDE's doesn't see a picture, it doesn't look for the parts of a window either.
        if let Some((x, y)) = self.shape {
            for (i, p) in points.iter_mut().enumerate().filter(|(i, _)| (x as usize..x as usize + 3).contains(&(i % width)) && (y as usize..y as usize + 3).contains(&(i / width))) {
                *p = if self.clear { 0xff12_3456 } else { 0x12_3456 + i as u32 };
            }
        }
        points.iter().flat_map(|p| p.to_ne_bytes()).collect()
    }

    fn draw(&self, side: &Side, window: Window) -> Result<()> {
        let depth = if self.clear { 32 } else { 24 };
        let context = side.x.generate_id()?;
        side.x.create_gc(context, window, &CreateGCAux::new())?;
        let size = side.x.get_geometry(window)?.reply()?;
        side.x.put_image(ImageFormat::Z_PIXMAP, window, context, size.width, size.height, 0, 0, 0, depth, &self.points(size.width.into(), size.height.into()))?.check()?;
        side.x.free_gc(context)?;
        side.x.flush()?;
        Ok(())
    }

    fn dock(&self, side: &Side) -> Result<(Window, String)> {
        let x = &side.x;
        let window = x.generate_id()?;
        let mut looks = CreateWindowAux::new().background_pixel(if self.clear { 0 } else { self.color }).border_pixel(0);
        if self.clicks {
            looks = looks.event_mask(EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE);
        }
        let (depth, visual) = if self.clear { (32, side.clear) } else { (24, x.setup().roots[0].root_visual) };
        if self.clear {
            let colors = x.generate_id()?;
            x.create_colormap(ColormapAlloc::NONE, colors, side.root, visual)?.check()?;
            looks = looks.colormap(colors);
        }
        x.create_window(depth, window, side.root, 5, 5, self.width, self.height, 0, WindowClass::INPUT_OUTPUT, visual, &looks)?.check()?;
        if let Some((key, text)) = self.title {
            if key == "WM_NAME" {
                let latin: Vec<u8> = text.chars().map(|c| c as u8).collect();
                x.change_property8(PropMode::REPLACE, window, AtomEnum::WM_NAME, AtomEnum::STRING, &latin)?;
            } else {
                x.change_property8(PropMode::REPLACE, window, side.atom(key)?, side.atom("UTF8_STRING")?, text.as_bytes())?;
            }
        }
        if let Some((dx, dy)) = self.shape {
            let part = |x, y| Rectangle { x, y, width: 8, height: 8 };
            x.shape_rectangles(shape::SO::SET, shape::SK::BOUNDING, ClipOrdering::UNSORTED, window, 0, 0, &[part(dx + 4, dy + 6), part(dx, dy)])?.check()?;
        }
        let owner = x.get_selection_owner(side.atom("_NET_SYSTEM_TRAY_S0")?)?.reply()?.owner;
        let count = side.names.lock().unwrap().len();
        x.send_event(false, owner, EventMask::NO_EVENT, ClientMessageEvent::new(32, owner, side.atom("_NET_SYSTEM_TRAY_OPCODE")?, [0, 0, window, 0, 0]))?.check()?;
        let item = wait("an icon in the panel", || Ok(side.names.lock().unwrap().get(count).cloned()))?;
        // It gets another size after this, and loses its picture then.
        thread::sleep(Duration::from_millis(100));
        self.draw(side, window)?;
        Ok((window, item))
    }
}

/// Colors may differ a little where they are nearly transparent, because KDE's are converted back and forth.
fn same_picture(a: &(i32, i32, Vec<u8>), b: &(i32, i32, Vec<u8>)) -> bool {
    let close = |a: &[u8], b: &[u8]| a[0] == b[0] && (a[0] == 0 || a[1..].iter().zip(&b[1..]).all(|(x, y)| u32::from(x.abs_diff(*y)) <= 255 / u32::from(a[0]) + 1));
    a.0 == b.0 && a.1 == b.1 && a.2.len() == b.2.len() && a.2.chunks(4).zip(b.2.chunks(4)).all(|(a, b)| close(a, b))
}

fn both<T>(sides: &[Side; 2], mut work: impl FnMut(&Side, usize) -> Result<T>) -> Result<[T; 2]> { Ok([work(&sides[0], 0).context("KDE's")?, work(&sides[1], 1).context("ours")?]) }

fn one_computer(seed: u64) -> Result<u32> {
    let mut r = Random(seed);
    let session = r.one(&["x11", "wayland"]);
    let sides = [Side::start(PROGRAMS[0], session)?, Side::start(PROGRAMS[1], session)?];
    let mut count = 0;
    for _ in 0..8 {
        let mut icon = Icon::new(&mut r);
        let at = |e: anyhow::Error| e.context(format!("computer {seed}, {session}, {icon:?}"));
        let docked = both(&sides, |s, _| icon.dock(s)).map_err(at)?;
        thread::sleep(Duration::from_millis(900));
        let plain = |s: &Side, i: usize, property: &str| -> Result<String> { Ok(format!("{:?}", s.get(&docked[i].1, property)?).replace(&docked[i].0.to_string(), "WINDOW")) };
        for property in ["Category", "Id", "Title", "Status", "WindowId", "ItemIsMenu"] {
            let [a, b] = both(&sides, |s, i| plain(s, i, property)).map_err(at)?;
            ensure!(a == b, "computer {seed}, {icon:?}, {property}:\n  KDE  {a}\n  ours {b}");
        }
        let check = |icon: &Icon, what: &str| -> Result<()> {
            let [a, b] = both(&sides, |s, i| s.picture(&docked[i].1))?;
            ensure!(same_picture(&a, &b), "computer {seed}, {what}, {icon:?}:\n  KDE  {:?}\n  ours {:?}", (a.0, a.1, &a.2[..a.2.len().min(400)]), (b.0, b.1, &b.2[..b.2.len().min(400)]));
            Ok(())
        };
        check(&icon, "new icon")?;
        // Without the wish to get clicks, the real mouse is used. Then we still want to see where it goes.
        both(&sides, |s, i| Ok(s.x.change_window_attributes(docked[i].0, &ChangeWindowAttributesAux::new().event_mask(EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE))?.check()?))?;
        for _ in 0..4 {
            let (x, y) = (r.below(500) as i32 + 40, r.below(400) as i32 + 40);
            let method = r.one(&["Activate", "SecondaryActivate", "ContextMenu", "Scroll"]);
            let (delta, way) = (r.one(&[120, -120]), r.one(&["vertical", "Horizontal"]));
            let [a, b] = both(&sides, |s, i| {
                s.events()?;
                s.x.warp_pointer(x11rb::NONE, s.root, 0, 0, 0, 0, x as i16, y as i16)?.check()?;
                if method == "Scroll" { s.call(&docked[i].1, method, &(delta, way))? } else { s.call(&docked[i].1, method, &(x, y))? }
                thread::sleep(Duration::from_millis(60));
                let events = s.events()?;
                thread::sleep(Duration::from_millis(330));
                // Afterwards the mouse goes through again.
                let mut under = s.root;
                let mut path = 0;
                while let Some(child) = Some(s.x.query_pointer(under)?.reply()?.child).filter(|c| *c != 0) {
                    (under, path) = (child, path + 1);
                }
                Ok((events, path))
            })?;
            // On Wayland, KDE's forgets to send this until something else happens.
            ensure!(a.0 == b.0 && b.1 == 0 && (a.1 == 0 || session == "wayland"), "computer {seed}, {session}, {method} at {x},{y} {delta} {way}, {icon:?}:\n  KDE  {a:?}\n  ours {b:?}");
            count += a.0.len() as u32;
        }
        // Another drawing, and another size.
        for size in [None, Some(r.one(&[(24, 24), (64, 20), (32, 32)]))] {
            icon.drawing = r.below(1 << 60) + 1;
            let sizes = both(&sides, |s, i| {
                if let Some((w, h)) = size {
                    s.x.configure_window(docked[i].0, &ConfigureWindowAux::new().width(w).height(h).x(9))?.check()?;
                    thread::sleep(Duration::from_millis(50));
                }
                icon.draw(s, docked[i].0)?;
                let g = s.x.get_geometry(docked[i].0)?.reply()?;
                Ok((g.x, g.y, g.width, g.height))
            })?;
            ensure!(sizes[0] == sizes[1], "computer {seed}, size {size:?}, {icon:?}: {sizes:?}");
            thread::sleep(Duration::from_millis(150));
            check(&icon, "another drawing")?;
        }
        // The panel starts again, or the program takes its icon back.
        let destroy = r.below(2) == 0;
        both(&sides, |s, i| {
            if destroy { s.x.destroy_window(docked[i].0)?.check()? } else { s.x.unmap_window(docked[i].0)?.check()? }
            wait("the icon to go", || Ok(s.bus.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "NameHasOwner", &&*docked[i].1)?.body().deserialize::<bool>().ok().filter(|there| !there)))
        })?;
    }
    Ok(count)
}

#[test]
#[ignore = "needs KDE's helper"]
fn same_icons() -> Result<()> {
    let results: Vec<Result<u32>> = thread::scope(|s| {
        let all: Vec<_> = (1..=12).map(|i| s.spawn(move || one_computer(i * 7919))).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let mut events = 0;
    let mut wrong = 0;
    for result in results {
        match result {
            Ok(n) => events += n,
            Err(e) => {
                println!("{e:#}\n");
                wrong += 1;
            }
        }
    }
    ensure!(wrong == 0, "{wrong} computers are different");
    println!("12 computers with 8 icons each, {events} mouse events, all the same");
    Ok(())
}

#[test]
#[ignore = "needs KDE's helper"]
fn panel_and_other_trays() -> Result<()> {
    let mut sides = [Side::start(PROGRAMS[0], "x11")?, Side::start(PROGRAMS[1], "x11")?];
    let mut r = Random(4);
    let icons: Vec<Icon> = (0..3).map(|_| Icon::new(&mut r)).collect();
    let docked = both(&sides, |s, _| icons.iter().map(|i| i.dock(s)).collect::<Result<Vec<_>>>())?;
    // KDE's says that there is one picture, but sends a list of them.
    let lists = both(&sides, |s, i| Ok(interface(&s.bus, &docked[i][0].1, "/StatusNotifierItem")?.into_iter().map(|l| l.replace(" (iiay)", " a(iiay)")).collect::<Vec<_>>()))?;
    ensure!(lists[0] == lists[1], "{lists:#?}");
    // All icons come again when the panel does.
    for side in &mut sides {
        side.panel.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "ReleaseName", &"org.kde.StatusNotifierWatcher")?;
        side.names.lock().unwrap().clear();
        side.panel = panel(&side.world, &side.names)?;
        let names = side.names.clone();
        wait("the icons to come back", || Ok((names.lock().unwrap().len() == 3).then_some(())))?;
    }
    // A second one doesn't stay, and neither does one that lost the tray to another program.
    for (side, program) in sides.iter_mut().zip(PROGRAMS) {
        let mut second = side.world.command(program).stderr(Stdio::null()).spawn()?;
        wait("the second one to end", || Ok(second.try_wait()?))?;
        ensure!(side.world.running(), "the first one ended");
        let window = side.x.generate_id()?;
        side.x.create_window(0, window, side.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())?.check()?;
        side.x.set_selection_owner(window, side.atom("_NET_SYSTEM_TRAY_S0")?, x11rb::CURRENT_TIME)?.check()?;
        let world = &mut side.world;
        wait("it to end", || Ok((!world.running()).then_some(())))?;
        // The programs' windows survive. KDE's takes them with it.
        if program == PROGRAMS[1] {
            for (window, _) in &docked[1] {
                ensure!(side.x.query_tree(*window)?.reply()?.parent == side.root, "a window went with it");
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "needs KDE's helper"]
fn cost() -> Result<()> {
    let sides = [Side::start(PROGRAMS[0], "x11")?, Side::start(PROGRAMS[1], "x11")?];
    let mut r = Random(9);
    let icons: Vec<Icon> = (0..6).map(|_| Icon::new(&mut r)).collect();
    both(&sides, |s, _| icons.iter().try_for_each(|i| i.dock(s).map(drop)))?;
    thread::sleep(Duration::from_secs(1));
    for (side, who) in sides.iter().zip(["KDE's", "ours"]) {
        let (own, all, time) = side.world.cost()?;
        println!("{who}: {own} kB of its own, {all} kB in all, {time} ms");
    }
    Ok(())
}
