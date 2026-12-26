// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sound server: which speakers and microphones there are, how loud they are, and who listens. PulseAudio has a
//! protocol for it that PipeWire speaks, too. This is the part of it that needs no sound itself.
use anyhow::{Context, Result, bail, ensure};
use async_io::{Async, Timer};
use futures_lite::future;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{env, fs};

/// 100 %
pub const NORMAL: u32 = 0x1_0000;
/// PulseAudio's own limit, far above anything that makes sense
const MOST: i64 = (u32::MAX / 2) as i64;
/// "There is none", for everything with a number
const NONE: u32 = u32::MAX;
/// We say that we don't know anything newer. So it's always the same what comes in which order.
const VERSION: u32 = 19;
/// Which news we want: sinks, sources, who records, the server.
const WANTED: u32 = 0x01 | 0x02 | 0x08 | 0x80;
const HEAD: usize = 20;
/// PipeWire confirms a change, and still has the old state for a moment. If the next change comes in this moment and means
/// that old state, it does nothing. So we look what has become of it, and say it again.
const SETTLED: Duration = Duration::from_millis(20);
const TRIES: u32 = 3;
/// Nothing that we ask for is anywhere near as long.
const LONGEST: usize = 16 << 20;

/// The numbers of what one side can say to the other
mod say {
    pub const ERROR: u32 = 0;
    pub const REPLY: u32 = 2;
    pub const AUTH: u32 = 8;
    pub const SET_CLIENT_NAME: u32 = 9;
    pub const PLAY_SAMPLE: u32 = 18;
    pub const REMOVE_SAMPLE: u32 = 19;
    pub const GET_SERVER: u32 = 20;
    pub const GET_SINK: u32 = 21;
    pub const GET_SINKS: u32 = 22;
    pub const GET_SOURCE: u32 = 23;
    pub const GET_SOURCES: u32 = 24;
    pub const GET_LISTENER: u32 = 31;
    pub const GET_LISTENERS: u32 = 32;
    pub const SUBSCRIBE: u32 = 35;
    pub const SET_SINK_VOLUME: u32 = 36;
    pub const SET_SOURCE_VOLUME: u32 = 38;
    pub const SET_SINK_MUTE: u32 = 39;
    pub const SET_SOURCE_MUTE: u32 = 40;
    pub const NEWS: u32 = 66;
    pub const GET_CARD: u32 = 88;
}

pub type Properties = BTreeMap<String, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Speakers and the like
    Sink,
    /// Microphones and the like
    Source,
}

/// A sink or a source
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub number: u32,
    pub name: String,
    pub description: String,
    /// One for each channel
    pub volumes: Vec<u32>,
    pub is_muted: bool,
    /// Not a microphone, but what somebody else's speakers play
    pub is_monitor: bool,
    pub properties: Properties,
    pub card: Option<u32>,
    /// Which one of its sockets is in use, counted from the first
    pub port: Option<usize>,
}

impl Device {
    pub fn volume(&self) -> u32 { self.volumes.iter().copied().max().unwrap_or(0) }

    pub fn percent(&self) -> i32 { percent(self.volume()) }

    /// What the volumes have to be so that the loudest one is `new`, and the balance stays.
    pub fn scaled(&self, new: u32) -> Vec<u32> {
        let old = i64::from(self.volume());
        let more = i64::from(new) - old;
        self.volumes.iter().map(|v| (i64::from(*v) + if old == 0 { more } else { more * i64::from(*v) / old }).clamp(0, MOST) as u32).collect()
    }
}

pub fn percent(volume: u32) -> i32 { (f64::from(volume) / f64::from(NORMAL) * 100.0).round() as i32 }

/// Somebody who listens to a source
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listener {
    pub number: u32,
    pub source: u32,
    pub is_paused: bool,
    pub properties: Properties,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// A new one, or something about it is new.
    Device(Kind, Device),
    NoDevice(Kind, u32),
    Listener(Listener),
    NoListener(u32),
    /// Names of the sink and the source that everybody uses who doesn't care
    Defaults([String; 2]),
    /// Card with this number, asked for with `Sound::card`
    Card(u32, Properties),
    /// The server doesn't know this sound.
    NoSample(String),
}

/// What a reply is about
enum Asked {
    Nothing,
    Hello,
    Devices(Kind),
    Listeners,
    Server,
    Card(u32),
    Sample(String),
    /// Something of ours that is new about a device
    Change(Kind, u32),
    /// What has become of it
    Settled(Kind, u32),
}

/// What comes in: values, each of them with a letter for its type
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (start, rest) = self.0.split_at_checked(count).context("the sound server's message is too short")?;
        self.0 = rest;
        Ok(start)
    }

    fn letter(&mut self) -> Result<u8> { Ok(self.take(1)?[0]) }

    fn raw_number(&mut self) -> Result<u32> { Ok(u32::from_be_bytes(self.take(4)?.try_into()?)) }

    fn is(&mut self, letter: u8) -> Result<()> {
        let found = self.letter()?;
        ensure!(found == letter, "the sound server says {:?} instead of {:?}", char::from(found), char::from(letter));
        Ok(())
    }

    fn number(&mut self) -> Result<u32> {
        self.is(b'L')?;
        self.raw_number()
    }

    /// Without one, it's empty.
    fn text(&mut self) -> Result<String> {
        match self.letter()? {
            b'N' => Ok(String::new()),
            b't' => {
                let end = self.0.iter().position(|b| *b == 0).context("a text without an end")?;
                Ok(String::from_utf8_lossy(&self.take(end + 1)?[..end]).into_owned())
            }
            other => bail!("the sound server says {:?} instead of a text", char::from(other)),
        }
    }

    fn yes(&mut self) -> Result<bool> {
        match self.letter()? {
            b'1' => Ok(true),
            b'0' => Ok(false),
            other => bail!("the sound server says {:?} instead of yes or no", char::from(other)),
        }
    }

    fn volumes(&mut self) -> Result<Vec<u32>> {
        self.is(b'v')?;
        let count = self.letter()?;
        (0..count).map(|_| self.raw_number()).collect()
    }

    fn properties(&mut self) -> Result<Properties> {
        self.is(b'P')?;
        let mut all = Properties::new();
        loop {
            if self.0.first() == Some(&b'N') {
                self.take(1)?;
                return Ok(all);
            }
            let key = self.text()?;
            let len = self.number()?;
            self.is(b'x')?;
            ensure!(self.raw_number()? == len, "a property with two lengths");
            let value = self.take(len as usize)?;
            all.insert(key, String::from_utf8_lossy(value.strip_suffix(b"\0").unwrap_or(value)).into_owned());
        }
    }

    /// Something that doesn't matter to us
    fn skip(&mut self) -> Result<()> {
        let letter = self.letter()?;
        let len = match letter {
            b'L' | b'V' => 4,
            b'B' => 1,
            b'R' | b'r' | b'T' | b'U' => 8,
            // How a sample looks like: its format, channels and rate
            b'a' => 6,
            b'm' => usize::from(self.letter()?),
            b'N' | b'0' | b'1' => 0,
            b't' => self.0.iter().position(|b| *b == 0).context("a text without an end")? + 1,
            other => bail!("the sound server says {:?}, which we don't know", char::from(other)),
        };
        self.take(len).map(|_| ())
    }

    fn skip_all(&mut self, count: usize) -> Result<()> { (0..count).try_for_each(|_| self.skip()) }

    fn device(&mut self, kind: Kind) -> Result<Device> {
        let mut device = Device { number: self.number()?, name: self.text()?, description: self.text()?, ..Device::default() };
        // Format, order of the channels, module
        self.skip_all(3)?;
        (device.volumes, device.is_muted) = (self.volumes()?, self.yes()?);
        // A sink says here which source it has.
        device.is_monitor = self.number()? != NONE && kind == Kind::Source;
        // The other one's name, delay, driver, flags
        self.skip_all(4)?;
        device.properties = self.properties()?;
        // Wanted delay, volume without a change, state, number of steps
        self.skip_all(4)?;
        device.card = Some(self.number()?).filter(|c| *c != NONE);
        let ports = self.number()?;
        let mut names = Vec::new();
        for _ in 0..ports {
            names.push(self.text()?);
            // Description, priority
            self.skip_all(2)?;
        }
        let active = self.text()?;
        device.port = names.iter().position(|n| *n == active);
        Ok(device)
    }

    fn listener(&mut self) -> Result<Listener> {
        let number = self.number()?;
        // Name, module, program
        self.skip_all(3)?;
        let source = self.number()?;
        // Format, order of the channels, two delays, how it's converted, driver
        self.skip_all(6)?;
        Ok(Listener { number, source, properties: self.properties()?, is_paused: self.yes()? })
    }

    fn card(&mut self) -> Result<Properties> {
        // Number, name, module, driver
        self.skip_all(4)?;
        let profiles = self.number()?;
        for _ in 0..profiles {
            self.skip_all(5)?;
        }
        // The profile that's in use
        self.skip()?;
        self.properties()
    }

    fn defaults(&mut self) -> Result<[String; 2]> {
        // Name, version, user, computer, format
        self.skip_all(5)?;
        Ok([self.text()?, self.text()?])
    }
}

/// What goes out, in the same way
#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn number(mut self, number: u32) -> Self {
        self.0.push(b'L');
        self.0.extend(number.to_be_bytes());
        self
    }

    fn text(mut self, text: &str) -> Self {
        self.0.push(b't');
        self.0.extend(text.bytes().filter(|b| *b != 0).chain([0]));
        self
    }

    fn nothing(mut self) -> Self {
        self.0.push(b'N');
        self
    }

    fn yes(mut self, yes: bool) -> Self {
        self.0.push(if yes { b'1' } else { b'0' });
        self
    }

    fn bytes(mut self, bytes: &[u8]) -> Self {
        self.0.push(b'x');
        self.0.extend((bytes.len() as u32).to_be_bytes().iter().chain(bytes));
        self
    }

    fn volumes(mut self, volumes: &[u32]) -> Self {
        self.0.extend([b'v', volumes.len() as u8]);
        self.0.extend(volumes.iter().flat_map(|v| v.to_be_bytes()));
        self
    }

    fn properties(mut self, all: &[(&str, &str)]) -> Self {
        self.0.push(b'P');
        for (key, value) in all {
            let value: Vec<u8> = value.bytes().chain([0]).collect();
            self = self.text(key).number(value.len() as u32).bytes(&value);
        }
        self.nothing()
    }
}

/// Where the server listens. It may not be there yet.
pub fn place() -> Option<PathBuf> {
    let set = |name| env::var(name).ok().filter(|v| !v.is_empty());
    if let Some(server) = set("PULSE_SERVER") {
        // Another computer's isn't for the keys of this one.
        return server.strip_prefix("unix:").or(server.starts_with('/').then_some(&*server)).map(Into::into);
    }
    set("PULSE_RUNTIME_PATH").map(|p| PathBuf::from(p).join("native")).or_else(|| set("XDG_RUNTIME_DIR").map(|p| PathBuf::from(p).join("pulse/native")))
}

fn cookie() -> Vec<u8> {
    let file = env::var_os("PULSE_COOKIE").map(PathBuf::from).unwrap_or_else(|| crate::config::user_folder().join("pulse/cookie"));
    // The server knows us by our user, but wants something of this length.
    fs::read(file).ok().filter(|c| c.len() == 256).unwrap_or_else(|| vec![0; 256])
}

#[derive(Default)]
struct Changing {
    /// So many changes aren't confirmed yet.
    left: usize,
    /// When to look at the device, after the last one was
    then: Option<Instant>,
    /// How often we have said it again
    tries: u32,
    volumes: Option<Vec<u32>>,
    is_muted: Option<bool>,
}

impl Changing {
    /// What the server has forgotten
    fn missing(&self, device: &Device) -> (Option<Vec<u32>>, Option<bool>) {
        // Some have only a few steps.
        let is_near = |all: &[u32]| all.len() == device.volumes.len() && all.iter().zip(&device.volumes).all(|(a, b)| a.abs_diff(*b) < NORMAL / 200);
        (self.volumes.clone().filter(|v| !is_near(v)), self.is_muted.filter(|m| *m != device.is_muted))
    }
}

/// A connection
pub struct Sound {
    socket: Async<UnixStream>,
    asked: HashMap<u32, Asked>,
    /// What we are changing. Until it's quiet, what the server says about these devices can be old.
    changing: BTreeMap<(Kind, u32), Changing>,
    next: u32,
    read: Vec<u8>,
    write: Vec<u8>,
    news: VecDeque<News>,
}

impl Sound {
    /// Everything that there is comes as news first.
    pub async fn new(program: &str) -> Result<Self> {
        let place = place().context("there is no place for a sound server")?;
        let socket = Async::<UnixStream>::connect(&place).await?;
        let mut sound = Self { socket, asked: HashMap::new(), changing: BTreeMap::new(), next: 0, read: Vec::new(), write: Vec::new(), news: VecDeque::new() };
        sound.ask(say::AUTH, Writer::default().number(VERSION).bytes(&cookie()), Asked::Hello);
        sound.ask(say::SET_CLIENT_NAME, Writer::default().properties(&[("application.name", program)]), Asked::Hello);
        while !sound.asked.is_empty() {
            sound.wait().await?;
        }
        sound.ask(say::SUBSCRIBE, Writer::default().number(WANTED), Asked::Nothing);
        for (what, asked) in [(say::GET_SINKS, Asked::Devices(Kind::Sink)), (say::GET_SOURCES, Asked::Devices(Kind::Source)), (say::GET_LISTENERS, Asked::Listeners), (say::GET_SERVER, Asked::Server)] {
            sound.ask(what, Writer::default(), asked);
        }
        Ok(sound)
    }

    /// It goes out with the next `next`.
    fn ask(&mut self, what: u32, with: Writer, asked: Asked) {
        let number = self.next;
        self.next = self.next.wrapping_add(1);
        self.asked.insert(number, asked);
        let body = Writer::default().number(what).number(number).0;
        self.write.extend(((body.len() + with.0.len()) as u32).to_be_bytes());
        // Sound itself would have a channel here, and a place in it.
        self.write.extend(NONE.to_be_bytes());
        self.write.extend([0; 12]);
        self.write.extend(body);
        self.write.extend(with.0);
    }

    fn change(&mut self, kind: Kind, device: u32, volumes: Option<Vec<u32>>, is_muted: Option<bool>) {
        let (is_sink, with) = (kind == Kind::Sink, || Writer::default().number(device).nothing());
        let mut all = Vec::new();
        if let Some(volumes) = &volumes {
            all.push((if is_sink { say::SET_SINK_VOLUME } else { say::SET_SOURCE_VOLUME }, with().volumes(volumes)));
        }
        if let Some(is_muted) = is_muted {
            all.push((if is_sink { say::SET_SINK_MUTE } else { say::SET_SOURCE_MUTE }, with().yes(is_muted)));
        }
        let changing = self.changing.entry((kind, device)).or_default();
        changing.left += all.len();
        changing.then = None;
        changing.volumes = volumes.or(changing.volumes.take());
        changing.is_muted = is_muted.or(changing.is_muted);
        for (what, with) in all {
            self.ask(what, with, Asked::Change(kind, device));
        }
    }

    fn look_at(&mut self, kind: Kind, device: u32, asked: Asked) {
        let what = if kind == Kind::Sink { say::GET_SINK } else { say::GET_SOURCE };
        self.ask(what, Writer::default().number(device).nothing(), asked);
    }

    /// After our changes
    fn settled(&mut self, kind: Kind, device: Device) {
        let place = (kind, device.number);
        let Some(changing) = self.changing.get_mut(&place) else { return };
        // There is a newer one.
        if changing.left > 0 || changing.then.is_some() {
            return;
        }
        let (volumes, is_muted) = changing.missing(&device);
        if changing.tries < TRIES && (volumes.is_some() || is_muted.is_some()) {
            changing.tries += 1;
            return self.change(kind, device.number, volumes, is_muted);
        }
        self.changing.remove(&place);
        self.news.push_back(News::Device(kind, device));
    }

    /// Keeps the balance.
    pub fn set_volume(&mut self, kind: Kind, device: &Device, volume: u32) {
        self.changing.entry((kind, device.number)).or_default().tries = 0;
        self.change(kind, device.number, Some(device.scaled(volume)), None);
    }

    pub fn set_muted(&mut self, kind: Kind, device: u32, muted: bool) {
        self.changing.entry((kind, device)).or_default().tries = 0;
        self.change(kind, device, None, Some(muted));
    }

    pub fn card(&mut self, number: u32) { self.ask(say::GET_CARD, Writer::default().number(number).nothing(), Asked::Card(number)); }

    /// Plays a sound that the server keeps.
    pub fn play(&mut self, sample: &str, sink: &str) {
        // Not a message, so it also plays when nobody wants to be disturbed.
        let with = Writer::default().number(NONE).text(sink).number(NONE).text(sample).properties(&[("media.role", "alert")]);
        self.ask(say::PLAY_SAMPLE, with, Asked::Sample(sample.into()));
    }

    pub fn forget(&mut self, sample: &str) { self.ask(say::REMOVE_SAMPLE, Writer::default().text(sample), Asked::Nothing); }

    /// Waits for news. It can be given up at any time, nothing gets lost.
    pub async fn next(&mut self) -> Result<News> {
        loop {
            if let Some(news) = self.news.pop_front() {
                return Ok(news);
            }
            self.wait().await?;
        }
    }

    /// Until something has gone out or come in
    async fn wait(&mut self) -> Result<()> {
        let mut buffer = [0; 8192];
        let out = async {
            if self.write.is_empty() {
                future::pending::<()>().await;
            }
            self.socket.writable().await.map(|()| None)
        };
        let then = self.changing.values().filter_map(|c| c.then).min();
        let quiet = async {
            match then {
                Some(then) => _ = Timer::at(then).await,
                None => future::pending().await,
            }
            Ok(Some(false))
        };
        let has_come = future::or(async { self.socket.readable().await.map(|()| Some(true)) }, future::or(out, quiet)).await?;
        if has_come == Some(false) {
            let now = Instant::now();
            let due = self.changing.iter_mut().filter_map(|(place, c)| c.then.take_if(|t| *t <= now).map(|_| *place)).collect::<Vec<_>>();
            for (kind, device) in due {
                self.look_at(kind, device, Asked::Settled(kind, device));
            }
            return Ok(());
        }
        if has_come.is_some() {
            match std::io::Read::read(&mut self.socket.get_ref(), &mut buffer) {
                Ok(0) => bail!("the sound server has ended"),
                Ok(count) => self.read.extend(&buffer[..count]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            }
            return self.look();
        }
        match std::io::Write::write(&mut self.socket.get_ref(), &self.write) {
            Ok(count) => _ = self.write.drain(..count),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    /// Everything that has come in whole
    fn look(&mut self) -> Result<()> {
        while let Some(head) = self.read.get(..HEAD) {
            let len = u32::from_be_bytes(head[..4].try_into()?) as usize;
            ensure!(len <= LONGEST, "the sound server sends too much");
            let Some(message) = self.read.get(HEAD..HEAD + len) else { break };
            let message = message.to_vec();
            self.read.drain(..HEAD + len);
            self.understand(&mut Reader(&message))?;
        }
        Ok(())
    }

    fn understand(&mut self, message: &mut Reader) -> Result<()> {
        let (what, number) = (message.number()?, message.number()?);
        if what == say::NEWS {
            let (kind, number) = (message.number()?, message.number()?);
            let is_gone = kind & 0x30 == 0x20;
            match kind & 0x0f {
                0 if is_gone => self.news.push_back(News::NoDevice(Kind::Sink, number)),
                1 if is_gone => self.news.push_back(News::NoDevice(Kind::Source, number)),
                3 if is_gone => self.news.push_back(News::NoListener(number)),
                0 => self.look_at(Kind::Sink, number, Asked::Devices(Kind::Sink)),
                1 => self.look_at(Kind::Source, number, Asked::Devices(Kind::Source)),
                3 => self.ask(say::GET_LISTENER, Writer::default().number(number), Asked::Listeners),
                7 => self.ask(say::GET_SERVER, Writer::default(), Asked::Server),
                _ => {}
            }
            return Ok(());
        }
        let Some(asked) = self.asked.remove(&number) else { return Ok(()) };
        if let Asked::Change(kind, device) = asked {
            if let Some(changing) = self.changing.get_mut(&(kind, device)) {
                changing.left -= 1;
                changing.then = (changing.left == 0).then(|| Instant::now() + SETTLED * (1 << changing.tries));
            }
            return Ok(());
        }
        if what == say::ERROR {
            match asked {
                Asked::Hello => bail!("the sound server doesn't want us: {}", message.number()?),
                Asked::Sample(name) => self.news.push_back(News::NoSample(name)),
                Asked::Settled(kind, device) => _ = self.changing.remove(&(kind, device)),
                // Whatever we asked for is gone already, and the news about that are on their way.
                _ => {}
            }
        } else if what == say::REPLY {
            match asked {
                Asked::Devices(kind) => {
                    while !message.0.is_empty() {
                        let device = message.device(kind)?;
                        // We ask again when it's quiet.
                        let is_old = self.changing.contains_key(&(kind, device.number));
                        self.news.extend((!device.is_monitor && !is_old).then_some(News::Device(kind, device)));
                    }
                }
                Asked::Settled(kind, _) => {
                    let device = message.device(kind)?;
                    self.settled(kind, device);
                }
                Asked::Listeners => {
                    while !message.0.is_empty() {
                        self.news.push_back(News::Listener(message.listener()?));
                    }
                }
                Asked::Server => self.news.push_back(News::Defaults(message.defaults()?)),
                Asked::Card(number) => self.news.push_back(News::Card(number, message.card()?)),
                Asked::Nothing | Asked::Hello | Asked::Sample(_) | Asked::Change(..) => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes() {
        let device = |volumes: &[u32]| Device { volumes: volumes.into(), ..Device::default() };
        assert_eq!(device(&[NORMAL, NORMAL / 2]).scaled(NORMAL / 2), [NORMAL / 2, NORMAL / 4]);
        assert_eq!(device(&[0, 0]).scaled(NORMAL), [NORMAL, NORMAL]);
        assert_eq!(device(&[3, 1]).scaled(0), [0, 0]);
        assert_eq!([device(&[]).percent(), device(&[1, 32768]).percent(), percent(98304)], [0, 50, 150]);
    }

    #[test]
    fn what_the_server_forgets() {
        let device = |volume, is_muted| Device { volumes: vec![volume; 2], is_muted, ..Device::default() };
        let changing = Changing { volumes: Some(vec![NORMAL; 2]), is_muted: Some(true), ..Changing::default() };
        assert_eq!(changing.missing(&device(NORMAL - 9, true)), (None, None));
        assert_eq!(changing.missing(&device(NORMAL, false)), (None, Some(true)));
        assert_eq!(changing.missing(&device(NORMAL / 100 * 99, true)), (Some(vec![NORMAL; 2]), None), "the smallest step");
        assert_eq!(Changing::default().missing(&device(7, true)), (None, None), "nobody has changed it");
    }

    fn sink(number: u32) -> Vec<u8> {
        let mut out = Writer::default().number(number).text("one").text("Speakers");
        out.0.extend(b"a\x03\x02\x00\x00\xbb\x80m\x02\x01\x02");
        out = out.number(NONE).volumes(&[NORMAL, 7]).yes(true).number(4).text("one.monitor");
        out.0.extend(b"U\0\0\0\0\0\0\0\0");
        out = out.nothing().number(4).properties(&[("device.form_factor", "headset"), ("empty", "")]);
        out.0.extend(b"U\0\0\0\0\0\0\0\0V\0\x01\0\0");
        out = out.number(0).number(65537).number(NONE).number(2);
        for port in ["a", "b"] {
            out = out.text(port).text("Port").number(100);
        }
        out.text("b").0
    }

    #[test]
    fn devices() {
        let all = [sink(1), sink(2)].concat();
        let mut reader = Reader(&all);
        let one = reader.device(Kind::Sink).unwrap();
        assert_eq!((one.number, &*one.name, &*one.description, &*one.volumes, one.is_muted), (1, "one", "Speakers", &[NORMAL, 7][..], true));
        assert_eq!((one.is_monitor, one.card, one.port, &*one.properties["device.form_factor"], one.properties.len()), (false, None, Some(1), "headset", 2));
        assert_eq!(reader.device(Kind::Source).unwrap(), Device { number: 2, is_monitor: true, ..one });
        assert!(reader.0.is_empty());
        // Whatever comes, this must not crash.
        for end in 0..all.len() / 2 {
            assert!(Reader(&all[..end]).device(Kind::Sink).is_err());
        }
        for number in 0..all.len() * 256 {
            let (mut broken, at) = (all.clone(), number / 256);
            broken[at] = (number % 256) as u8;
            let _ = Reader(&broken).device(Kind::Sink);
            let _ = Reader(&broken[at..]).properties();
        }
    }
}
