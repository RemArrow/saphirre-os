// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Screens and things with USB, plugged in and pulled out. The test says what otherwise udev and the compositor do.
use super::questions::{MESSAGES, Panel, answer};
use super::stage::{Screen, Stage};
use super::{Log, PROGRAMS, begin_with, world_with};
use anyhow::{Context, Result, ensure};
use rustix::net::netlink::{KOBJECT_UEVENT, SocketAddrNetlink};
use rustix::net::{AddressFamily, SendFlags, SocketType, sendto, socket};
use rustix::thread::{UnshareFlags, unshare_unsafe};
use saphirre_kde::testing::{Random, World};
use std::fs;
use std::os::fd::OwnedFd;
use std::process::Command;
use std::thread;
use std::time::Duration;
use zbus::blocking::{Connection, connection};

const ONLY: [&str; 2] = ["statusnotifierwatcher", "devicenotifications"];
/// Something in here is always there, and can be covered.
const DEVICES: &str = "/sys/devices/software";

struct Device {
    name: &'static str,
    /// What udev knows
    properties: &'static str,
    files: &'static [(&'static str, &'static str)],
    kind: &'static str,
}

const ALL: [Device; 7] = [
    Device { name: "1-1", properties: "ID_VENDOR=Sand&Co\0ID_MODEL_ENC=Fast\\x20<Stick>\\x20\0ID_MODEL=no\0", files: &[("removable", "removable\n")], kind: "usb_device" },
    Device { name: "1-2", properties: "ID_VENDOR_FROM_DATABASE=no\0", files: &[("removable", "removable\n"), ("manufacturer", "Maker \"A\"\n"), ("product", "Grüne Maus\n")], kind: "usb_device" },
    Device { name: "1-3", properties: "ID_VENDOR=Generic\0ID_MODEL=Generic\0", files: &[("removable", "removable\n")], kind: "usb_device" },
    Device { name: "1-4", properties: "ID_VENDOR_ENC=a\\xc3\\xbcb\\\\c\\q\0", files: &[("removable", "removable\n")], kind: "usb_device" },
    Device { name: "1-5", properties: "ID_MODEL=Camera\0", files: &[("removable", "fixed\n")], kind: "usb_device" },
    Device { name: "1-6", properties: "ID_MODEL=Unknown\0", files: &[], kind: "usb_device" },
    Device { name: "1-1:1.0", properties: "ID_MODEL=Part\0", files: &[("removable", "removable\n")], kind: "usb_interface" },
];

/// How libudev finds messages about a kind of device
fn hash(text: &str) -> u32 {
    const M: u32 = 0x5bd1_e995;
    let mut h = text.len() as u32;
    let (words, rest) = text.as_bytes().as_chunks::<4>();
    for word in words {
        let k = u32::from_le_bytes(*word).wrapping_mul(M);
        h = h.wrapping_mul(M) ^ (k ^ k >> 24).wrapping_mul(M);
    }
    if !rest.is_empty() {
        h = (h ^ rest.iter().rev().fold(0, |all, b| all << 8 | u32::from(*b))).wrapping_mul(M);
    }
    h = (h ^ h >> 13).wrapping_mul(M);
    h ^ h >> 15
}

fn tell(socket: &OwnedFd, device: &Device, action: &str, number: usize) -> Result<()> {
    let path = DEVICES.trim_start_matches("/sys");
    let text = format!("ACTION={action}\0DEVPATH={path}/{}\0SUBSYSTEM=usb\0DEVTYPE={}\0SEQNUM={number}\0{}", device.name, device.kind, device.properties);
    let mut message = b"libudev\0\xfe\xed\xca\xfe".to_vec();
    for value in [40, 40, text.len() as u32, hash("usb").to_be(), hash(device.kind).to_be(), 0, 0] {
        message.extend(value.to_ne_bytes());
    }
    message.extend(text.as_bytes());
    // Nobody may be listening yet.
    match sendto(socket, &message, SendFlags::empty(), &SocketAddrNetlink::new(0, 2)) {
        Ok(_) | Err(rustix::io::Errno::CONNREFUSED) => Ok(()),
        Err(e) => Err(e).context("can't speak for udev"),
    }
}

struct Side {
    world: World,
    stage: Stage,
    log: Log,
    bus: Connection,
    panel: Connection,
}

fn side(program: &str, internal: bool) -> Result<Side> {
    let mut world = world_with(program, &ONLY)?;
    let socket = world.folder.join("wayland");
    let screens = if internal { vec![Screen::new("eDP-1", 1, 5000), Screen::new("DP-9", 2, 5000)] } else { vec![Screen::new("HDMI-A-1", 1, 5000)] };
    let stage = Stage::open(&socket, screens)?;
    world.variables.retain(|(k, _)| k != "QT_QPA_PLATFORM");
    world.variables.extend([("QT_QPA_PLATFORM", "wayland"), ("WAYLAND_DISPLAY", &*socket.to_string_lossy())].map(|(k, v)| (k.to_owned(), v.to_owned())));
    let log = Log::default();
    let panel = connection::Builder::address(&*world.session.address)?.name("org.freedesktop.Notifications")?.serve_at(MESSAGES, Panel { log: log.clone(), next: 0 })?.build()?;
    let bus = begin_with(&mut world, program, &ONLY)?;
    thread::sleep(Duration::from_millis(300));
    Ok(Side { world, stage, log, bus, panel })
}

#[test]
#[ignore = "needs KDE's program"]
fn same_plugs() -> Result<()> {
    // Nothing that somebody plugs into this computer may disturb. Whatever this thread starts is in there, too.
    #[expect(unsafe_code, reason = "this thread has no other connections yet")]
    unsafe { unshare_unsafe(UnshareFlags::NEWNET) }?;
    ensure!(Command::new("mount").args(["-t", "tmpfs", "none", DEVICES]).status()?.success(), "no place for devices");
    let udev = socket(AddressFamily::NETLINK, SocketType::DGRAM, Some(KOBJECT_UEVENT))?;
    let mut shown = 0;
    for (seed, internal) in [(1, true), (2, false)] {
        let mut sides = [side(PROGRAMS[0], internal)?, side(PROGRAMS[1], internal)?];
        let mut r = Random(seed);
        let mut plugged = [false; ALL.len()];
        let mut screens = vec!["HDMI-A-1", "DP-9"];
        screens.retain(|s| internal == (*s == "DP-9"));
        let mut done = Vec::new();
        for step in 0..36 {
            if r.below(3) > 0 {
                let which = r.below(ALL.len() as u64) as usize;
                let (device, folder) = (&ALL[which], format!("{DEVICES}/{}", ALL[which].name));
                plugged[which] = !plugged[which];
                if plugged[which] {
                    fs::create_dir_all(&folder)?;
                    fs::write(format!("{folder}/uevent"), "")?;
                    device.files.iter().try_for_each(|(name, text)| fs::write(format!("{folder}/{name}"), text))?;
                } else {
                    fs::remove_dir_all(&folder)?;
                }
                tell(&udev, device, if plugged[which] { "add" } else { "remove" }, step + 1)?;
                done.push(format!("{} {}", device.name, plugged[which]));
            } else {
                let name = r.one(&["HDMI-A-1", "DP-9", "DP-9", "Virtual-1"]);
                let is_there = screens.contains(&name);
                for side in &sides {
                    if is_there { side.stage.remove(name) } else { side.stage.add(Screen::new(name, 3, 5000)) }
                }
                if is_there { screens.retain(|s| *s != name) } else { screens.push(name) }
                done.push(format!("{name} {}", !is_there));
            }
            if r.below(4) == 0 {
                thread::sleep(Duration::from_millis(60));
                for side in &sides {
                    side.bus.call_method(Some("org.kde.kded6"), "/modules/devicenotifications", Some("org.kde.plasma.devicenotifications"), "dismissUsbDeviceAdded", &())?;
                }
                done.push("dismiss".into());
            }
            // Never close to when something runs out
            let pause = r.one(&[90, 700, 700, 1400]);
            done.push(pause.to_string());
            thread::sleep(Duration::from_millis(pause));
        }
        thread::sleep(Duration::from_secs(3));
        let [theirs, ours] = [&sides[0], &sides[1]].map(|s| s.log.lock().expect("log").clone());
        ensure!(theirs == ours, "{done:?}\n{theirs:#?}\n{ours:#?}\n{}", sides[1].world.read("log").unwrap_or_default());
        ensure!(sides[1].world.running(), "{}", sides[1].world.end());
        shown += ours.len();
    }
    println!("72 steps, {shown} messages, 0 differ");
    ensure!(shown > 40, "too little happened");
    Ok(())
}

/// Other programs' messages come and go while one of ours stays.
#[test]
#[ignore = "needs KDE's program"]
fn others_have_messages_too() -> Result<()> {
    let side = side(PROGRAMS[1], false)?;
    side.stage.add(Screen::new("DP-9", 3, 5000));
    thread::sleep(Duration::from_millis(500));
    ensure!(side.log.lock().expect("log").len() == 1, "no message about the screen");
    for id in 100..400 {
        answer(&side.panel, id, Some("1"))?;
    }
    thread::sleep(Duration::from_millis(500));
    let (sender, over) = std::sync::mpsc::channel();
    thread::spawn(move || sender.send(side.bus.call_method(Some("org.kde.kded6"), "/kded", Some("org.kde.kded6"), "loadedModules", &()).is_ok()));
    ensure!(over.recv_timeout(Duration::from_secs(5)) == Ok(true), "it doesn't listen any more");
    Ok(())
}

#[test]
#[ignore = "needs the finished system"]
fn again_after_compositor() -> Result<()> {
    let side = side(PROGRAMS[1], false)?;
    drop(side.stage);
    thread::sleep(Duration::from_millis(300));
    let stage = Stage::open(&side.world.folder.join("wayland"), vec![Screen::new("eDP-1", 1, 5000)])?;
    thread::sleep(Duration::from_secs(2));
    stage.add(Screen::new("DP-9", 2, 5000));
    thread::sleep(Duration::from_millis(500));
    ensure!(side.log.lock().expect("log").len() == 1, "{:?}", side.world.read("log"));
    Ok(())
}

#[test]
#[ignore = "needs the finished system"]
fn again_after_panel() -> Result<()> {
    let side = side(PROGRAMS[1], false)?;
    side.stage.add(Screen::new("DP-9", 2, 5000));
    thread::sleep(Duration::from_millis(500));
    ensure!(side.log.lock().expect("log").len() == 1, "nobody hears of it");
    side.panel.release_name("org.freedesktop.Notifications")?;
    let log = Log::default();
    let _new = connection::Builder::address(&*side.world.session.address)?.name("org.freedesktop.Notifications")?.serve_at(MESSAGES, Panel { log: log.clone(), next: 1 })?.build()?;
    side.stage.remove("DP-9");
    thread::sleep(Duration::from_secs(3));
    let log = log.lock().expect("log");
    ensure!(log.len() == 1 && !log[0].starts_with("close"), "{log:?}");
    Ok(())
}
