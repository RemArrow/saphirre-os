// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keys for the volume. Both programs have a sound server of their own, with made-up speakers and microphones.
use super::media::Manager;
use super::{Log, PROGRAMS, begin_with, world_with};
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World, interface};
use std::fs;
use std::process::{Child, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, connection};
use zbus::interface;

const DAEMON: &str = "org.kde.kded6";
const PATH: &str = "/modules/audioshortcutsservice";
const ONLY: [&str; 2] = ["statusnotifierwatcher", "audioshortcutsservice"];
/// The last one comes and goes.
const SINKS: [&str; 4] = ["speakers", "headphones", "tv", "extra"];
const SOURCES: [&str; 2] = ["mic", "webcam"];

struct Screen(Log);

#[interface(name = "org.kde.osdService")]
impl Screen {
    #[zbus(name = "volumeChanged")]
    fn volume(&self, percent: i32, most: i32) { self.0.lock().expect("log").push(format!("volume {percent} of {most}")); }
    #[zbus(name = "microphoneVolumeChanged")]
    fn microphone(&self, percent: i32) { self.0.lock().expect("log").push(format!("microphone {percent}")); }
    #[zbus(name = "showText")]
    fn text(&self, icon: &str, text: &str) { self.0.lock().expect("log").push(format!("{icon}: {text}")); }
    #[zbus(name = "hide")]
    fn hide(&self) { self.0.lock().expect("log").push("hide".into()); }
}

struct Stage {
    world: World,
    bus: Connection,
    manager: Connection,
    registered: Log,
    screen: Log,
    _screen: Connection,
    servers: Vec<Child>,
    listeners: Vec<(&'static str, Child)>,
}

impl Drop for Stage {
    fn drop(&mut self) {
        for p in self.listeners.iter_mut().map(|(_, p)| p).chain(self.servers.iter_mut().rev()) {
            let _ = p.kill();
            let _ = p.wait();
        }
    }
}

fn servers(world: &World) -> Result<Vec<Child>> {
    let mut all = Vec::new();
    for (name, file) in [("pipewire", "run/pipewire-0"), ("wireplumber", ""), ("pipewire-pulse", "run/pulse/native")] {
        let mut command = world.command(name);
        // They need the real time.
        command.env_remove("LD_PRELOAD").stdin(Stdio::null()).stdout(Stdio::null()).stderr(fs::File::create(world.folder.join(format!("log-{name}")))?);
        all.push(command.spawn().with_context(|| name)?);
        let start = Instant::now();
        while !file.is_empty() && !world.folder.join(file).exists() {
            ensure!(start.elapsed() < Duration::from_secs(5), "{name} doesn't start: {}", world.read(&format!("log-{name}")).unwrap_or_default());
            thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(all)
}

fn control(world: &World, args: &[&str]) -> Result<String> {
    let out = world.command("pactl").env("LC_ALL", "C").env_remove("LD_PRELOAD").args(args).output()?;
    ensure!(out.status.success(), "pactl {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn devices(world: &World) -> Result<()> {
    for (name, form) in SINKS[..3].iter().zip(["speaker", "headphone", ""]) {
        control(world, &["load-module", "module-null-sink", &format!("sink_name={name}"), &format!("sink_properties=device.description=The_{name} device.form_factor={form}")])?;
    }
    for name in SOURCES {
        control(world, &["load-module", "module-null-sink", "media.class=Audio/Source/Virtual", &format!("sink_name={name}"), &format!("sink_properties=device.description=The_{name}")])?;
    }
    control(world, &["set-default-sink", SINKS[0]])?;
    control(world, &["set-default-source", SOURCES[0]])?;
    Ok(())
}

impl Stage {
    fn new(program: &str, settings: &str) -> Result<Self> {
        let mut world = world_with(program, &ONLY)?;
        fs::create_dir_all(world.folder.join("run"))?;
        world.variables.push(("XDG_RUNTIME_DIR".into(), world.folder.join("run").to_string_lossy().into_owned()));
        world.write("config/plasmaparc", settings)?;
        let (registered, screen) = (Log::default(), Log::default());
        let on = |name: &str| connection::Builder::address(&*world.session.address)?.name(name.to_owned());
        let manager = on("org.kde.kglobalaccel")?.serve_at("/kglobalaccel", Manager(registered.clone()))?.build()?;
        let shell = on("org.kde.plasmashell")?.serve_at("/org/kde/osdService", Screen(screen.clone()))?.build()?;
        let servers = servers(&world)?;
        devices(&world)?;
        let bus = begin_with(&mut world, program, &ONLY)?;
        let stage = Self { world, bus, manager, registered, screen, _screen: shell, servers, listeners: Vec::new() };
        stage.wait_for(true)?;
        Ok(stage)
    }

    fn property(&self, name: &str) -> Result<bool> {
        let reply = self.bus.call_method(Some(DAEMON), PATH, Some("org.freedesktop.DBus.Properties"), "Get", &("org.kde.plasma.audioshortcuts", name))?;
        Ok(reply.body().deserialize::<zbus::zvariant::OwnedValue>()?.try_into()?)
    }

    fn wait_for(&self, connected: bool) -> Result<()> {
        let start = Instant::now();
        while self.property("contextConnected")? != connected {
            ensure!(start.elapsed() < Duration::from_secs(20), "connected is not {connected}: {}", self.world.read("log").unwrap_or_default());
            thread::sleep(Duration::from_millis(20));
        }
        thread::sleep(Duration::from_millis(400));
        Ok(())
    }

    fn press(&self, signal: &str, key: &str) -> Result<()> { Ok(self.manager.emit_signal(None::<&str>, "/component/kmix", "org.kde.kglobalaccel.Component", signal, &("kmix", key, 0_i64))?) }

    /// Each device with its volumes, and the settings
    fn state(&self) -> Result<String> {
        let mut out = String::new();
        for (kind, names) in [("sink", &SINKS[..]), ("source", &SOURCES)] {
            out += &control(&self.world, &[&format!("get-default-{kind}")])?;
            for name in names {
                let volume = control(&self.world, &[&format!("get-{kind}-volume"), name]).unwrap_or_default();
                let muted = control(&self.world, &[&format!("get-{kind}-mute"), name]).unwrap_or_default();
                out += &format!("{name}: {} {muted}", volume.lines().next().unwrap_or_default());
            }
        }
        Ok(out + &self.world.read("config/plasmaparc").unwrap_or_default())
    }

    /// What was shown. Of several volumes in a row only the last: KDE's shows the old one again in between.
    fn shown(&self) -> Vec<String> {
        let mut all = std::mem::take(&mut *self.screen.lock().expect("log"));
        all.reverse();
        all.dedup_by(|a, b| a == b || ["volume ", "microphone "].iter().any(|kind| a.starts_with(kind) && b.starts_with(kind)));
        all.reverse();
        all
    }

    fn listen(&mut self, to: &'static str) -> Result<()> {
        let mut command = self.world.command("parec");
        command.env_remove("LD_PRELOAD").args(["-d", to]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        self.listeners.push((to, command.spawn()?));
        Ok(())
    }

    fn stop_listening(&mut self) {
        for (_, mut child) in self.listeners.drain(..) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn compare(stages: &[Stage; 2], what: &str) -> Result<usize> {
    let start = Instant::now();
    loop {
        thread::sleep(Duration::from_millis(60));
        let [theirs, ours] = [stages[0].state()?, stages[1].state()?];
        if theirs == ours {
            break;
        }
        ensure!(start.elapsed() < Duration::from_secs(3), "{what}\nKDE's:\n{theirs}\nours:\n{ours}\n{}", stages[1].world.read("log").unwrap_or_default());
    }
    thread::sleep(Duration::from_millis(60));
    let [theirs, ours] = [stages[0].shown(), stages[1].shown()];
    // KDE's leaves the old volume of a microphone on the screen if it was muted.
    let now = control(&stages[1].world, &["get-source-volume", "@DEFAULT_SOURCE@"])?;
    let percent = now.split_whitespace().find_map(|w| w.strip_suffix('%')).unwrap_or_default();
    let is_right = theirs.len() == ours.len() && theirs.iter().zip(&ours).all(|(t, o)| t == o || t.starts_with("microphone") && *o == format!("microphone {percent}"));
    ensure!(is_right, "{what}\nKDE's: {theirs:#?}\nours: {ours:#?}");
    Ok(ours.len())
}

/// The real one needs a screen. This one also has the server keep the sound.
const PLAYER: &str = "#!/bin/sh\necho \"$@\" >> \"$HOME/played\"\nexec pactl upload-sample /usr/share/sounds/ocean/stereo/audio-volume-change.oga audio-volume-change\n";

fn run(settings: &str, seed: u64, steps: usize) -> Result<usize> {
    let mut stages = [Stage::new(PROGRAMS[0], settings)?, Stage::new(PROGRAMS[1], settings)?];
    let [theirs, ours] = [&stages[0], &stages[1]].map(|s| s.registered.lock().expect("log").clone());
    let sorted = |mut all: Vec<String>| {
        // KDE's scripts for new versions also do something with keys, for as long as they take.
        all.retain(|l| l.contains("\"kmix\""));
        all.sort();
        all.dedup();
        all
    };
    let (theirs, ours) = (sorted(theirs), sorted(ours));
    ensure!(theirs == ours, "keys\n{theirs:#?}\n{ours:#?}");
    let [theirs, ours] = [&stages[0], &stages[1]].map(|s| interface(&s.bus, DAEMON, PATH).map(|all| all.into_iter().filter(|l| l.starts_with("org.kde") && !l.contains("signal")).collect::<Vec<_>>()));
    let (theirs, ours) = (theirs?, ours?);
    ensure!(theirs == ours, "{theirs:#?}\n{ours:#?}");
    let mut r = Random(seed);
    let mut shown = compare(&stages, "at the start")?;
    let mut talks = false;
    for step in 0..steps {
        let (sink, source) = (r.one(&SINKS), r.one(&SOURCES));
        let (percent, on) = (format!("{}%", r.below(130)), r.one(&["0", "1"]));
        // Not while it is the default: which one follows depends on the server.
        let extra_goes = control(&stages[1].world, &["list", "short", "sinks"])?.contains("extra");
        let what: (&str, Vec<&str>) = match r.below(18) {
            0..=3 => ("press", vec![r.one(&["increase_volume", "decrease_volume", "increase_volume_small", "decrease_volume_small"])]),
            4 => ("press", vec![r.one(&["increase_microphone_volume", "decrease_microphone_volume"])]),
            5 | 6 => ("press", vec!["mute"]),
            7 | 8 => ("press", vec!["mic_mute"]),
            9 => ("talk", vec![]),
            10 => ("pactl", vec!["set-sink-volume", sink, &percent, "40%"]),
            11 => ("pactl", vec!["set-source-volume", source, &percent]),
            12 => ("pactl", vec!["set-sink-mute", sink, on]),
            13 => ("pactl", vec!["set-source-mute", source, on]),
            14 if sink != "extra" => ("pactl", vec!["set-default-sink", sink]),
            15 | 16 if extra_goes => ("pactl", vec!["unload-module", "extra"]),
            15 | 16 => ("pactl", vec!["load-module", "module-null-sink", "sink_name=extra"]),
            _ => ("listen", vec![source]),
        };
        talks ^= what.0 == "talk";
        for stage in &mut stages {
            match what.0 {
                "press" => stage.press("globalShortcutPressed", what.1[0])?,
                "talk" => stage.press(if talks { "globalShortcutPressed" } else { "globalShortcutReleased" }, "push_to_talk")?,
                "pactl" if what.1[0] == "unload-module" => {
                    let modules = control(&stage.world, &["list", "short", "modules"])?;
                    let number = modules.lines().find(|l| l.contains("sink_name=extra")).and_then(|l| l.split('\t').next()).context("no extra")?;
                    control(&stage.world, &["unload-module", number])?;
                }
                // It may be the one that isn't there.
                "pactl" => _ = control(&stage.world, &what.1),
                _ if stage.listeners.is_empty() => stage.listen(source)?,
                _ => stage.stop_listening(),
            }
        }
        shown += compare(&stages, &format!("{step}: {what:?}"))?;
    }
    for stage in &mut stages {
        ensure!(stage.world.running(), "{}", stage.world.end());
    }
    // One file for all the sounds, and only if they are wanted.
    let played = stages[1].world.read("home/played").unwrap_or_default();
    let line = "--id audio-volume-change --cache-control permanent --property media.role=alert --property canberra.xdg-theme.name=ocean\n";
    ensure!(played == if settings.contains("AudioFeedback=false") { "" } else { line }, "{played}");
    println!("{steps} steps, {shown} shown, 0 differ, {settings:?}");
    Ok(shown)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_volume() -> Result<()> {
    let settings = ["", "[General]\nVolumeStep=3\nRaiseMaximumVolume=true\nAudioFeedback=false\n", "[General]\nVolumeOsd=false\nMuteOsd=false\nMicrophoneSensitivityOsd=false\nPushToTalkOsd=false\nDefaultOutputDeviceOsd=false\n"];
    fs::write("/usr/bin/canberra-gtk-play", PLAYER)?;
    let mut shown = 0;
    for (settings, seed) in settings.into_iter().zip(1..) {
        shown += run(settings, seed, if seed == 1 { 90 } else { 40 })?;
    }
    ensure!(shown > 60, "too little happened");
    Ok(())
}

/// The server ends and comes back. What was heard is what the volume window sees.
fn server(program: &str) -> Result<()> {
    let mut stage = Stage::new(program, "[General]\nAudioFeedback=false\n")?;
    let changes = super::listen(&stage.bus, zbus::MatchRule::builder().path(PATH)?.build(), |m| format!("{:?}", m.body().deserialize::<(String, std::collections::BTreeMap<String, zbus::zvariant::OwnedValue>, Vec<String>)>().map(|(_, all, _)| all.into_iter().map(|(k, v)| format!("{k} {:?}", bool::try_from(v))).collect::<Vec<_>>())))?;
    let mut pulse = stage.servers.pop().context("no server")?;
    pulse.kill()?;
    pulse.wait()?;
    stage.wait_for(false)?;
    ensure!(stage.property("contextAutoConnecting")?, "{program} doesn't try again");
    stage.press("globalShortcutPressed", "increase_volume")?;
    let start = Instant::now();
    stage.servers.extend(servers_again(&stage.world)?);
    stage.wait_for(true)?;
    let time = start.elapsed();
    ensure!(!stage.property("contextAutoConnecting")?, "{program} still tries");
    stage.shown();
    control(&stage.world, &["set-sink-volume", "@DEFAULT_SINK@", "40%"])?;
    thread::sleep(Duration::from_millis(200));
    stage.press("globalShortcutPressed", "increase_volume")?;
    thread::sleep(Duration::from_millis(200));
    ensure!(stage.shown() == ["volume 45 of 100"], "{program}: the keys do nothing");
    // The button in the volume window
    stage.bus.call_method(Some(DAEMON), PATH, Some("org.kde.plasma.audioshortcuts"), "reconnectContext", &())?;
    stage.wait_for(true)?;
    stage.press("globalShortcutPressed", "increase_volume")?;
    thread::sleep(Duration::from_millis(200));
    ensure!(stage.shown() == ["volume 50 of 100"], "{program}: the keys do nothing after a new connection");
    println!("{program}: back after {time:.1?}, {:?}", changes.lock().expect("changes"));
    Ok(())
}

fn servers_again(world: &World) -> Result<Vec<Child>> {
    let mut command = world.command("pipewire-pulse");
    Ok(vec![command.env_remove("LD_PRELOAD").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?])
}

#[test]
#[ignore = "needs KDE's program"]
fn same_server() -> Result<()> {
    thread::scope(|s| PROGRAMS.map(|p| s.spawn(move || server(p))).into_iter().try_for_each(|t| t.join().expect("side")))?;
    // KDE's confuses new microphones with speakers.
    let stage = Stage::new(PROGRAMS[1], "[General]\nAudioFeedback=false\n")?;
    stage.press("globalShortcutPressed", "mic_mute")?;
    thread::sleep(Duration::from_millis(200));
    control(&stage.world, &["load-module", "module-null-sink", "media.class=Audio/Source/Virtual", "sink_name=new"])?;
    thread::sleep(Duration::from_millis(300));
    ensure!(control(&stage.world, &["get-source-mute", "new"])? == "Mute: yes\n", "the new one can be heard");
    stage.press("globalShortcutPressed", "mic_mute")?;
    thread::sleep(Duration::from_millis(300));
    ensure!(control(&stage.world, &["get-source-mute", "new"])? == "Mute: no\n", "the new one stays muted");
    Ok(())
}

#[test]
#[ignore = "needs a private sound server"]
fn quick_keys() -> Result<()> {
    let mut stage = Stage::new(PROGRAMS[1], "[General]\nAudioFeedback=false\n")?;
    control(&stage.world, &["set-sink-volume", "@DEFAULT_SINK@", "50%"])?;
    stage.press("globalShortcutPressed", "mic_mute")?;
    thread::sleep(Duration::from_millis(300));
    for _ in 0..2 {
        stage.press("globalShortcutPressed", "increase_volume")?;
    }
    // PipeWire forgets the second one of two quick changes, now and then.
    for _ in 0..5 {
        stage.press("globalShortcutPressed", "push_to_talk")?;
        stage.press("globalShortcutReleased", "push_to_talk")?;
        thread::sleep(Duration::from_millis(400));
        ensure!(control(&stage.world, &["get-source-mute", "mic"])? == "Mute: yes\n", "the microphone stays on");
    }
    ensure!(control(&stage.world, &["get-sink-volume", "@DEFAULT_SINK@"])?.contains("60%"), "it has missed a key");
    stage.press("globalShortcutPressed", "push_to_talk")?;
    thread::sleep(Duration::from_millis(300));
    let mut pulse = stage.servers.pop().context("no server")?;
    pulse.kill()?;
    pulse.wait()?;
    stage.wait_for(false)?;
    stage.press("globalShortcutReleased", "push_to_talk")?;
    stage.servers.extend(servers_again(&stage.world)?);
    stage.wait_for(true)?;
    thread::sleep(Duration::from_millis(300));
    ensure!(stage.world.read("config/plasmaparc").is_some_and(|t| t.contains("GlobalMuteSources=true")), "the microphone is on with the next server: {:?}", stage.world.read("config/plasmaparc"));
    Ok(())
}
