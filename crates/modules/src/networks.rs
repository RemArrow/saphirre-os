// SPDX-FileCopyrightText: 2009 Dario Freddi <drf54321@gmail.com>
// SPDX-FileCopyrightText: 2009 Will Stephenson <wstephenson@kde.org>
// SPDX-FileCopyrightText: 2013 Daniel Nicoletti <dantti12@gmail.com>
// SPDX-FileCopyrightText: 2013 Lukas Tinkl <ltinkl@redhat.com>
// SPDX-FileCopyrightText: 2013-2016 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2020 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (LGPL-2.1-only OR LGPL-3.0-only) AND GPL-3.0-or-later

//! Tells when a network comes and goes, or wants something from the user. NetworkManager does the rest.
use crate::host::Ready;
use crate::secrets::{AGENT, Agent, Turn};
use crate::{locked, modems, phones};
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Timer;
use futures_lite::{Stream, StreamExt, future, stream};
use saphirre_kde::bus::{self, Known, Properties, Tree};
use saphirre_kde::config::Config;
use saphirre_kde::notify::{Answer, Event, PLACE, Shown, Words};
use saphirre_kde::service::{self, Offer, Place};
use saphirre_kde::text::{Texts, fill, html};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::message::Type;
use zbus::{Connection, MatchRule, Message, fdo, interface};

pub const NETWORKS: &str = "org.freedesktop.NetworkManager";
pub const MODULE: &str = "/modules/networkmanagement";
/// Its own name, and that of its interfaces
pub const NAME: &str = "org.kde.plasmanetworkmanagement";
pub const SETTINGS: &str = "plasma-nm";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const VPN: &str = "org.freedesktop.NetworkManager.VPN.Connection";
const AGENTS: Place = [NETWORKS, "/org/freedesktop/NetworkManager/AgentManager", "org.freedesktop.NetworkManager.AgentManager"];
const LOGIN: &str = "org.freedesktop.login1.Manager";
const PROGRAM: &str = "networkmanagement";
/// After the start, after waking up, and before something is wrong with the internet
const A_WHILE: Duration = Duration::from_secs(10);
/// So often we offer NetworkManager to ask for passwords, with longer and longer breaks.
const TRIES: u32 = 10;

/// Whether the internet can be reached
const PORTAL: u32 = 2;
const LIMITED: u32 = 3;
/// How far a connection is
const BEGINS: u32 = 1;
const IS_ON: u32 = 2;
const IS_OFF: u32 = 4;
/// How far a device is
const WORKS: u32 = 100;
const FAILED: u32 = 120;

/// Why a device has failed, where that is worth a message. The second one is for the translation.
const REASONS: &[(u32, &str, &str)] = &[
    (4, "ConfigFailedReason", "The device could not be configured"),
    (5, "ConfigUnavailableReason", "IP configuration was unavailable"),
    (6, "ConfigExpiredReason", "IP configuration expired"),
    (7, "NoSecretsReason", "No secrets were provided"),
    (8, "AuthSupplicantDisconnectReason", "Authorization supplicant disconnected"),
    (9, "AuthSupplicantConfigFailedReason", "Authorization supplicant's configuration failed"),
    (10, "AuthSupplicantFailedReason", "Authorization supplicant failed"),
    (11, "AuthSupplicantTimeoutReason", "Authorization supplicant timed out"),
    (12, "PppStartFailedReason", "PPP failed to start"),
    (13, "PppDisconnectReason", "PPP disconnected"),
    (14, "PppFailedReason", "PPP failed"),
    (15, "DhcpStartFailedReason", "DHCP failed to start"),
    (16, "DhcpErrorReason", "A DHCP error occurred"),
    (17, "DhcpFailedReason", "DHCP failed "),
    (18, "SharedStartFailedReason", "The shared service failed to start"),
    (19, "SharedFailedReason", "The shared service failed"),
    (20, "AutoIpStartFailedReason", "The auto IP service failed to start"),
    (21, "AutoIpErrorReason", "The auto IP service reported an error"),
    (22, "AutoIpFailedReason", "The auto IP service failed"),
    (23, "ModemBusyReason", "The modem is busy"),
    (24, "ModemNoDialToneReason", "The modem has no dial tone"),
    (25, "ModemNoCarrierReason", "The modem shows no carrier"),
    (26, "ModemDialTimeoutReason", "The modem dial timed out"),
    (27, "ModemDialFailedReason", "The modem dial failed"),
    (28, "ModemInitFailedReason", "The modem could not be initialized"),
    (29, "GsmApnSelectFailedReason", "The GSM APN could not be selected"),
    (30, "GsmNotSearchingReason", "The GSM modem is not searching"),
    (31, "GsmRegistrationDeniedReason", "GSM network registration was denied"),
    (32, "GsmRegistrationTimeoutReason", "GSM network registration timed out"),
    (33, "GsmRegistrationFailedReason", "GSM registration failed"),
    (34, "GsmPinCheckFailedReason", "The GSM PIN check failed"),
    (35, "FirmwareMissingReason", "Device firmware is missing"),
    (36, "DeviceRemovedReason", "The device was removed"),
    (37, "SleepingReason", "The networking system is now sleeping"),
    (38, "ConnectionRemovedReason", "The connection was removed"),
    (40, "CarrierReason", "The cable was disconnected"),
    (43, "ModemNotFoundReason", "The modem could not be found"),
    (44, "BluetoothFailedReason", "The bluetooth connection failed or timed out"),
    (45, "GsmSimNotInserted", "GSM Modem's SIM Card not inserted"),
    (46, "GsmSimPinRequired", "GSM Modem's SIM Pin required"),
    (47, "GsmSimPukRequired", "GSM Modem's SIM Puk required"),
    (48, "GsmSimWrong", "GSM Modem's SIM wrong"),
    (49, "InfiniBandMode", "InfiniBand device does not support connected mode"),
    (50, "DependencyFailed", "A dependency of the connection failed"),
    (51, "Br2684Failed", "Problem with the RFC 2684 Ethernet over ADSL bridge"),
    (52, "ModemManagerUnavailable", "ModemManager not running"),
    (54, "SecondaryConnectionFailed", "A secondary connection of the base connection failed"),
    (55, "DcbFcoeFailed", "DCB or FCoE setup failed"),
    (56, "TeamdControlFailed", "teamd control failed"),
    (57, "ModemFailed", "Modem failed or no longer available"),
    (58, "ModemAvailable", "Modem now ready and available"),
    (59, "SimPinIncorrect", "The SIM PIN was incorrect"),
    (60, "NewActivation", "A new connection activation was enqueued"),
    (61, "ParentChanged", "The device's parent changed"),
    (62, "ParentManagedChanged", "The device parent's management changed"),
];

fn why(texts: &Texts, reason: u32) -> Option<String> {
    // Newer reasons have no text yet. Then it can only be said that it doesn't work.
    let (_, name, text) = REASONS.iter().find(|(number, ..)| *number == reason).or_else(|| REASONS.first().filter(|_| reason > 62))?;
    Some(texts.get(&format!("@info:status Notification when the device failed due to {name}"), text))
}

/// What people call a device
fn title(device: &Properties) -> String {
    let name = bus::text(device, "Interface");
    let text = match bus::number(device, "DeviceType") as u32 {
        1 => "Wired Interface (%1)",
        2 => "Wireless Interface (%1)",
        5 => "Bluetooth (%1)",
        8 => "Modem (%1)",
        11 => "VLan (%1)",
        12 => "ADSL (%1)",
        13 => "Bridge (%1)",
        32 => "Loopback Interface (%1)",
        _ => return name,
    };
    fill(&Texts::load("plasmanetworkmanagement-libs").get("", text), &[&name])
}

/// Programs make these for themselves, for example for containers.
fn is_quiet(kind: &str) -> bool { ["bond", "bridge", "dummy", "generic", "infiniband", "loopback", "macvlan", "team", "tun", "veth", "vlan"].contains(&kind) }

/// What became of a VPN: the event, the text, and whether something is wrong
fn vpn(state: u32, reason: u32) -> Option<(&'static str, &'static str, bool)> {
    let (event, text) = match state {
        5 => ("ConnectionActivated", "VPN connection '%1' activated."),
        6 => ("FailedToActivateConnection", "VPN connection '%1' failed to activate."),
        7 => ("ConnectionDeactivated", "VPN connection '%1' deactivated."),
        _ => return None,
    };
    let better = match reason {
        2 => "VPN connection '%1' deactivated.",
        3 => "VPN connection '%1' was deactivated because the device it was using was disconnected.",
        4 => "The service providing the VPN connection '%1' was stopped.",
        5 => "The IP config of the VPN connection '%1', was invalid.",
        6 => "The connection attempt to the VPN service timed out.",
        7 => "A timeout occurred while starting the service providing the VPN connection '%1'.",
        8 => "Starting the service providing the VPN connection '%1' failed.",
        9 => "Necessary secrets for the VPN connection '%1' were not provided.",
        10 => "Authentication to the VPN server failed.",
        11 => "The connection was deleted.",
        _ => text,
    };
    Some((event, better, !(state == 5 || state == 7 && reason == 2)))
}

/// A connection that is on, or on its way
struct Active {
    id: String,
    uuid: String,
    kind: String,
    is_vpn: bool,
    state: u32,
}

impl From<&Properties> for Active {
    fn from(p: &Properties) -> Self {
        Self { id: bus::text(p, "Id"), uuid: bus::text(p, "Uuid"), kind: bus::text(p, "Type"), is_vpn: bus::yes(p, "Vpn"), state: bus::number(p, "State") as u32 }
    }
}

struct Networks {
    session: Connection,
    system: Connection,
    known: Arc<Mutex<Known>>,
    agent: Agent,
    texts: Texts,
    began: Instant,
    /// Messages by what they are about
    shown: HashMap<String, Shown>,
    active: BTreeMap<String, Active>,
    /// Names of devices and connections, also of those that have just gone
    names: BTreeMap<String, String>,
    is_there: bool,
    /// Whether it can take us on already
    has_agents: bool,
    /// When to offer that we ask for passwords
    sign_up: Option<Instant>,
    /// How often that has failed
    tries: u32,
    falls_asleep: bool,
    /// What was on before
    before: BTreeSet<String>,
    /// When it's time to look whether everything is on again
    awake: Option<Instant>,
    internet: Option<u32>,
    /// When to tell that there is no internet
    limited: Option<Instant>,
    /// The message about that. Without its sender, it closes.
    web: Option<Sender<()>>,
}

async fn wait(until: Option<Instant>) {
    match until {
        Some(until) => drop(Timer::at(until).await),
        None => future::pending().await,
    }
}

impl Networks {
    fn text(&self, text: &str, with: &str) -> String { fill(&self.texts.get("", text), &[with]) }

    /// Changes the one about the same, if it's still open.
    async fn tell(&mut self, about: &str, event: &str, words: Words) -> Result<()> {
        if !Config::open(SETTINGS).get("General", "ConnectionNotificationsEnabled", true) {
            return Ok(());
        }
        self.shown.retain(|_, s| s.is_open());
        let event = Event::new(PROGRAM, event);
        if let Some(shown) = self.shown.get(about) {
            return shown.change(&event, words).await;
        }
        let shown = Shown::new(&self.session, &event, words).await?;
        self.shown.extend(shown.map(|s| (about.to_owned(), s)));
        Ok(())
    }

    async fn switched(&mut self, connection: &Active) -> Result<()> {
        let (event, text, icon) = match connection.state {
            IS_ON => {
                // Nobody has done that just now.
                if self.began.elapsed() < A_WHILE || self.before.contains(&connection.uuid) {
                    return Ok(());
                }
                let icon = match &*connection.kind {
                    "802-11-wireless" => "network-wireless-on",
                    "802-3-ethernet" => "network-wired-activated",
                    "wireguard" => "network-vpn",
                    _ => "dialog-information",
                };
                ("ConnectionActivated", "Connection '%1' activated.", icon)
            }
            IS_OFF => {
                if self.falls_asleep {
                    self.limited = None;
                    return Ok(());
                }
                if self.awake.is_some() {
                    return Ok(());
                }
                let icon = match &*connection.kind {
                    "802-11-wireless" => "network-wireless-disconnected",
                    "802-3-ethernet" => "network-unavailable",
                    _ => "dialog-warning",
                };
                ("ConnectionDeactivated", "Connection '%1' deactivated.", icon)
            }
            _ => return Ok(()),
        };
        let words = Words { title: connection.id.clone(), text: html(&self.text(text, &connection.id)), icon: icon.into(), ..Words::default() };
        self.tell(&connection.id, event, words).await
    }

    /// The internet can be reached now, or not.
    fn reached(&mut self, internet: u32) {
        self.web = None;
        if internet == LIMITED {
            self.limited.get_or_insert_with(|| Instant::now() + A_WHILE);
            return;
        }
        self.limited = None;
        if internet == PORTAL {
            let known = locked(&self.known);
            let manager = known.objects.get(ROOT).and_then(|o| o.get(NETWORKS));
            let name = manager.and_then(|m| bus::path(m, "PrimaryConnection")).and_then(|p| self.active.get(&p)).map(|a| a.id.clone());
            let address = manager.map(|m| bus::text(m, "ConnectivityCheckUri")).unwrap_or_default();
            drop(known);
            let say = |text: &str| self.texts.get("", text);
            let words = Words {
                title: name.unwrap_or_else(|| say("Network authentication")),
                text: say("You need to log into this network"),
                buttons: vec![say("Log in")],
                stays: true,
                ..Words::default()
            };
            self.show("CaptivePortal", words, address);
        }
    }

    /// With a button that opens `address`
    fn show(&mut self, event: &'static str, words: Words, address: String) {
        let (here, over) = async_channel::bounded::<()>(1);
        self.web = Some(here);
        let bus = self.session.clone();
        crate::begin(&self.session, "a message about the internet", async move {
            let mut panels = service::owners(&bus, &[(0, PLACE[0])]).await?;
            loop {
                match Shown::new(&bus, &Event::new(PROGRAM, event), words.clone()).await {
                    Ok(None) => return Ok(()),
                    Ok(Some(mut shown)) => {
                        let answer = future::or(async { Some(shown.answer().await) }, async { _ = over.recv().await; None });
                        match answer.await {
                            Some(Answer::Button(1, token)) => return crate::start("kde-open", &[&address], token),
                            Some(Answer::Gone) => {}
                            Some(_) => return Ok(()),
                            None => return shown.close().await,
                        }
                    }
                    Err(e) => eprintln!("no message about the internet: {e:#}"),
                }
                // It's still true when the panel is back.
                let back = async {
                    while panels.next().await.context("the bus is gone")?.args()?.new_owner().is_none() {}
                    Ok(true)
                };
                if !future::or(back, async { _ = over.recv().await; anyhow::Ok(false) }).await? {
                    return Ok(());
                }
            }
        });
    }

    /// NetworkManager has something new.
    async fn changed(&mut self) -> Result<()> {
        let (is_there, has_agents, internet, active) = {
            let known = locked(&self.known);
            for (path, object) in &known.objects {
                let name = object.get(ACTIVE).map(|a| bus::text(a, "Id")).or_else(|| object.get(DEVICE).map(title));
                self.names.extend(name.map(|n| (path.clone(), n)));
            }
            // Something may still be said about those that are gone. But they don't come back.
            if self.names.len() > 2 * known.objects.len() + 100 {
                self.names.retain(|path, _| known.objects.contains_key(path));
            }
            let internet = known.objects.get(ROOT).and_then(|o| o.get(NETWORKS)).map(|m| bus::number(m, "Connectivity") as u32);
            let active: BTreeMap<_, _> = known.objects.iter().filter_map(|(path, o)| Some((path.clone(), Active::from(o.get(ACTIVE)?)))).collect();
            (known.is_there, known.objects.get(AGENTS[1]).is_some_and(|o| o.contains_key(AGENTS[2])), internet, active)
        };
        if std::mem::replace(&mut self.is_there, is_there) != is_there {
            (self.sign_up, self.tries) = (is_there.then(Instant::now), 0);
            if is_there {
                // What it finds out comes as a change.
                service::tell(&self.system, [NETWORKS, ROOT, NETWORKS], "CheckConnectivity", &()).await?;
            } else {
                self.agent.end();
                // The next one tells us everything anew.
                (self.internet, self.limited, self.web) = (None, None, None);
            }
        }
        if std::mem::replace(&mut self.has_agents, has_agents) != has_agents && has_agents && self.tries > 0 && is_there {
            // It wasn't there when we came.
            (self.sign_up, self.tries) = (Some(Instant::now()), 0);
        }
        let before = std::mem::replace(&mut self.active, active);
        let switched: Vec<_> = self.active.iter().filter(|(path, now)| !now.is_vpn && !is_quiet(&now.kind) && before.get(*path).is_some_and(|b| b.state != now.state)).map(|(path, _)| path.clone()).collect();
        for path in switched {
            if let Some(now) = self.active.remove(&path) {
                let done = self.switched(&now).await;
                self.active.insert(path, now);
                done?;
            }
        }
        if internet.is_some() && std::mem::replace(&mut self.internet, internet) != internet {
            self.reached(internet.unwrap_or_default());
        }
        Ok(())
    }

    /// From then on, NetworkManager asks us for passwords.
    async fn sign_up(&mut self) {
        self.sign_up = None;
        match service::ask(&self.system, AGENTS, "RegisterWithCapabilities", &("org.kde.plasma.networkmanagement", 1u32)).await {
            Ok(_) => self.tries = 0,
            Err(e) => {
                eprintln!("NetworkManager won't ask us for passwords: {e:#}");
                self.tries += 1;
                self.sign_up = (self.tries < TRIES).then(|| Instant::now() + Duration::from_secs(1 << self.tries.min(6)));
            }
        }
    }

    /// Something that isn't in the properties
    async fn heard(&mut self, message: &Message) -> Result<()> {
        let (header, body) = (message.header(), message.body());
        let path = header.path().map_or("", |p| p.as_str());
        let name = self.names.get(path).cloned().unwrap_or_default();
        match header.member().map_or("", |m| m.as_str()) {
            "PrepareForSleep" => {
                self.falls_asleep = body.deserialize()?;
                self.awake = (!self.falls_asleep).then(|| Instant::now() + A_WHILE);
                if self.falls_asleep {
                    self.before = self.active.values().filter(|a| !a.is_vpn && a.state == IS_ON).map(|a| a.uuid.clone()).collect();
                }
            }
            "VpnStateChanged" => {
                let (state, reason): (u32, u32) = body.deserialize()?;
                if let Some((event, text, is_wrong)) = vpn(state, reason) {
                    let words = Words { text: html(&self.text(text, &name)), title: name, icon: if is_wrong { "dialog-warning" } else { "dialog-information" }.into(), ..Words::default() };
                    // The one before may still tell why.
                    self.shown.remove(path);
                    self.tell(path, event, words).await?;
                }
            }
            "StateChanged" => match body.deserialize::<(u32, u32, u32)>()? {
                (WORKS, ..) => {
                    if let Some(shown) = self.shown.remove(path).filter(Shown::is_open) {
                        shown.close().await?;
                    }
                }
                (FAILED, _, reason) => {
                    if let Some(text) = why(&self.texts, reason) {
                        self.tell(path, "DeviceFailed", Words { title: name, text: html(&text), icon: "dialog-warning".into(), ..Words::default() }).await?;
                    }
                }
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }

    /// The computer is awake for a while now.
    async fn look(&mut self) -> Result<()> {
        self.awake = None;
        let was_on = !std::mem::take(&mut self.before).is_empty();
        let is_on = self.active.values().any(|a| !["bond", "bridge", "loopback", "vlan"].contains(&&*a.kind) && [BEGINS, IS_ON].contains(&a.state));
        if !was_on || is_on {
            return Ok(());
        }
        let say = |text: &str| self.texts.get("", text);
        let words = Words { title: say("No Network Connection"), text: say("You are no longer connected to a network."), icon: "dialog-warning".into(), ..Words::default() };
        self.tell("", "NoLongerConnected", words).await
    }

    async fn follow(mut self, mut tree: Tree, mut signals: impl Stream<Item = zbus::Result<Message>> + Unpin) -> Result<()> {
        enum New {
            Objects,
            Signal(Message),
            Awake,
            Limited,
            SignUp,
        }
        loop {
            let (awake, limited, sign_up) = (self.awake, self.limited, self.sign_up);
            let objects = async { tree.next().await.map(|()| New::Objects) };
            let signal = async { anyhow::Ok(New::Signal(signals.next().await.context("the bus is gone")??)) };
            let clocks = future::or(async { wait(awake).await; Ok(New::Awake) }, async { wait(limited).await; Ok(New::Limited) });
            let clocks = future::or(clocks, async { wait(sign_up).await; Ok(New::SignUp) });
            // What is said about an object comes after the object.
            let done = match future::or(objects, future::or(signal, clocks)).await? {
                New::Objects => self.changed().await,
                New::Signal(message) => self.heard(&message).await,
                New::Awake => self.look().await,
                New::SignUp => {
                    self.sign_up().await;
                    Ok(())
                }
                New::Limited => {
                    self.limited = None;
                    let say = |text: &str| self.texts.get("", text);
                    let words = Words { title: say("Limited Connectivity"), text: say("This device appears to be connected to a network but is unable to reach the Internet."), ..Words::default() };
                    self.show("LimitedConnectivity", words, String::new());
                    Ok(())
                }
            };
            done.unwrap_or_else(|e| eprintln!("a message about a network: {e:#}"));
        }
    }
}

struct Module;

#[interface(name = "org.kde.plasmanetworkmanagement")]
impl Module {
    /// It's all there from the start.
    #[zbus(name = "init")]
    fn init(&self) {}
}

/// For the windows of Bluetooth and of the settings
struct Shop {
    system: Connection,
    known: Arc<Mutex<Known>>,
    turn: Turn,
    locked: Sender<String>,
}

impl Shop {
    async fn has(&self, phone: &str, service: &str) -> bool {
        let all = locked(&self.known).objects.iter().map(|(path, o)| (path.clone(), o.keys().map(|k| (k.clone(), Properties::new())).collect())).collect();
        phones::is_there(&self.system, &all, phone, service).await
    }
}

#[interface(name = "org.kde.plasmanetworkmanagement")]
impl Shop {
    #[zbus(name = "bluetoothConnectionExists")]
    async fn bluetooth_connection_exists(&self, bd_addr: &str, service: &str) -> bool { self.has(bd_addr, service).await }

    #[zbus(name = "addBluetoothConnection")]
    async fn add_bluetooth_connection(&self, bd_addr: &str, service: &str, connection_name: &str) -> fdo::Result<()> {
        if connection_name.is_empty() || self.has(bd_addr, service).await {
            return Ok(());
        }
        phones::add(&self.system, &self.turn, bd_addr, service, connection_name).await.map_err(|e| fdo::Error::Failed(format!("{e:#}")))
    }

    #[zbus(name = "unlockModem")]
    fn unlock_modem(&self, modem: String) { let _ = self.locked.try_send(modem); }
}

async fn work(session: &Connection, system: &Connection, ready: Ready) -> Result<()> {
    let tree = Tree::new(system, NETWORKS, "/org/freedesktop", Duration::ZERO).await?;
    let rule = |interface, member| anyhow::Ok(MatchRule::builder().msg_type(Type::Signal).interface(interface)?.member(member)?);
    let listen = |rule| service::listen(system, rule);
    let devices = listen(rule(DEVICE, "StateChanged")?.sender(NETWORKS)?.build()).await?;
    let vpns = listen(rule(VPN, "VpnStateChanged")?.sender(NETWORKS)?.build()).await?;
    let sleep = listen(rule(LOGIN, "PrepareForSleep")?.sender("org.freedesktop.login1")?.build()).await?;
    let turn = Turn::default();
    let agent = Agent::new(session, system, turn.clone());
    let _agent = Offer::new(system, AGENT, agent.clone()).await?;
    let _module = Offer::new(session, MODULE, Module).await?;
    let (sender, wanted) = async_channel::bounded(16);
    let shop = Shop { system: system.clone(), known: tree.known(), turn: turn.clone(), locked: sender };
    let mut shop = Offer::new(session, "/org/kde/plasmanetworkmanagement", shop).await?;
    shop.name(NAME).await?;
    drop(ready);
    let me = Networks {
        session: session.clone(),
        system: system.clone(),
        known: tree.known(),
        agent,
        texts: Texts::load("plasmanetworkmanagement-kded"),
        began: Instant::now(),
        shown: HashMap::new(),
        active: BTreeMap::new(),
        names: BTreeMap::new(),
        is_there: false,
        has_agents: false,
        sign_up: None,
        tries: 0,
        falls_asleep: false,
        before: BTreeSet::new(),
        awake: None,
        internet: None,
        limited: None,
        web: None,
    };
    let signals = stream::or(sleep, stream::or(vpns, devices)).boxed();
    future::or(me.follow(tree, signals), modems::run(session, system, &turn, &wanted)).await.context("networks")
}

pub async fn run(session: Connection, ready: Ready) -> Result<()> {
    let system = service::system().await?;
    service::drive(&system, work(&session, &system, ready)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons() {
        assert!(REASONS.is_sorted_by_key(|(number, ..)| *number));
        let texts = Texts::default();
        assert_eq!(why(&texts, 40).unwrap(), "The cable was disconnected");
        assert!([0, 1, 2, 3, 39, 41, 42, 53].iter().all(|r| why(&texts, *r).is_none()));
        assert_eq!(why(&texts, 63), why(&texts, 4));
        assert_eq!(vpn(7, 2), Some(("ConnectionDeactivated", "VPN connection '%1' deactivated.", false)));
        assert_eq!(vpn(7, 3).map(|v| v.2), Some(true));
        assert_eq!(vpn(6, 10), Some(("FailedToActivateConnection", "Authentication to the VPN server failed.", true)));
        assert_eq!(vpn(2, 0), None);
    }
}
