// SPDX-FileCopyrightText: 2014-2015 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2019 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2023-2025 The plasma-pa authors
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (GPL-2.0-only OR GPL-3.0-only) AND GPL-3.0-or-later

//! Keys for the volume and the microphone, and what appears on the screen when something about them changes.
use crate::host::Ready;
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use futures_lite::{StreamExt, future, stream};
use saphirre_kde::config::Config;
use saphirre_kde::keys::{self, Keys, Move};
use saphirre_kde::service::{self, Offer, Place};
use saphirre_kde::sound::{self, Device, Kind, Listener, NORMAL, News, Properties, Sound};
use saphirre_kde::text::{self, Texts};
use saphirre_kde::watch::Watch;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use zbus::zvariant::{DynamicType, OwnedValue};
use zbus::{Connection, Task, interface};

const PATH: &str = "/modules/audioshortcutsservice";
const SCREEN: Place = ["org.kde.plasmashell", "/org/kde/osdService", "org.kde.osdService"];
/// The keys have always belonged to this one. People may have changed them.
const COMPONENT: &str = "kmix";
const SHIFT: i32 = 0x0200_0000;
const META: i32 = 0x1000_0000;
const MUTE: i32 = 0x0100_0071;
const TALK: &str = "push_to_talk";
const KEYS: [(&str, &str, &str, &[i32]); 9] = [
    ("increase_volume", "", "Increase Volume", &[0x0100_0072]),
    ("decrease_volume", "", "Decrease Volume", &[0x0100_0070]),
    ("increase_volume_small", "", "Increase Volume by 1%", &[SHIFT | 0x0100_0072]),
    ("decrease_volume_small", "", "Decrease Volume by 1%", &[SHIFT | 0x0100_0070]),
    ("increase_microphone_volume", "", "Increase Microphone Volume", &[0x0100_011d]),
    ("decrease_microphone_volume", "", "Decrease Microphone Volume", &[0x0100_011e]),
    ("mute", "", "Mute", &[MUTE]),
    ("mic_mute", "", "Mute Microphone", &[0x0100_0113, META | MUTE]),
    (TALK, "Microphone unmuted only while holding the key", "Push to talk", &[]),
];
/// The sound server makes this one up when there are no speakers.
const DUMMY: &str = "auto_null";
/// In a text that waits for the real number
const UNKNOWN: i32 = -1;
const SAMPLE: &str = "audio-volume-change";
/// These only show how loud it is.
const METERS: [&str; 4] = ["org.PulseAudio.pavucontrol", "org.gnome.VolumeControl", "org.kde.kmixd", "org.kde.plasma-pa"];
const PAUSE: Duration = Duration::from_secs(5);
const TRIES: u32 = 5;

fn setting(key: &str, other: bool) -> bool { Config::open("plasmaparc").get("General", key, other) }

/// Everything is muted at once, and later exactly that comes back which wasn't muted before.
struct Muting {
    settings: Config,
    on: &'static str,
    list: &'static str,
    devices: Vec<String>,
}

impl Muting {
    fn new(kind: Kind) -> Self {
        let (on, list) = if kind == Kind::Sink { ("GlobalMuteSinks", "GlobalMuteSinksMutedDevices") } else { ("GlobalMuteSources", "GlobalMuteSourcesMutedDevices") };
        let settings = Config::open("plasmaparc");
        let devices = settings.get("General", list, Vec::new());
        Self { settings, on, list, devices }
    }

    fn is_on(&self) -> bool { self.settings.get("General", self.on, false) }

    /// What has to change with this device
    fn apply(&mut self, device: &Device, on: bool) -> Option<bool> {
        // Each socket has its own volume.
        let id = format!("{}.{}", device.name, device.port.map_or(u32::MAX, |p| p as u32));
        if on {
            if device.is_muted {
                return None;
            }
            if !self.devices.contains(&id) {
                self.devices.push(id);
            }
            return Some(true);
        }
        let before = self.devices.len();
        self.devices.retain(|d| *d != id);
        (self.devices.len() != before).then_some(false)
    }

    async fn save(mut self, on: bool) {
        self.settings.set_unless("General", self.list, &self.devices, Vec::new());
        self.settings.set_unless("General", self.on, &on, false);
        if let Err(e) = self.settings.saved().await {
            eprintln!("which devices are muted: {e:#}");
        }
    }
}

#[derive(Default)]
struct State {
    is_connected: AtomicBool,
    is_trying: AtomicBool,
}

struct Shortcuts {
    state: Arc<State>,
    again: Sender<()>,
}

#[interface(name = "org.kde.plasma.audioshortcuts")]
impl Shortcuts {
    #[zbus(property, name = "contextConnected")]
    fn context_connected(&self) -> bool { self.state.is_connected.load(Ordering::Relaxed) }

    #[zbus(property, name = "contextAutoConnecting")]
    fn context_auto_connecting(&self) -> bool { self.state.is_trying.load(Ordering::Relaxed) }

    #[zbus(name = "reconnectContext")]
    fn reconnect_context(&self) { let _ = self.again.try_send(()); }
}

fn icon(device: &Device) -> &'static str {
    match device.properties.get("device.form_factor").map_or("", |f| f) {
        "internal" => "audio-card-symbolic",
        "speaker" => "audio-speakers-symbolic",
        "phone" | "handset" => "phone-symbolic",
        "tv" => "video-television-symbolic",
        "webcam" => "camera-web-symbolic",
        "microphone" => "audio-input-microphone-symbolic",
        "headset" => "audio-headset-symbolic",
        "headphone" => "audio-headphones-symbolic",
        "hands-free" => "hands-free-symbolic",
        "car" => "car-symbolic",
        "hifi" => "hifi-symbolic",
        "computer" => "computer-symbolic",
        "portable" => "portable-symbolic",
        _ => "",
    }
}

fn icon_for_volume(percent: i32, is_muted: bool) -> &'static str {
    match percent {
        _ if is_muted => "audio-volume-muted-symbolic",
        ..=0 => "audio-volume-muted-symbolic",
        1..=25 => "audio-volume-low-symbolic",
        26..=75 => "audio-volume-medium-symbolic",
        76..=100 => "audio-volume-high-symbolic",
        101..=125 => "audio-volume-high-warning-symbolic",
        _ => "audio-volume-high-danger-symbolic",
    }
}

/// How loud it is after so many percent more
fn stepped(volume: u32, more: i32, most: i32) -> u32 {
    // With the precision of KDE's
    let wanted = NORMAL as f32 * ((sound::percent(volume) + more) as f32 / 100.0);
    (wanted.round() as i64).clamp(0, i64::from(NORMAL) * i64::from(most) / 100) as u32
}

/// Whoever changes something about a device wants to hear it. When somebody plugs in headphones, the volume is another one,
/// too, but nobody has changed it: that must not switch on a microphone.
fn wants_to_hear(old: &Device, new: &Device) -> bool { old.port == new.port && (old.volumes != new.volumes || old.is_muted && !new.is_muted) }

struct Volume {
    bus: Connection,
    texts: Texts,
    sound: Sound,
    devices: BTreeMap<(Kind, u32), Device>,
    /// What we have changed since the server last said something about them
    coming: BTreeMap<(Kind, u32), Device>,
    listeners: BTreeMap<u32, Listener>,
    /// Names of the sink and the source that everybody uses
    defaults: [String; 2],
    /// The number of the sink that was the default the last time
    last: Option<u32>,
    /// A new default sink whose card may know how full its battery is
    waiting: Option<(u32, &'static str, String)>,
    /// Asks the headphones themselves. That can take long.
    asking: Option<Task<()>>,
    /// Somebody listens to these, but they are muted. The user knows it by now.
    reminded: BTreeSet<u32>,
    /// The theme of the sound that the server keeps
    theme: String,
}

impl Volume {
    fn default(&self, kind: Kind) -> Option<&Device> {
        let name = &self.defaults[usize::from(kind == Kind::Source)];
        self.all(kind).find(|d| d.name == *name)
    }

    fn all(&self, kind: Kind) -> impl Iterator<Item = &Device> { self.devices.iter().filter(move |((k, _), _)| *k == kind).map(|(_, d)| d) }

    /// Shows something on the screen for a moment.
    async fn show(&self, what: &str, with: &(impl Serialize + DynamicType)) {
        if let Err(e) = service::tell(&self.bus, SCREEN, what, with).await {
            eprintln!("nothing on the screen: {e}");
        }
    }

    async fn show_volume(&self, percent: i32, wanted: &str) {
        if setting(wanted, true) {
            self.show("volumeChanged", &(percent, if setting("RaiseMaximumVolume", false) { 150 } else { 100 })).await;
        }
    }

    async fn show_microphone(&self, percent: i32, wanted: &str) {
        if setting(wanted, true) {
            self.show("microphoneVolumeChanged", &percent).await;
        }
    }

    fn play(&mut self) {
        let Some(sink) = self.default(Kind::Sink).map(|s| s.name.clone()) else { return };
        if !setting("AudioFeedback", true) {
            return;
        }
        let theme = Config::open("kdeglobals").get("Sounds", "Theme", "ocean".to_owned());
        if theme != self.theme {
            // It would play the old one for ever.
            self.sound.forget(SAMPLE);
            self.theme = theme;
        }
        self.sound.play(SAMPLE, &sink);
    }

    /// Finds the sound, has the server keep it, and plays it.
    fn play_first(&self) {
        let theme = format!("canberra.xdg-theme.name={}", self.theme);
        if let Err(e) = crate::start("canberra-gtk-play", &["--id", SAMPLE, "--cache-control", "permanent", "--property", "media.role=alert", "--property", &theme], None) {
            eprintln!("no sound: {e:#}");
        }
    }

    /// With everything that we have changed. Somebody can press a key twice before the server has answered.
    fn soon(&mut self, kind: Kind, number: u32) -> Option<&mut Device> {
        let now = self.devices.get(&(kind, number))?;
        Some(self.coming.entry((kind, number)).or_insert_with(|| now.clone()))
    }

    fn set_muted(&mut self, kind: Kind, number: u32, is_muted: bool) {
        self.sound.set_muted(kind, number, is_muted);
        if let Some(device) = self.soon(kind, number) {
            device.is_muted = is_muted;
        }
    }

    fn change(&mut self, kind: Kind, more: i32) -> Option<i32> {
        let number = self.default(kind)?.number;
        let device = self.soon(kind, number)?.clone();
        let new = stepped(device.volume(), more, if setting("RaiseMaximumVolume", false) { 150 } else { 100 });
        let percent = sound::percent(new);
        // In this order, nobody sees the old volume again.
        self.sound.set_volume(kind, &device, new);
        self.soon(kind, number)?.volumes = device.scaled(new);
        self.set_muted(kind, number, percent == 0);
        Some(percent)
    }

    /// Mutes everything, or brings back what was muted that way.
    async fn mute_all(&mut self, kind: Kind, on: bool) {
        let mut muting = Muting::new(kind);
        let changes: Vec<_> = self.all(kind).filter_map(|d| Some((d.number, muting.apply(self.coming.get(&(kind, d.number)).unwrap_or(d), on)?))).collect();
        for (number, muted) in changes {
            self.set_muted(kind, number, muted);
        }
        muting.save(on).await;
    }

    async fn mute(&mut self, kind: Kind, on: bool) {
        self.mute_all(kind, on).await;
        let percent = if on { Some(0) } else { self.default(kind).map(Device::percent) };
        let Some(percent) = percent else { return };
        if kind == Kind::Source {
            return self.show_microphone(percent, "MuteOsd").await;
        }
        self.show_volume(percent, "MuteOsd").await;
        if !on {
            self.play();
        }
    }

    async fn press(&mut self, key: &str, is_held: bool) {
        let step = Config::open("plasmaparc").get("General", "VolumeStep", 5);
        match key {
            "increase_volume" | "decrease_volume" | "increase_volume_small" | "decrease_volume_small" => {
                let step = if key.ends_with("small") { 1 } else { step };
                if let Some(percent) = self.change(Kind::Sink, if key.starts_with("in") { step } else { -step }) {
                    self.show_volume(percent, "VolumeOsd").await;
                    self.play();
                }
            }
            "increase_microphone_volume" | "decrease_microphone_volume" => {
                if let Some(percent) = self.change(Kind::Source, if key.starts_with("in") { step } else { -step }) {
                    self.show_microphone(percent, "MicrophoneSensitivityOsd").await;
                }
            }
            // Who holds one of these doesn't want it on and off and on again.
            _ if is_held => {}
            "mute" => self.mute(Kind::Sink, !Muting::new(Kind::Sink).is_on()).await,
            "mic_mute" => self.mute(Kind::Source, !Muting::new(Kind::Source).is_on()).await,
            TALK => self.talk(true).await,
            _ => {}
        }
    }

    async fn talk(&mut self, on: bool) {
        self.mute_all(Kind::Source, !on).await;
        if !setting("PushToTalkOsd", true) {
            return;
        }
        if on {
            let text = self.texts.get("Push to talk button depressed, microphone unmuted", "Speak…");
            self.show("showText", &("irc-voice", text)).await;
        } else {
            self.show("hide", &()).await;
        }
    }

    fn name(&self, device: &Device) -> String {
        [&device.description, &device.name].into_iter().find(|n| !n.is_empty()).cloned().unwrap_or_else(|| self.texts.get("", "Device name not found"))
    }

    fn with_battery(&self, name: &str, percent: i32) -> String {
        text::fill(&self.texts.get("Device name (Battery percent)", "%1 (%2% Battery)"), &[name, &percent.to_string()])
    }

    /// Something else plays the sound now.
    async fn look_at_default(&mut self) {
        let sink = self.default(Kind::Sink).cloned();
        let now = sink.as_ref().map(|s| s.number);
        if now == self.last {
            return;
        }
        let before = std::mem::replace(&mut self.last, now);
        (self.waiting, self.asking) = (None, None);
        // Not at the start, and not if the sound was gone altogether.
        let (Some(sink), true, true) = (sink, before.is_some(), setting("DefaultOutputDeviceOsd", true)) else { return };
        let icon = icon(&sink);
        if sink.name == DUMMY {
            let text = self.texts.get("", "No output device");
            return self.show("showText", &(if icon.is_empty() { "audio-volume-muted" } else { icon }, text)).await;
        }
        let icon = if icon.is_empty() { icon_for_volume(sink.percent(), sink.is_muted) } else { icon };
        let name = self.name(&sink);
        match sink.card {
            Some(card) => {
                self.sound.card(card);
                self.waiting = Some((card, icon, name));
            }
            None => self.show("showText", &(icon, name)).await,
        }
    }

    async fn know_card(&mut self, card: u32, properties: &Properties) {
        let Some((_, icon, name)) = self.waiting.take_if(|(c, ..)| *c == card) else { return };
        let battery = properties.get("bluetooth.battery").and_then(|b| b.replace('%', "").parse().ok());
        let headphones = properties.get("api.bluez5.path").filter(|p| !p.is_empty());
        let text = match (battery, headphones) {
            (Some(percent), _) => self.with_battery(&name, percent),
            (None, Some(path)) => {
                let (bus, path, full) = (self.bus.clone(), path.clone(), self.with_battery(&name, UNKNOWN));
                let ask = async move {
                    let text = battery_of(&path).await.map_or(name, |p| full.replace(&UNKNOWN.to_string(), &p.to_string()));
                    let _ = service::tell(&bus, SCREEN, "showText", &(icon, text)).await;
                };
                self.asking = Some(self.bus.executor().spawn(ask, "how full the headphones are"));
                return;
            }
            _ => name,
        };
        self.show("showText", &(icon, text)).await;
    }

    async fn know_device(&mut self, kind: Kind, device: Device) {
        let ours = self.coming.remove(&(kind, device.number));
        let old = self.devices.insert((kind, device.number), device.clone());
        if let Some(old) = &old {
            // Everybody has seen what we have changed.
            let is_louder = ours.as_ref().unwrap_or(old).volumes != device.volumes;
            if wants_to_hear(old, &device) && Muting::new(kind).is_on() {
                self.mute(kind, false).await;
            }
            if is_louder && kind == Kind::Sink && self.last == Some(device.number) {
                self.show_volume(device.percent(), "VolumeOsd").await;
            }
            if !device.is_muted && kind == Kind::Source {
                self.reminded.remove(&device.number);
            }
        }
        // It is new, or has another socket.
        if old.is_none_or(|o| o.port != device.port) {
            let mut muting = Muting::new(kind);
            let on = muting.is_on();
            if let Some(muted) = muting.apply(&device, on) {
                self.set_muted(kind, device.number, muted);
                muting.save(on).await;
            }
        }
        self.look_at_default().await;
    }

    /// Somebody listens, but the microphone is muted.
    async fn remind(&mut self, listener: &Listener) {
        if !setting("MutedMicrophoneReminderOsd", true) {
            return self.reminded.clear();
        }
        let is_meter = listener.properties.get("application.id").is_some_and(|id| METERS.contains(&&**id));
        let Some(source) = self.devices.get(&(Kind::Source, listener.source)).filter(|_| !listener.is_paused && !is_meter) else { return };
        if !source.is_muted {
            self.reminded.remove(&source.number);
        } else if self.reminded.insert(source.number) {
            if self.all(Kind::Source).count() > 1 {
                let text = text::fill(&self.texts.get("Microphone name: is currently muted (osd, keep short)", "%1: Muted"), &[&self.name(source)]);
                self.show("showText", &("microphone-sensitivity-muted", text)).await;
            } else {
                self.show("microphoneVolumeChanged", &0).await;
            }
        }
    }

    async fn know(&mut self, news: News) {
        match news {
            News::Device(kind, device) => self.know_device(kind, device).await,
            News::NoDevice(kind, number) => {
                self.devices.remove(&(kind, number));
                self.coming.remove(&(kind, number));
                if kind == Kind::Source {
                    self.reminded.remove(&number);
                }
                self.look_at_default().await;
            }
            News::Defaults(names) => {
                self.defaults = names;
                self.look_at_default().await;
            }
            News::Listener(listener) => {
                let old = self.listeners.insert(listener.number, listener.clone());
                if old.is_none_or(|o| o.is_paused != listener.is_paused) {
                    self.remind(&listener).await;
                }
            }
            News::NoListener(number) => _ = self.listeners.remove(&number),
            News::Card(card, properties) => self.know_card(card, &properties).await,
            News::NoSample(_) => self.play_first(),
        }
    }
}

/// Bluetooth headphones that say how full they are
async fn battery_of(path: &str) -> Result<u8> {
    let system = service::system().await?;
    let place = ["org.bluez", path, "org.freedesktop.DBus.Properties"];
    let reply = service::drive(&system, service::ask(&system, place, "Get", &("org.bluez.Battery1", "Percentage"))).await?;
    Ok(reply.body().deserialize::<OwnedValue>()?.try_into()?)
}

fn keys(bus: &Connection) -> Keys {
    let texts = Texts::load("kcm_pulseaudio");
    Keys::new(bus, KEYS.map(|(id, context, name, keys)| ([COMPONENT.into(), id.into(), texts.get("", "Audio Volume"), texts.get(context, name)], keys.to_vec())))
}

/// Somebody has pressed this key or let it go while there was no sound server. The next one hears of it.
async fn talk_later(bus: &Connection, on: bool) {
    Muting::new(Kind::Source).save(!on).await;
    if !on && setting("PushToTalkOsd", true) {
        let _ = service::tell(bus, SCREEN, "hide", &()).await;
    }
}

enum Event {
    Press(String, bool),
    Release(String),
    /// The window manager has started again.
    Forgotten,
}

/// As long as there is a sound server, and nobody wants a new connection
async fn work(volume: &mut Volume, events: &mut (impl futures_lite::Stream<Item = Event> + Unpin), again: &Receiver<()>, keys: &Keys, is_talking: &mut bool) -> Result<()> {
    loop {
        enum Next {
            News(News),
            Event(Event),
            Again,
        }
        let wishes = async { Ok(Next::Event(events.next().await.context("the bus is gone")?)) };
        let again = async { Ok(again.recv().await.map(|()| Next::Again)?) };
        let next = future::or(wishes, future::or(async { volume.sound.next().await.map(Next::News) }, again)).await?;
        match next {
            Next::News(news) => volume.know(news).await,
            Next::Event(Event::Press(key, is_held)) => {
                *is_talking |= key == TALK;
                volume.press(&key, is_held).await;
            }
            Next::Event(Event::Release(key)) if key == TALK => {
                *is_talking = false;
                volume.talk(false).await;
            }
            Next::Event(Event::Release(_)) => {}
            Next::Event(Event::Forgotten) => {
                // Nobody says any more when the key is let go.
                if std::mem::take(is_talking) {
                    volume.talk(false).await;
                }
                keys.register(false).await;
            }
            Next::Again => return Ok(()),
        }
    }
}

pub async fn run(bus: Connection, ready: Ready) -> Result<()> {
    let (state, (again, wishes)) = (Arc::<State>::default(), async_channel::bounded(1));
    let _own = Offer::new(&bus, PATH, Shortcuts { state: state.clone(), again }).await?;
    let moves = keys::moves(&bus, COMPONENT).await?.map(|(key, how)| if how == Move::Up { Event::Release(key) } else { Event::Press(key, how == Move::Held) });
    let forgotten = keys::forgotten(&bus).await?.map(|()| Event::Forgotten);
    let mut events = std::pin::pin!(stream::or(moves, forgotten));
    drop(ready);
    let keys = keys(&bus);
    keys.register(true).await;
    let mut is_talking = false;
    let object = bus.object_server().interface::<_, Shortcuts>(PATH).await?;
    let tell = async |connected: bool, trying: bool| -> Result<()> {
        if state.is_connected.swap(connected, Ordering::Relaxed) != connected {
            object.get().await.context_connected_changed(object.signal_emitter()).await?;
        }
        if state.is_trying.swap(trying, Ordering::Relaxed) != trying {
            object.get().await.context_auto_connecting_changed(object.signal_emitter()).await?;
        }
        Ok(())
    };
    let place = sound::place();
    let server = place.as_ref().map(|p| Watch::links(std::slice::from_ref(p))).transpose()?;
    let mut tries = 0;
    loop {
        match Sound::new("Saphirre").await {
            Ok(sound) => {
                tell(true, false).await?;
                tries = 0;
                let mut volume = Volume { bus: bus.clone(), texts: Texts::load("kcm_pulseaudio"), sound, devices: BTreeMap::new(), coming: BTreeMap::new(), listeners: BTreeMap::new(), defaults: Default::default(), last: None, waiting: None, asking: None, reminded: BTreeSet::new(), theme: String::new() };
                let Err(e) = work(&mut volume, &mut events, &wishes, &keys, &mut is_talking).await else { continue };
                eprintln!("no sound any more: {e:#}");
            }
            Err(_) if tries < TRIES => tries += 1,
            Err(e) => eprintln!("no sound server: {e:#}"),
        }
        tell(false, tries < TRIES).await?;
        // Somebody may start it later, or wants us to try again.
        let wish = async { Ok(wishes.recv().await?) };
        let started = async {
            match &server {
                Some(server) => server.next().await.map(|_| ()),
                None => future::pending().await,
            }
        };
        let late = async {
            if tries >= TRIES {
                future::pending::<()>().await;
            }
            // It may only have started again.
            Timer::after(if tries == 0 { PAUSE / 10 } else { PAUSE }).await;
            Ok(())
        };
        let lost = async {
            // Without a server, only these matter.
            while let Some(event) = events.next().await {
                let is_key = |key: &str| key == TALK;
                match event {
                    Event::Press(key, false) if is_key(&key) => (is_talking, _) = (true, talk_later(&bus, true).await),
                    Event::Release(key) if is_key(&key) => (is_talking, _) = (false, talk_later(&bus, false).await),
                    Event::Forgotten => {
                        if std::mem::take(&mut is_talking) {
                            talk_later(&bus, false).await;
                        }
                        keys.register(false).await;
                    }
                    _ => {}
                }
            }
            anyhow::bail!("the bus is gone")
        };
        future::or(future::or(wish, started), future::or(late, lost)).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps() {
        let percent = |from: i32, more, most| sound::percent(stepped((f64::from(from) * 655.36).round() as u32, more, most));
        assert_eq!([percent(50, 5, 100), percent(98, 5, 100), percent(3, -5, 100), percent(98, 5, 150), percent(130, -5, 100)], [55, 100, 0, 103, 100]);
        assert_eq!(stepped(NORMAL, 0, 100), NORMAL);
    }

    #[test]
    fn who_wants_to_hear() {
        let device = |volume, is_muted, port| Device { volumes: vec![volume], is_muted, port, ..Device::default() };
        let old = device(5, true, Some(1));
        assert!(wants_to_hear(&old, &device(6, true, Some(1))) && wants_to_hear(&old, &device(5, false, Some(1))));
        assert!(!wants_to_hear(&old, &old) && !wants_to_hear(&device(5, false, None), &old));
        // Headphones with a microphone
        assert!(!wants_to_hear(&old, &device(6, false, Some(2))));
    }

    #[test]
    fn muting() {
        let mut all = Muting { settings: Config::at("x", "/nowhere".into(), Vec::new(), false), on: "a", list: "b", devices: vec!["old.0".into()] };
        let device = |name: &str, is_muted, port| Device { name: name.into(), is_muted, port, ..Device::default() };
        assert_eq!([all.apply(&device("one", false, Some(1)), true), all.apply(&device("two", true, None), true), all.apply(&device("three", false, None), true)], [Some(true), None, Some(true)]);
        assert_eq!(all.devices, ["old.0", "one.1", "three.4294967295"]);
        assert_eq!([all.apply(&device("one", true, Some(1)), false), all.apply(&device("two", true, None), false)], [Some(false), None]);
        assert_eq!(all.devices, ["old.0", "three.4294967295"]);
    }
}
