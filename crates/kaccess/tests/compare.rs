// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our beeps next to those of KDE's kaccess. Only for tests/services/compare.sh, which sets everything up.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::xkb::{ConnectionExt as _, ID};
use x11rb::protocol::xproto::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use zbus::blocking::{Connection, connection};
use zbus::interface;

const PROGRAMS: [&str; 2] = ["/usr/bin/kaccess", "/work/target/release/saphirre-kaccess"];

struct Effect(Arc<AtomicUsize>);

#[interface(name = "org.kde.KWin.Effect.SystemBell1")]
impl Effect {
    #[zbus(name = "triggerWindow")]
    fn trigger_window(&self) { self.0.fetch_add(1, Ordering::Relaxed); }

    #[zbus(name = "triggerScreen")]
    fn trigger_screen(&self) { self.0.fetch_add(1000, Ordering::Relaxed); }
}

struct Side {
    world: World,
    rings: Arc<AtomicUsize>,
    x: RustConnection,
    root: u32,
    server: Child,
    _bus: Connection,
    _kwin: Connection,
}

impl Drop for Side {
    fn drop(&mut self) {
        self.world.stop();
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

impl Side {
    fn start(program: &str) -> Result<Self> {
        let mut world = World::new("UTC")?;
        let mut server = Command::new("Xvfb").args(["-displayfd", "1", "-nolisten", "tcp", "-noreset"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let mut number = String::new();
        BufReader::new(server.stdout.take().context("no output")?).read_line(&mut number)?;
        let display = format!(":{}", number.trim());
        let (x, screen) = x11rb::connect(Some(&display))?;
        let root = x.setup().roots[screen].root;
        x.xkb_use_extension(1, 0)?.reply()?;
        world.variables = vec![("DISPLAY".into(), display)];
        let rings = Arc::<AtomicUsize>::default();
        let kwin = connection::Builder::address(&*world.session.address)?.serve_at("/org/kde/KWin/Effect/SystemBell1", Effect(rings.clone()))?.name("org.kde.KWin")?.build()?;
        let bus = world.start(program, "org.kde.kaccess")?;
        let side = Self { world, rings, x, root, server, _bus: bus, _kwin: kwin };
        // It listens as soon as the server is silent.
        let start = Instant::now();
        while side.controls()? & 1 << 9 != 0 {
            ensure!(start.elapsed() < Duration::from_secs(10), "{program} doesn't take over the bell");
            thread::sleep(Duration::from_millis(20));
        }
        thread::sleep(Duration::from_millis(200));
        Ok(side)
    }

    fn controls(&self) -> Result<u32> { Ok(self.x.xkb_get_controls(u16::from(ID::USE_CORE_KBD))?.reply()?.enabled_controls.into()) }

    /// What the server does by itself, apart from the bell.
    fn about(&self) -> Result<String> {
        let c = self.x.xkb_get_controls(u16::from(ID::USE_CORE_KBD))?.reply()?;
        Ok(format!("{:?} {} {} {} {:?}", c.enabled_controls, c.repeat_delay, c.repeat_interval, c.slow_keys_delay, c.per_key_repeat))
    }
}

#[test]
#[ignore = "needs KDE's program"]
fn same_beeps() -> Result<()> {
    let sides = [Side::start(PROGRAMS[0]).context("KDE's")?, Side::start(PROGRAMS[1]).context("ours")?];
    let mut r = Random(99);
    for n in 0..300 {
        let (kind, percent, window) = (r.below(4), r.range(-100., 100.) as i8, r.below(2) == 0);
        for side in &sides {
            let window = if window { side.root } else { 0 };
            match kind {
                0 | 1 => side.x.bell(percent)?.check()?,
                // Only a word about it, or a beep in spite of everything.
                k => side.x.xkb_bell(u16::from(ID::USE_CORE_KBD), 0x300, 0x400, percent, k == 3, k == 2, 440, 100, 0, window)?.check()?,
            }
        }
        if r.below(8) == 0 {
            thread::sleep(Duration::from_millis(150));
            let [theirs, ours] = [0, 1].map(|i| sides[i].rings.load(Ordering::Relaxed));
            ensure!(theirs == ours, "after {n} beeps: {theirs}, ours {ours}");
        }
    }
    thread::sleep(Duration::from_millis(400));
    let [theirs, ours] = [0, 1].map(|i| sides[i].rings.load(Ordering::Relaxed));
    println!("300 beeps: {theirs} for the window manager, ours {ours}");
    ensure!(theirs == ours && theirs > 100, "not the same");
    ensure!(sides[0].about()? == sides[1].about()?, "keyboard: {}, ours {}", sides[0].about()?, sides[1].about()?);
    for (side, who) in sides.iter().zip(["KDE's", "ours"]) {
        let (own, with_libraries, time) = side.world.cost()?;
        println!("{who}: {own} kB of its own, {with_libraries} kB with libraries, {time} ms on the processor");
    }
    Ok(())
}

/// Without its X server it ends with an error, so that systemd starts it again with the next one. As KDE's.
#[test]
#[ignore = "needs KDE's program"]
fn ends_with_its_server() -> Result<()> {
    for program in PROGRAMS {
        let mut side = Side::start(program)?;
        side.server.kill()?;
        let start = Instant::now();
        while side.world.running() {
            ensure!(start.elapsed() < Duration::from_secs(10), "{program} goes on");
            thread::sleep(Duration::from_millis(20));
        }
        let end = side.world.end();
        ensure!(end.contains("256"), "{program} ends with {end}");
    }
    Ok(())
}
