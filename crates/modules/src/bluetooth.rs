// SPDX-FileCopyrightText: 2010 Alejandro Fiestas Olivares <afiestas@kde.org>
// SPDX-FileCopyrightText: 2010 Eduardo Robles Elvira <edulix@gmail.com>
// SPDX-FileCopyrightText: 2014-2015 David Rosca <nowrep@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Bluetooth as the user left it, and the questions of devices that want to connect. The service "bluez" does the rest.
use crate::host::Ready;
use crate::locked;
use crate::radio::{self, Radio};
use crate::{places, received, shown};
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use futures_lite::{StreamExt, future};
use saphirre_kde::ask::{Ask, Field, Window};
use saphirre_kde::bus::{self, Known, Properties, Tree};
use saphirre_kde::config::Config;
use saphirre_kde::notify::{Answer, Event, Shown, Words};
use saphirre_kde::service::{self, Offer, Place};
use saphirre_kde::text::{Texts, fill, html};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::message::Type;
use zbus::names::OwnedUniqueName;
use zbus::zvariant::{ObjectPath, Value};
use zbus::{Connection, DBusError, MatchRule, interface};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const AGENTS: Place = [BLUEZ, "/org/bluez", "org.bluez.AgentManager1"];
const DAEMON: Place = ["org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus"];
const MODULE: &str = "/modules/bluedevil";
const AGENT: &str = "/modules/bluedevil/Agent";
/// Phones that let us look at their files. Few of today's do.
const FILES: &str = "00001106-0000-1000-8000-00805F9B34FB";
/// Old Nokia phones have more to see somewhere else.
const NOKIA: &str = "00005005-0000-1000-8000-0002EE000001";
const SETTINGS: &str = "bluedevilglobalrc";
/// An adapter that has just come isn't always ready to be switched on.
const PAUSE: Duration = Duration::from_secs(1);
/// The longest time until we try again
const LONG: Duration = Duration::from_mins(1);

pub fn texts() -> Texts { Texts::load("bluedevil") }

/// What the user is asked
#[derive(Debug, DBusError)]
#[zbus(prefix = "org.bluez.Error")]
pub enum No {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
    Canceled(String),
}

fn rejected() -> No { No::Rejected("Rejected".into()) }

fn canceled() -> No { No::Canceled("Canceled".into()) }

/// Ends all questions at once.
#[derive(Clone)]
pub struct End(Arc<Mutex<(Sender<()>, Receiver<()>)>>);

impl Default for End {
    fn default() -> Self { Self(Arc::new(Mutex::new(async_channel::bounded(1)))) }
}

impl End {
    pub fn now(&self) { *locked(&self.0) = async_channel::bounded(1); }

    /// Closes when the next one comes.
    pub fn next(&self) -> Receiver<()> { locked(&self.0).1.clone() }
}

/// What `work` gives, unless the end comes first
async fn before<T>(end: Receiver<()>, work: impl Future<Output = Option<T>>) -> Option<T> { future::or(work, async { _ = end.recv().await; None }).await }

/// Which button somebody clicks on, and what our window needs to come to the front. Nothing if the message is closed.
pub async fn question(bus: &Connection, end: Receiver<()>, event: &str, words: Words) -> Option<(usize, Option<String>)> {
    let mut shown = Shown::new(bus, &Event::new("bluedevil", event), words).await.ok()??;
    let answer = before(end, async {
        Some(match shown.answer().await {
            Answer::Button(which, token) => Some((which, token)),
            _ => None,
        })
    }).await;
    if answer.is_none() {
        let _ = shown.close().await;
    }
    answer?
}

/// Whoever answers for the user has to say so each time that the service starts.
#[derive(Default)]
pub struct SignUp {
    /// Which one we have seen last, or that there was none
    seen: Option<Option<OwnedUniqueName>>,
    /// It didn't work. When to try again, and how long to wait after that.
    again: Option<(Instant, Duration)>,
}

pub enum Step {
    /// There is no service.
    Start,
    /// `is_new` if it's another one than before
    SignUp { is_new: bool },
}

impl SignUp {
    /// Until something is different, or it's time to try again
    pub async fn wait(&self, tree: &mut Tree) -> Result<()> {
        let late = async {
            _ = self.again.map_or_else(Timer::never, |(at, _)| Timer::at(at)).await;
            Ok(())
        };
        future::or(tree.next(), late).await
    }

    pub fn step(&mut self, known: &Known) -> Option<Step> {
        let now = known.owner.clone();
        if self.seen.as_ref() != Some(&now) {
            self.again = None;
            let is_there = now.is_some();
            self.seen = Some(now);
            return Some(if is_there { Step::SignUp { is_new: true } } else { Step::Start });
        }
        self.again.is_some_and(|(at, _)| at <= Instant::now()).then_some(Step::SignUp { is_new: false })
    }

    /// Whether we have to say that it hasn't worked: once is enough.
    pub fn done<T, E>(&mut self, how: Result<T, E>) -> Result<(), E> {
        let wait = self.again.map_or(PAUSE, |(_, wait)| wait);
        let is_first = self.again.is_none();
        let Err(e) = how else {
            self.again = None;
            return Ok(());
        };
        self.again = Some((Instant::now() + wait, (wait * 2).min(LONG)));
        if is_first { Err(e) } else { Ok(()) }
    }
}

#[derive(Clone)]
pub struct Bluetooth {
    pub session: Connection,
    system: Connection,
    known: Arc<Mutex<Known>>,
    /// Switched off
    off: Arc<AtomicBool>,
    /// The adapter that we use, for as long as it's switched on
    used: Arc<Mutex<Option<String>>>,
    end: End,
}

/// What kind of thing it is, where that is more exact than what bluez says
fn icon(device: &Properties) -> String {
    let class = bus::number(device, "Class") as u32;
    let icon = match (class >> 8 & 0x1f, class >> 2 & 0x3f) {
        (4, 1 | 2) => "audio-headset".into(),
        (4, 6) => "audio-headphones".into(),
        _ => bus::text(device, "Icon"),
    };
    if icon.is_empty() { "preferences-system-bluetooth".into() } else { icon }
}

fn services(device: &Properties) -> Vec<String> { bus::list::<String>(device, "UUIDs").into_iter().map(|u| u.to_uppercase()).collect() }

impl Bluetooth {
    /// All of one kind, with their paths
    pub fn all(&self, interface: &str) -> Vec<(String, Properties)> {
        let known = locked(&self.known);
        known.objects.iter().filter_map(|(path, o)| Some((path.clone(), copy(o.get(interface)?)))).collect()
    }

    fn devices(&self) -> Vec<(String, Properties)> { self.all(DEVICE) }

    fn adapters(&self) -> Vec<(String, Properties)> { self.all(ADAPTER) }

    /// One device can be known to more than one adapter. The better one is switched on.
    pub fn device(&self, address: &str) -> Option<(String, Properties)> {
        let adapters: BTreeSet<_> = self.adapters().into_iter().filter(|(_, a)| bus::yes(a, "Powered")).map(|(path, _)| path).collect();
        self.devices().into_iter().filter(|(_, d)| bus::text(d, "Address") == address).max_by_key(|(_, d)| bus::path(d, "Adapter").is_some_and(|a| adapters.contains(&a)))
    }

    /// The device that a file comes from
    pub fn sender(&self, adapter: &str, address: &str) -> Option<Properties> {
        let (adapter, _) = self.adapters().into_iter().find(|(_, a)| bus::text(a, "Address") == adapter)?;
        self.devices().into_iter().find(|(_, d)| bus::text(d, "Address") == address && bus::path(d, "Adapter").as_ref() == Some(&adapter)).map(|(_, d)| d)
    }

    fn is_on(&self) -> bool { !self.off.load(Ordering::Relaxed) && self.usable().is_some() }

    /// The search for devices has to end where it has begun, so another one doesn't take its place.
    fn usable(&self) -> Option<String> {
        let on: Vec<_> = self.adapters().into_iter().filter(|(_, a)| bus::yes(a, "Powered")).map(|(path, _)| path).collect();
        let mut used = locked(&self.used);
        if !used.as_ref().is_some_and(|u| on.contains(u)) {
            *used = on.into_iter().next();
        }
        used.clone()
    }

    fn name(&self, path: &ObjectPath) -> Result<String, No> {
        let known = locked(&self.known);
        known.objects.get(path.as_str()).and_then(|o| o.get(DEVICE)).map(|d| bus::text(d, "Alias")).ok_or_else(canceled)
    }

    async fn set(&self, path: &str, interface: &str, key: &str, value: bool) {
        let place = [BLUEZ, path, "org.freedesktop.DBus.Properties"];
        if let Err(e) = service::ask(&self.system, place, "Set", &(interface, key, Value::from(value))).await {
            eprintln!("can't set {key} of {path}: {e}");
        }
    }

    async fn switch(&self, off: bool) {
        // Without any radio, it may still come and has to know.
        if self.off.load(Ordering::Relaxed) != off || !off {
            radio::switch(off).await;
        }
    }

    /// Gives what it writes, too: nobody knows whether that works.
    fn save(&self) -> (Config, Receiver<Result<()>>) {
        let mut config = Config::open(SETTINGS);
        let off = self.off.load(Ordering::Relaxed);
        config.set_unless("General", "bluetoothBlocked", &off, false);
        if off {
            for key in config.keys("Adapters") {
                config.delete("Adapters", &key);
            }
        } else {
            for (_, adapter) in self.adapters() {
                config.set("Adapters", &key(&adapter), &bus::yes(&adapter, "Powered"));
            }
        }
        let connected: Vec<_> = self.devices().iter().filter(|(_, d)| bus::yes(d, "Connected")).map(|(_, d)| bus::text(d, "Address")).collect();
        config.set_unless("Devices", "connectedDevices", &connected, Vec::new());
        (config.clone(), config.save_soon())
    }

    async fn restore(&self, config: Config) {
        self.switch(config.get("General", "bluetoothBlocked", false)).await;
        for (path, adapter) in self.adapters() {
            if let Some(on) = config.text("Adapters", &key(&adapter)) {
                self.set(&path, ADAPTER, "Powered", on == "true").await;
            }
        }
        for address in config.get("Devices", "connectedDevices", Vec::<String>::new()) {
            if let Some((path, _)) = self.device(&address) {
                let system = self.system.clone();
                // Those that are far away take a while to fail.
                self.later("connecting", async move {
                    let _ = system.call_method(Some(BLUEZ), &*path, Some(DEVICE), "Connect", &()).await;
                    Ok(())
                });
            }
        }
    }

    /// Something that nobody has to wait for
    fn later(&self, name: &'static str, work: impl Future<Output = Result<()>> + Send + 'static) { crate::begin(&self.system, name, work); }

    /// As the user wants it at the start of a session
    async fn begin(&self) -> Result<()> {
        let mut config = Config::open(SETTINGS);
        let off = match config.get("General", "launchState", String::new()).as_str() {
            "enable" => false,
            "disable" => true,
            _ => {
                self.restore(config).await;
                return Ok(());
            }
        };
        if !off {
            self.switch(false).await;
        }
        // Adapters that come later do the same.
        config.set_unless("General", "bluetoothBlocked", &off, false);
        for (path, adapter) in self.adapters() {
            self.set(&path, ADAPTER, "Powered", !off).await;
            if off { config.delete("Adapters", &key(&adapter)) } else { config.set("Adapters", &key(&adapter), &true) }
        }
        if off {
            self.switch(true).await;
        }
        config.saved().await
    }

    async fn sign_up(&self) -> Result<()> {
        let agent = ObjectPath::from_static_str(AGENT)?;
        service::ask(&self.system, AGENTS, "RegisterAgent", &(&agent, "DisplayYesNo")).await?;
        service::ask(&self.system, AGENTS, "RequestDefaultAgent", &agent).await?;
        Ok(())
    }

    /// A phone with files is a place as long as it's connected.
    fn place(&self, device: &Properties) {
        if !services(device).iter().any(|s| s == FILES) {
            return;
        }
        let address = format!("obexftp://{}", bus::text(device, "Address").replace(':', "-").to_lowercase());
        if !bus::yes(device, "Connected") {
            return places::remove_one(&address);
        }
        let icon = icon(device);
        places::add(bus::text(device, "Alias"), address, if icon == "phone" { "smartphone".into() } else { icon });
    }

    async fn follow(&self, mut tree: Tree) -> Result<()> {
        let (mut begun, mut place, mut was_on) = (false, SignUp::default(), false);
        let (mut adapters, mut devices) = (BTreeSet::new(), BTreeMap::new());
        loop {
            place.wait(&mut tree).await?;
            for (path, adapter) in self.adapters() {
                if adapters.insert(path.clone()) {
                    let me = self.clone();
                    self.later("switching on an adapter", async move {
                        Timer::after(PAUSE).await;
                        let on = Config::open(SETTINGS).get("Adapters", &key(&adapter), true);
                        me.set(&path, ADAPTER, "Powered", on).await;
                        Ok(())
                    });
                }
            }
            let now = self.adapters();
            adapters.retain(|a| now.iter().any(|(path, _)| path == a));
            let now = self.devices();
            for (path, device) in &now {
                let is_connected = bus::yes(device, "Connected");
                let before = devices.insert(path.clone(), is_connected);
                if before != Some(is_connected) {
                    self.place(device);
                }
                if before.is_none() {
                    self.session.emit_signal(None::<&str>, "/", shown::INTERFACE, "FilesAdded", &"bluetooth:/").await?;
                }
            }
            devices.retain(|d, _| now.iter().any(|(path, _)| path == d));
            self.tidy(&mut was_on);
            let step = place.step(&locked(&self.known));
            match step {
                Some(Step::Start) => {
                    // Whoever has asked something is gone.
                    self.end.now();
                    // Without an adapter it doesn't start. It does as soon as there is one.
                    let _ = service::tell(&self.system, DAEMON, "StartServiceByName", &(BLUEZ, 0u32)).await;
                }
                Some(Step::SignUp { is_new }) => {
                    if is_new {
                        self.end.now();
                    }
                    if let Err(e) = place.done(self.sign_up().await) {
                        eprintln!("nobody answers for the user: {e:#}");
                    }
                    if !std::mem::replace(&mut begun, true) {
                        self.begin().await.unwrap_or_else(|e| eprintln!("the state of Bluetooth isn't saved: {e:#}"));
                    }
                }
                None => {}
            }
        }
    }

    /// Without Bluetooth, there are no files to see.
    fn tidy(&self, was_on: &mut bool) {
        let is_on = self.is_on();
        if std::mem::replace(was_on, is_on) && !is_on {
            places::remove_phones();
        }
    }

    async fn sleep(&self) -> Result<()> {
        let rule = MatchRule::builder().msg_type(Type::Signal).sender("org.freedesktop.login1")?.interface("org.freedesktop.login1.Manager")?.member("PrepareForSleep")?.build();
        let mut signals = service::listen(&self.system, rule).await?;
        let mut before = None;
        while let Some(message) = signals.next().await {
            if message?.body().deserialize::<bool>()? {
                let (config, saved) = self.save();
                before = Some(config);
                if let Ok(Err(e)) = saved.recv().await {
                    eprintln!("the state of Bluetooth isn't saved: {e:#}");
                }
            } else {
                self.restore(before.take().unwrap_or_else(|| Config::open(SETTINGS))).await;
            }
        }
        anyhow::bail!("the bus is gone")
    }
}

fn copy(all: &Properties) -> Properties { all.iter().filter_map(|(k, v)| Some((k.clone(), v.try_clone().ok()?))).collect() }

fn key(adapter: &Properties) -> String { format!("{}_powered", bus::text(adapter, "Address")) }

/// Bluez asks us through this what only the user knows.
struct Agent(Bluetooth);

impl Agent {
    /// Always about the device with this name
    async fn question(&self, event: &str, title: String, text: String, buttons: Vec<String>) -> Option<(usize, Option<String>)> {
        question(&self.0.session, self.0.end.next(), event, Words { title, text, buttons, stays: true, ..Words::default() }).await
    }

    async fn authorize(&self, device: &ObjectPath<'_>) -> Result<(), No> {
        let (texts, name) = (texts(), html(&self.0.name(device)?));
        let title = fill(&texts.get("@label %1 is the name of a Bluetooth device", "Access request from device “%1”"), &[&name]);
        let text = fill(&texts.get("Show a notification asking to authorize or deny access to this computer from Bluetooth.The %1 is the name of the bluetooth device", "%1 is requesting access to this computer"), &[&name]);
        let buttons = vec![
            texts.get("Button to trust a bluetooth remote device and authorize it to connect", "Trust and Authorize"),
            texts.get("Button to authorize a bluetooth remote device to connect", "Authorize Only"),
            texts.get("Deny access to a remote bluetooth device", "Deny"),
        ];
        match self.question("Authorize", title, text, buttons).await {
            Some((1, _)) => {
                let (me, path) = (self.0.clone(), device.to_string());
                self.0.later("trusting a device", async move {
                    me.set(&path, DEVICE, "Trusted", true).await;
                    Ok(())
                });
                Ok(())
            }
            Some((2, _)) => Ok(()),
            _ => Err(rejected()),
        }
    }

    /// Some devices have a PIN of their own, or want to know one from us.
    async fn pin(&self, device: &ObjectPath<'_>, pattern: &str) -> Result<String, No> {
        let (texts, name) = (texts(), self.0.name(device)?);
        let title = fill(&texts.get("@label %1 is the name of a Bluetooth device", "PIN for device “%1”"), &[&html(&name)]);
        let text = fill(&texts.get("Shown in a notification to announce that a PIN is needed to accomplish a pair action,%1 is the name of the bluetooth device", "PIN needed to pair with %1"), &[&html(&name)]);
        let button = texts.get("Notification button which once clicked, a dialog to introduce the PIN will be shown", "Introduce PIN");
        let (_, token) = self.question("RequestPin", title, text, vec![button]).await.ok_or_else(rejected)?;
        let ask = Ask {
            title: texts.get("Shown in the caption of a dialog where the user introduce the PIN", "Introduce PIN"),
            text: fill(&texts.get("Shown in a dialog which asks to introduce a PIN that will be used to pair a Bluetooth device,%1 is the name of the Bluetooth device",
                "In order to pair this computer with %1, you have to enter a PIN. Please do it below."), &[&name]),
            icon: "preferences-system-bluetooth".into(),
            fields: vec![Field { label: texts.get("", "PIN:"), open: true, pattern: pattern.into(), ..Field::default() }],
            ..Ask::default()
        };
        let end = self.0.end.next();
        let window = Window::open(&ask, token.as_deref()).await.inspect_err(|e| eprintln!("nobody can enter a PIN: {e:#}")).map_err(|_| rejected())?;
        Ok(before(end, window.reply()).await.ok_or_else(rejected)?.text().to_owned())
    }
}

#[interface(name = "org.bluez.Agent1")]
impl Agent {
    async fn request_pin_code(&self, device: ObjectPath<'_>) -> Result<String, No> { self.pin(&device, "[A-Za-z0-9]{1,16}").await }

    async fn request_passkey(&self, device: ObjectPath<'_>) -> Result<u32, No> { self.pin(&device, "[0-9]{1,6}").await?.parse().map_err(|_| rejected()) }

    async fn request_confirmation(&self, device: ObjectPath<'_>, passkey: u32) -> Result<(), No> {
        let (texts, name) = (texts(), html(&self.0.name(&device)?));
        let title = fill(&texts.get("@label %1 is the name of a Bluetooth device", "Verify PIN for device “%1”"), &[&name]);
        let text = fill(&texts.get("The text is shown in a notification to know if the PIN is correct,%1 is the remote bluetooth device and %2 is the pin", "%1 is asking if the PIN is correct: %2"), &[&name, &format!("{passkey:06}")]);
        let buttons = vec![texts.get("Notification button to know if the pin is correct or not", "PIN correct"), texts.get("Notification button to say that the PIN is wrong", "PIN incorrect")];
        self.question("RequestConfirmation", title, text, buttons).await.filter(|(which, _)| *which == 1).map(drop).ok_or_else(rejected)
    }

    async fn request_authorization(&self, device: ObjectPath<'_>) -> Result<(), No> { self.authorize(&device).await }

    async fn authorize_service(&self, device: ObjectPath<'_>, _uuid: &str) -> Result<(), No> { self.authorize(&device).await }

    // The window for new devices shows these itself.
    fn display_pin_code(&self, _device: ObjectPath<'_>, _pin: &str) {}

    fn display_passkey(&self, _device: ObjectPath<'_>, _passkey: u32, _entered: u16) {}

    fn cancel(&self) { self.0.end.now(); }

    fn release(&self) { self.0.end.now(); }
}

/// For the list of devices in file windows
struct Shop {
    bluetooth: Bluetooth,
    /// Ends the search for new devices.
    search: Arc<Mutex<Option<Sender<()>>>>,
}

type Info = BTreeMap<&'static str, String>;

fn info(path: &str, device: &Properties) -> Info {
    let text = |key| bus::text(device, key);
    Info::from([("name", text("Alias")), ("icon", icon(device)), ("address", text("Address")), ("UBI", path.into()), ("UUIDs", services(device).join(","))])
}

impl Bluetooth {
    async fn search(&self, on: bool) {
        let Some(adapter) = self.usable() else { return };
        let is_on = self.adapters().iter().any(|(path, a)| *path == adapter && bus::yes(a, "Discovering"));
        if on || is_on {
            let _ = service::ask(&self.system, [BLUEZ, &adapter, ADAPTER], if on { "StartDiscovery" } else { "StopDiscovery" }, &()).await;
        }
    }
}

#[interface(name = "org.kde.BlueDevil")]
impl Shop {
    #[zbus(name = "isOnline")]
    fn is_online(&self) -> bool { self.bluetooth.is_on() }

    #[zbus(name = "allDevices")]
    fn all_devices(&self) -> BTreeMap<String, Info> { self.bluetooth.devices().iter().map(|(path, d)| (bus::text(d, "Address"), info(path, d))).collect() }

    #[zbus(name = "device")]
    fn device(&self, address: &str) -> Info { self.bluetooth.device(address).map(|(path, d)| info(&path, &d)).unwrap_or_default() }

    /// For so many milliseconds, or without an end
    #[zbus(name = "startDiscovering")]
    async fn start_discovering(&self, time: u32) {
        self.bluetooth.search(true).await;
        if time > 0 && self.bluetooth.usable().is_some() {
            let (sender, stop) = async_channel::bounded(1);
            *locked(&self.search) = Some(sender);
            let me = self.bluetooth.clone();
            self.bluetooth.later("the search for devices", async move {
                let over = async {
                    Timer::after(Duration::from_millis(time.into())).await;
                    true
                };
                let stopped = async {
                    let _ = stop.recv().await;
                    false
                };
                if future::or(over, stopped).await {
                    me.search(false).await;
                }
                Ok(())
            });
        }
    }

    #[zbus(name = "stopDiscovering")]
    async fn stop_discovering(&self) {
        *locked(&self.search) = None;
        self.bluetooth.search(false).await;
    }
}

pub fn preferred_target(bluetooth: &Bluetooth, address: &str) -> &'static str {
    let is_nokia = bluetooth.device(address).is_some_and(|(_, d)| services(&d).iter().any(|s| s == NOKIA));
    if is_nokia { "pcsuite" } else { "ftp" }
}

/// Remembers at the end how everything was.
struct Memory(Bluetooth);

impl Drop for Memory {
    fn drop(&mut self) { drop(self.0.save()); }
}

async fn work(session: &Connection, system: &Connection, ready: Ready) -> Result<()> {
    let mut radio = Radio::open();
    let tree = Tree::new(system, BLUEZ, "/", Duration::ZERO).await?;
    let me = Bluetooth { session: session.clone(), system: system.clone(), known: tree.known(), off: Arc::new(radio.is_off().into()), used: Arc::default(), end: End::default() };
    let _memory = Memory(me.clone());
    let _agent = Offer::new(system, AGENT, Agent(me.clone())).await?;
    let _shop = Offer::new(session, MODULE, Shop { bluetooth: me.clone(), search: Arc::default() }).await?;
    let switches = async {
        let mut was_on = me.is_on();
        loop {
            radio.next().await;
            me.off.store(radio.is_off(), Ordering::Relaxed);
            me.tidy(&mut was_on);
        }
    };
    let files = received::run(&me, MODULE, ready);
    future::or(me.follow(tree), future::or(switches, future::or(me.sleep(), files))).await.context("Bluetooth")
}

pub async fn run(session: Connection, ready: Ready) -> Result<()> {
    let system = service::system().await?;
    service::drive(&system, work(&session, &system, ready)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons() {
        let device = |class: u32, icon: &str| Properties::from([("Class".into(), class.into()), ("Icon".into(), Value::from(icon).try_into().unwrap())]);
        assert_eq!(icon(&device(0x24_0404, "audio-card")), "audio-headset");
        assert_eq!(icon(&device(0x24_0418, "audio-card")), "audio-headphones");
        assert_eq!(icon(&device(0x24_0428, "audio-card")), "audio-card");
        assert_eq!(icon(&device(0x5a_020c, "phone")), "phone");
        assert_eq!(icon(&device(0, "")), "preferences-system-bluetooth");
    }
}
