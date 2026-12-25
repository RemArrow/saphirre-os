// SPDX-FileCopyrightText: 2023 Quang Ngô <ngoquang2708@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The brightness of screens that stand next to the computer, over the wire in their cable (the standards are called
//! DDC/CI and MCCS). KDE's program uses the library of ddcutil for this. Screens answer slowly, and some only sometimes,
//! so all of it happens in a thread of its own.
use crate::compositor::Lamp;
use anyhow::{Context, Result, ensure};
use rustix::ioctl::{IntegerSetter, ioctl};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// Where a screen listens, and where it tells who it is
const SCREEN: u16 = 0x37;
const IDENTITY: u16 = 0x50;
/// What the addresses look like in a message. The computer has two, one for each direction.
const TO_SCREEN: u8 = 0x6e;
const COMPUTER: u8 = 0x51;
const TO_COMPUTER: u8 = 0x50;
/// The number of the brightness among everything that screens can do
const BRIGHTNESS: u8 = 0x10;

/// Screens need this long to think, and longer if they didn't understand.
const THINK: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 50 });
const TRIES: u32 = 4;
/// Somebody who moves a slider changes the brightness very often. Some screens write each of them down for good.
const FIRST: Duration = Duration::from_millis(50);
const BETWEEN: Duration = Duration::from_millis(500);
/// A screen that has just been switched on
const AGAIN: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(3)];

pub trait Wire {
    fn send(&mut self, to: u16, bytes: &[u8]) -> Result<()>;
    fn receive(&mut self, from: u16, bytes: &mut [u8]) -> Result<()>;
}

/// `/dev/i2c-7` and the like
pub struct Bus(File);

impl Bus {
    fn talk_to(&self, address: u16) -> Result<()> {
        // I2C_SLAVE, which fails if a driver looks after this address.
        // SAFETY: this request takes a number and no pointer.
        Ok(unsafe { ioctl(&self.0, IntegerSetter::<0x0703>::new_usize(address.into())) }?)
    }
}

impl Wire for Bus {
    fn send(&mut self, to: u16, bytes: &[u8]) -> Result<()> {
        self.talk_to(to)?;
        ensure!(self.0.write(bytes)? == bytes.len(), "it didn't take everything");
        Ok(())
    }

    fn receive(&mut self, from: u16, bytes: &mut [u8]) -> Result<()> {
        self.talk_to(from)?;
        ensure!(self.0.read(bytes)? == bytes.len(), "it didn't say everything");
        Ok(())
    }
}

fn check(start: u8, bytes: &[u8]) -> u8 { bytes.iter().fold(start, |sum, b| sum ^ b) }

fn message(words: &[u8]) -> Vec<u8> {
    let mut all = vec![COMPUTER, 0x80 | words.len() as u8];
    all.extend(words);
    all.push(check(TO_SCREEN, &all));
    all
}

/// How bright it is, and how bright it can be. Nothing if the screen can't adjust it.
fn understand(answer: &[u8; 11]) -> Result<Option<(i32, i32)>> {
    ensure!(answer[..2] != [TO_SCREEN, 0x80], "it isn't ready yet");
    ensure!(check(TO_COMPUTER, &answer[..10]) == answer[10], "the answer is broken");
    ensure!(answer[..3] == [TO_SCREEN, 0x88, 0x02] && answer[4] == BRIGHTNESS, "that's the answer to something else");
    let number = |i: usize| i32::from(u16::from_be_bytes([answer[i], answer[i + 1]]));
    Ok((answer[3] == 0 && number(6) > 0).then(|| (number(8), number(6))))
}

fn try_often<T>(mut work: impl FnMut(Duration) -> Result<T>) -> Result<T> {
    let mut last = work(THINK);
    for i in 2..=TRIES {
        if last.is_ok() {
            break;
        }
        thread::sleep(THINK * i);
        last = work(THINK * i);
    }
    last
}

fn brightness(wire: &mut impl Wire) -> Result<Option<(i32, i32)>> {
    try_often(|think| {
        wire.send(SCREEN, &message(&[0x01, BRIGHTNESS]))?;
        thread::sleep(think);
        let mut answer = [0; 11];
        wire.receive(SCREEN, &mut answer)?;
        understand(&answer)
    })
}

fn adjust(wire: &mut impl Wire, value: i32) -> Result<()> {
    if brightness(wire)?.context("it can't adjust it any more")?.0 == value {
        return Ok(());
    }
    let [high, low] = u16::try_from(value)?.to_be_bytes();
    try_often(|think| {
        wire.send(SCREEN, &message(&[0x03, BRIGHTNESS, high, low]))?;
        thread::sleep(think);
        Ok(())
    })
}

/// Who made the screen, and what it can show. The compositor finds the right screen by this.
fn identity(wire: &mut impl Wire) -> Result<Vec<u8>> {
    let mut all = vec![0; 128];
    wire.send(IDENTITY, &[0])?;
    wire.receive(IDENTITY, &mut all)?;
    ensure!(all.starts_with(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]) && all.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) == 0, "there's no screen");
    Ok(all)
}

/// The numbers of all wires that belong to a graphics card. On the others there may be chips that must not be touched,
/// for example those that say how fast the memory is.
fn wires(devices: &Path) -> BTreeSet<u32> {
    let Ok(all) = fs::read_dir(devices) else { return BTreeSet::new() };
    let of_graphics = |place: &Path| {
        let place = place.canonicalize().ok()?;
        let inside = ["-eDP-", "-LVDS-", "-DSI-"].iter().any(|k| place.to_string_lossy().contains(k));
        let name = fs::read_to_string(place.join("name")).ok()?.to_lowercase();
        let class = place.ancestors().find_map(|p| fs::read_to_string(p.join("class")).ok())?;
        // Some of AMD's cards have a chip for their own management there.
        Some(!inside && class.starts_with("0x03") && !["smu", "smbus"].iter().any(|k| name.contains(k)))
    };
    all.flatten().filter(|d| of_graphics(&d.path()).unwrap_or_default()).filter_map(|d| d.file_name().to_str()?.strip_prefix("i2c-")?.parse().ok()).collect()
}

/// Of the computer's own screens. Their brightness has nothing to do with this.
fn built_in(drm: &Path) -> Vec<Vec<u8>> {
    let Ok(all) = fs::read_dir(drm) else { return Vec::new() };
    let inside = all.flatten().filter(|d| ["-eDP-", "-LVDS-", "-DSI-"].iter().any(|k| d.file_name().to_string_lossy().contains(k)));
    inside.filter_map(|d| Some(fs::read(d.path().join("edid")).ok()?.get(..128)?.to_vec())).collect()
}

/// All screens that there are now
fn find() -> Vec<(u32, Bus, Vec<u8>)> {
    let inside = built_in(Path::new("/sys/class/drm"));
    let open = |number: u32| {
        let mut bus = Bus(File::options().read(true).write(true).open(format!("/dev/i2c-{number}")).ok()?);
        let identity = identity(&mut bus).ok()?;
        (!inside.contains(&identity)).then_some((number, bus, identity))
    };
    wires(Path::new("/sys/bus/i2c/devices")).into_iter().filter_map(open).collect()
}

struct Monitor<W> {
    wire: W,
    identity: Vec<u8>,
    /// How bright it is and can be, once it has said so
    light: Option<(i32, i32)>,
    wanted: Option<i32>,
    due: Option<Instant>,
    tries: usize,
    last: Option<Instant>,
}

struct Monitors<W>(BTreeMap<u32, Monitor<W>>);

impl<W: Wire> Monitors<W> {
    /// These are there now. Those that were there before go on.
    fn found(&mut self, all: Vec<(u32, W, Vec<u8>)>, now: Instant) {
        let mut before = std::mem::take(&mut self.0);
        for (number, wire, identity) in all {
            let known = before.remove(&number).filter(|m| m.identity == identity && m.light.is_some());
            let new = Monitor { wire, identity, light: None, wanted: None, due: Some(now), tries: 0, last: None };
            self.0.insert(number, known.unwrap_or(new));
        }
    }

    fn set(&mut self, id: &str, value: i32, now: Instant) {
        let Some(monitor) = id.strip_prefix("i2c:").and_then(|n| self.0.get_mut(&n.parse().ok()?)) else { return };
        let Some((_, max)) = monitor.light else { return };
        // Whoever moves the slider on doesn't have to wait for longer.
        if monitor.wanted.replace(value.clamp(0, max)).is_none() || monitor.tries > 0 {
            monitor.due = Some(monitor.last.map_or(now + FIRST, |last| (last + BETWEEN).max(now + FIRST)));
        }
        monitor.tries = 0;
    }

    fn due(&self) -> Option<Instant> { self.0.values().filter_map(|m| m.due).min() }

    /// Whether there are others now that can be adjusted
    fn work(&mut self, now: Instant) -> bool {
        let before = self.lamps().len();
        let mut changed = false;
        self.0.retain(|number, monitor| {
            if monitor.due.is_none_or(|at| at > now) {
                return true;
            }
            monitor.due = None;
            let result = match monitor.wanted {
                Some(value) => adjust(&mut monitor.wire, value).map(|()| monitor.light = monitor.light.map(|(_, max)| (value, max))),
                None => match brightness(&mut monitor.wire) {
                    // It has understood, but there's nothing to adjust.
                    Ok(None) => return false,
                    Ok(light) => {
                        changed = true;
                        monitor.light = light;
                        Ok(())
                    }
                    Err(e) => Err(e),
                },
            };
            match result {
                Ok(()) => (monitor.wanted, monitor.tries, monitor.last) = (None, 0, Some(now)),
                Err(e) => match AGAIN.get(monitor.tries) {
                    Some(wait) => (monitor.due, monitor.tries) = (Some(now + *wait), monitor.tries + 1),
                    None => {
                        eprintln!("The brightness of the screen on wire {number} can't be adjusted: {e:#}");
                        return false;
                    }
                },
            }
            true
        });
        changed || self.lamps().len() != before
    }

    fn lamps(&self) -> Vec<Lamp> {
        let lamp = |(number, m): (&u32, &Monitor<W>)| m.light.map(|(now, max)| Lamp { id: format!("i2c:{number}"), built_in: false, edid: Some(m.identity.clone()), max, now, ddc: true });
        self.0.iter().filter_map(lamp).collect()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Wish {
    /// Other screens may be there now, or they were asleep. This is how many the compositor sees next to the computer.
    Look(usize),
    Set(String, i32),
}

/// A screen that has just been plugged in may need a moment until it says who it is.
#[derive(Default)]
struct Search {
    wanted: usize,
    tries: usize,
    due: Option<Instant>,
}

impl Search {
    fn begin(&mut self, wanted: usize, now: Instant) { *self = Self { wanted, tries: 0, due: Some(now) }; }

    fn is_due(&self, now: Instant) -> bool { self.due.is_some_and(|at| at <= now) }

    /// So many have answered.
    fn found(&mut self, count: usize, now: Instant) {
        self.due = AGAIN.get(self.tries).filter(|_| count < self.wanted).map(|wait| now + *wait);
        self.tries += 1;
    }
}

/// Until nobody wishes for anything any more. `tell` hears about all screens that can be adjusted.
pub fn run(wishes: &Receiver<Wish>, tell: impl Fn(Vec<Lamp>)) {
    let (mut monitors, mut search) = (Monitors(BTreeMap::new()), Search::default());
    loop {
        let wish = match monitors.due().into_iter().chain(search.due).min() {
            Some(at) => wishes.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => wishes.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let now = Instant::now();
        match wish {
            Ok(Wish::Look(count)) => search.begin(count, now),
            Ok(Wish::Set(id, value)) => monitors.set(&id, value, now),
            Err(RecvTimeoutError::Timeout) => {
                let before = monitors.lamps();
                if search.is_due(now) {
                    let all = find();
                    search.found(all.len(), Instant::now());
                    monitors.found(all, now);
                }
                if monitors.work(now) || monitors.lamps() != before {
                    tell(monitors.lamps());
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A screen as they are: it wants a right checksum, and sometimes it isn't in the mood.
    #[derive(Default)]
    struct Screen {
        now: u16,
        max: u16,
        /// How often it says nothing at all, and then how often that it's busy
        silent: u32,
        busy: u32,
        answer: Vec<u8>,
        written: Vec<u16>,
    }

    impl Wire for Rc<RefCell<Screen>> {
        fn send(&mut self, to: u16, bytes: &[u8]) -> Result<()> {
            let mut screen = self.borrow_mut();
            if to == IDENTITY {
                screen.answer = bytes.to_vec();
                return Ok(());
            }
            assert_eq!((to, check(TO_SCREEN, bytes), bytes[0], usize::from(bytes[1])), (SCREEN, 0, 0x51, 0x80 + bytes.len() - 3));
            if screen.silent > 0 {
                screen.silent -= 1;
                bail!("nobody there");
            }
            match bytes[2..bytes.len() - 1] {
                [1, 0x10] if screen.busy > 0 => {
                    screen.busy -= 1;
                    screen.answer = vec![0x6e, 0x80, 0xbe, 0, 0, 0, 0, 0, 0, 0, 0];
                }
                [1, 0x10] => {
                    let ([a, b], [c, d]) = (screen.max.to_be_bytes(), screen.now.to_be_bytes());
                    screen.answer = vec![0x6e, 0x88, 2, u8::from(screen.max == 0), 0x10, 0, a, b, c, d];
                    let sum = check(TO_COMPUTER, &screen.answer);
                    screen.answer.push(sum);
                }
                [3, 0x10, high, low] => {
                    screen.now = u16::from_be_bytes([high, low]);
                    let now = screen.now;
                    screen.written.push(now);
                }
                ref other => panic!("{other:?}"),
            }
            Ok(())
        }

        fn receive(&mut self, _: u16, bytes: &mut [u8]) -> Result<()> {
            bytes.copy_from_slice(&self.borrow().answer);
            Ok(())
        }
    }

    fn screen(now: u16, max: u16) -> Rc<RefCell<Screen>> { Rc::new(RefCell::new(Screen { now, max, ..Screen::default() })) }

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn real_messages() {
        // From the standard, and from a screen by Dell
        assert_eq!(message(&[1, 0x10]), [0x51, 0x82, 0x01, 0x10, 0xac]);
        assert_eq!(message(&[3, 0x10, 0, 50]), [0x51, 0x84, 0x03, 0x10, 0x00, 0x32, 0x9a]);
        assert_eq!(understand(&[0x6e, 0x88, 0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x4b, 0x8b]).unwrap(), Some((75, 100)));
        assert!(understand(&[0x6e, 0x88, 0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x4c, 0x8b]).is_err(), "broken on the way");
        assert!(understand(&[0x6e, 0x80, 0xbe, 0, 0, 0, 0, 0, 0, 0, 0]).is_err(), "not ready");
        assert!(understand(&[0; 11]).is_err());
    }

    #[test]
    fn a_slider() {
        let (now, screen) = (Instant::now(), screen(75, 100));
        let mut all = Monitors(BTreeMap::new());
        all.found(vec![(7, screen.clone(), vec![1])], now);
        assert_eq!((all.lamps(), all.work(now), all.due()), (vec![], true, None));
        assert_eq!(all.lamps(), [Lamp { id: "i2c:7".into(), built_in: false, edid: Some(vec![1]), max: 100, now: 75, ddc: true }]);
        let later = now + BETWEEN;
        for (i, value) in [70, 60, 50].into_iter().enumerate() {
            all.set("i2c:7", value, later + MS * 20 * i as u32);
        }
        assert_eq!(all.due(), Some(later + FIRST), "it moves along");
        assert!(!all.work(later + FIRST));
        all.set("i2c:7", 200, later + 60 * MS);
        assert_eq!(all.due(), Some(later + FIRST + BETWEEN), "but not all the time");
        all.work(later + FIRST + BETWEEN);
        all.set("i2c:7", 100, later + 5 * BETWEEN);
        all.work(later + 6 * BETWEEN);
        all.set("i2c:9", 1, now);
        all.set("display", 1, now);
        assert_eq!((&*screen.borrow().written, all.due()), (&[50, 100][..], None), "never more than there is, and nothing twice");
    }

    #[test]
    fn slow_ones() {
        let now = Instant::now();
        let [ready, late, never, dumb] = [screen(10, 100), screen(20, 80), screen(0, 100), screen(0, 0)];
        ready.borrow_mut().busy = 3;
        late.borrow_mut().silent = 5;
        never.borrow_mut().silent = 1000;
        let mut all = Monitors(BTreeMap::new());
        all.found(vec![(1, ready.clone(), vec![1]), (2, late, vec![2]), (3, never, vec![3]), (4, dumb, vec![4])], now);
        let ids = |all: &Monitors<_>| all.lamps().into_iter().map(|l| l.id).collect::<Vec<_>>();
        assert!(all.work(now));
        assert_eq!(ids(&all), ["i2c:1"]);
        assert_eq!(all.due(), Some(now + AGAIN[0]));
        assert!(all.work(now + AGAIN[0]));
        assert_eq!(ids(&all), ["i2c:1", "i2c:2"]);
        assert!(!all.work(now + 10 * AGAIN[0]) && !all.work(now + 20 * AGAIN[0]) && !all.work(now + 30 * AGAIN[0]));
        assert_eq!((all.0.len(), all.due()), (2, None), "nobody asks the others any more");

        // Somebody switches it off with its own button.
        ready.borrow_mut().silent = 1000;
        all.set("i2c:1", 5, now);
        let mut gone = Vec::new();
        while let Some(at) = all.due() {
            gone.push(all.work(at));
        }
        assert_eq!((gone, ids(&all)), (vec![false, false, false, true], vec!["i2c:2".to_owned()]));
        // And on again.
        ready.borrow_mut().silent = 0;
        let second = all.0.remove(&2).unwrap();
        all.found(vec![(1, ready, vec![1]), (2, second.wire, vec![2])], now);
        assert!(all.work(now));
        assert_eq!(ids(&all), ["i2c:1", "i2c:2"]);
    }

    #[test]
    fn looks_again() {
        let (mut search, now) = (Search::default(), Instant::now());
        assert!(!search.is_due(now));
        search.begin(2, now);
        assert!(search.is_due(now));
        search.found(1, now);
        assert_eq!((search.due, search.is_due(now)), (Some(now + AGAIN[0]), false));
        search.found(2, now);
        assert_eq!(search.due, None, "all there");
        // One of them never says who it is.
        search.begin(1, now);
        let mut tries = 0;
        while search.due.is_some() {
            search.found(0, now);
            tries += 1;
        }
        assert_eq!(tries, 4);
    }

    #[test]
    fn only_wires_of_graphics_cards() {
        let folder = std::env::temp_dir().join(format!("wires-{}", std::process::id()));
        let pci = folder.join("devices/pci0000:00");
        let wire = |card: &str, class: &str, place: &str, name: &str| {
            let at = pci.join(card).join(place);
            fs::create_dir_all(&at).unwrap();
            fs::write(pci.join(card).join("class"), class).unwrap();
            fs::write(at.join("name"), name).unwrap();
            fs::create_dir_all(folder.join("bus")).unwrap();
            std::os::unix::fs::symlink(&at, folder.join("bus").join(at.file_name().unwrap())).unwrap();
        };
        wire("02.0", "0x030000\n", "i2c-2", "i915 gmbus dpb\n");
        wire("02.0", "0x030000\n", "drm/card1/card1-eDP-1/i2c-6", "AUX A/DDI A/PHY A\n");
        wire("02.0", "0x030000\n", "drm/card1/card1-DP-1/i2c-7", "AUX B/DDI B/PHY B\n");
        wire("1f.4", "0x0c0500\n", "i2c-9", "SMBus I801 adapter at 0000:00:1f.4\n");
        wire("15.0", "0x0c8000\n", "i2c_designware.0/i2c-0", "Synopsys DesignWare I2C adapter\n");
        wire("03.0", "0x030000\n", "i2c-11", "AMDGPU SMU 0\n");
        wire("01.0", "0x030000\n", "i2c-12", "NVIDIA i2c adapter 3 at 1:00.0\n");
        wire("01.0", "0x030000\n", "i2c-SYNA8004:00", "SYNA8004:00\n");
        assert_eq!(wires(&folder.join("bus")).into_iter().collect::<Vec<_>>(), [2, 7, 12]);
        fs::create_dir_all(folder.join("drm/card1-eDP-1")).unwrap();
        fs::create_dir_all(folder.join("drm/card1-DP-1")).unwrap();
        fs::write(folder.join("drm/card1-eDP-1/edid"), [7; 256]).unwrap();
        fs::write(folder.join("drm/card1-DP-1/edid"), [8; 256]).unwrap();
        assert_eq!(built_in(&folder.join("drm")), [vec![7; 128]]);
        fs::remove_dir_all(folder).unwrap();
    }
}
