// SPDX-FileCopyrightText: 2013 Daniel Nicoletti <dantti12@gmail.com>
// SPDX-FileCopyrightText: 2013 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2013 Lukas Tinkl <ltinkl@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (LGPL-2.1-only OR LGPL-3.0-only) AND GPL-3.0-or-later

//! Tells NetworkManager the passwords that it doesn't keep itself: from the wallet, or from the user.
use crate::locked;
use crate::networks::{MODULE, NAME, NETWORKS, SETTINGS};
use crate::passwords::{self, COMPANY, Settings, VPN, WIFI, WIFI_SECURITY, WIREGUARD, Words, copy};
use crate::vpn::{self, About};
use anyhow::Result;
use async_channel::Sender;
use futures_lite::future;
use saphirre_kde::ask::{Ask, Field, Reply, Window};
use saphirre_kde::bus::{self, Properties};
use saphirre_kde::config::Config;
use saphirre_kde::text::{Texts, fill};
use saphirre_kde::wallet::{self, Wallet};
use std::collections::HashMap;
use std::env;
use std::sync::{Arc, Mutex};
use zbus::fdo::DBusProxy;
use zbus::message::Header;
use zbus::names::BusName;
use zbus::zvariant::{OwnedObjectPath, Value};
use zbus::{Connection, DBusError, interface};

pub const AGENT: &str = "/org/freedesktop/NetworkManager/SecretAgent";
/// The folder in the wallet, and who opens it. It's the same as in KDE's module.
const FOLDER: &str = "Network Management";
/// How NetworkManager wants its answer
const WINDOWS: u32 = 1;
const AGAIN: u32 = 2;
const USER: u32 = 4;

/// Why there is no password
#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.NetworkManager.SecretAgent")]
pub enum Refusal {
    #[zbus(error)]
    ZBus(zbus::Error),
    NotAuthorized(String),
    NoSecrets(String),
    UserCanceled(String),
    AgentCanceled(String),
    InternalError(String),
}

/// Whoever wants to open a window waits for this, so that there is only one at a time.
pub type Turn = Arc<async_lock::Mutex<()>>;

/// Without its sender, a question is over. By connection and part.
type Asked = HashMap<(String, String), Sender<()>>;

#[derive(Clone)]
pub struct Agent {
    session: Connection,
    system: Connection,
    asked: Arc<Mutex<Asked>>,
    turn: Turn,
    jobs: Sender<Job>,
}

/// Something with the wallet. One is done after the other, in the order in which they come, even if nobody waits any more.
enum Job {
    Find(String, Sender<Result<Words>>),
    /// Without any words, there is nothing with this key afterwards.
    Save(Vec<(String, Words)>, Sender<Result<()>>),
    /// Something new for a part. The rest stays.
    Add(String, String, Words),
}

impl Job {
    async fn work(self, session: &Connection) -> Result<()> {
        let wallet = Wallet::open_for_networks(session, FOLDER).await;
        match self {
            Self::Find(key, answer) => {
                let find = async { Ok(match wallet? { Some(wallet) => wallet.pairs(FOLDER, &key).await?, None => Words::new() }) };
                let _ = answer.try_send(find.await);
            }
            Self::Save(all, answer) => {
                let save = async {
                    let Some(wallet) = wallet? else { return Ok(()) };
                    let mut done = Ok(());
                    for (key, words) in &all {
                        done = done.and(put(&wallet, key, words).await);
                    }
                    done
                };
                let _ = answer.try_send(save.await);
            }
            Self::Add(key, part, words) => {
                let Some(wallet) = wallet? else { return Ok(()) };
                let old = wallet.pairs(FOLDER, &key).await.inspect_err(|e| eprintln!("nobody can read the old password for a network: {e:#}")).unwrap_or_default();
                put(&wallet, &key, &passwords::merge(&part, &old, &words)).await?;
            }
        }
        Ok(())
    }
}

async fn put(wallet: &Wallet, key: &str, words: &Words) -> Result<()> {
    if words.is_empty() { wallet.remove(FOLDER, key).await } else { wallet.write(FOLDER, key, &serde_json::to_string(words)?).await }
}

/// A question about a part of a connection
struct Question<'a> {
    all: &'a Settings,
    part: &'a str,
    /// With what the wallet has
    settings: Properties,
    hints: &'a [String],
    again: bool,
}

/// What a connection is called, and its number that no other has
fn names(all: &Settings) -> [String; 2] { ["id", "uuid"].map(|key| all.get("connection").map(|c| bus::text(c, key)).unwrap_or_default()) }

fn key(all: &Settings, part: &str) -> String { format!("{{{}}};{part}", names(all)[1]) }

/// What people call this type
fn kind(all: &Settings) -> String {
    let kind = all.get("connection").map(|c| bus::text(c, "type")).unwrap_or_default();
    Texts::load("plasmanetworkmanagement-libs").get("", match &*kind {
        "adsl" => "ADSL",
        "pppoe" => "DSL",
        "bluetooth" => "Bluetooth",
        "gsm" | "cdma" => "Mobile broadband",
        "802-3-ethernet" => "Wired Ethernet",
        WIFI => "Wi-Fi",
        VPN => "VPN",
        WIREGUARD => "WireGuard VPN",
        _ => "Unknown connection type",
    })
}

impl Agent {
    pub fn new(session: &Connection, system: &Connection, turn: Turn) -> Self {
        let (jobs, all) = async_channel::unbounded::<Job>();
        let bus = session.clone();
        // What has begun gets done, even without the module.
        crate::begin(session, "the wallet for networks", async move {
            while let Ok(job) = all.recv().await {
                job.work(&bus).await.unwrap_or_else(|e| eprintln!("the password for a network isn't saved: {e:#}"));
            }
            Ok(())
        });
        Self { session: session.clone(), system: system.clone(), asked: Arc::default(), turn, jobs }
    }

    /// Nobody waits for an answer any more.
    pub fn end(&self) { locked(&self.asked).clear(); }

    /// Others have no business with passwords.
    async fn check(&self, header: &Header<'_>) -> Result<(), Refusal> {
        let owner = DBusProxy::new(&self.system).await?.get_name_owner(BusName::from_static_str(NETWORKS).map_err(zbus::Error::from)?).await;
        let is_theirs = owner.is_ok_and(|o| header.sender().is_some_and(|s| o == *s));
        if is_theirs { Ok(()) } else { Err(Refusal::NotAuthorized("only NetworkManager can ask".into())) }
    }

    /// If it's `quiet`, the user doesn't get asked to unlock the wallet.
    async fn saved(&self, key: String, quiet: bool) -> Result<Words> {
        if quiet && !wallet::is_ready_for_networks(&self.session, FOLDER).await? {
            return Ok(Words::new());
        }
        let (sender, answer) = async_channel::bounded(1);
        self.jobs.try_send(Job::Find(key, sender))?;
        answer.recv().await?
    }

    async fn save(&self, all: Vec<(String, Words)>) -> Result<()> {
        let (sender, answer) = async_channel::bounded(1);
        self.jobs.try_send(Job::Save(all, sender))?;
        answer.recv().await?
    }

    async fn find(&self, path: &str, all: &Settings, part: &str, hints: &[String], flags: u32) -> Result<Properties, Refusal> {
        let Some(settings) = all.get(part).map(copy) else { return Err(Refusal::InternalError(format!("there is no {part}"))) };
        let [windows, again, by_user] = [WINDOWS, AGAIN, USER].map(|f| flags & f != 0);
        let mut question = Question { all, part, settings, hints, again };
        if part == VPN && let Some(key) = vpn::with_ssh(&bus::text(&question.settings, "service-type"), &passwords::words(&question.settings, "data")) {
            let socket = env::var("SSH_AUTH_SOCK").ok().filter(|s| !s.is_empty()).ok_or_else(|| Refusal::NoSecrets("SSH_AUTH_SOCK not present".into()))?;
            return Ok(passwords::vpn(&Words::from([(key.into(), socket)])));
        }
        let is_tunnel = [VPN, WIREGUARD].contains(&part);
        if !again {
            let saved = self.saved(key(all, part), flags & (WINDOWS | AGAIN | USER) == 0).await.inspect_err(|e| eprintln!("no saved password for a network: {e:#}")).unwrap_or_default();
            if !saved.is_empty() {
                passwords::add_words(part, &mut question.settings, &saved);
                if !is_tunnel && passwords::needed(part, &question.settings, hints, false).is_empty() {
                    return Ok(passwords::secrets(part, &question.settings));
                }
            }
        }
        if !Config::open(SETTINGS).get("General", "ShowPasswordDialog", true) {
            let text = fill(&Texts::load("plasmanetworkmanagement-kded").get("", "Authentication to %1 failed. Wrong password?"), &[&names(all)[0]]);
            self.session.emit_signal(None::<&str>, MODULE, NAME, "secretsError", &(path, text)).await?;
            return Err(Refusal::NoSecrets("Cannot authenticate".into()));
        }
        let known = passwords::secrets(part, &question.settings);
        // After an answer without anything in it, NetworkManager wouldn't ask again with a window.
        let known_or_none = |known: Properties| if known.is_empty() { passwords::vpn(&Words::new()) } else { known };
        let is_missing = || !passwords::needed(part, &question.settings, hints, again).is_empty();
        match () {
            () if part == WIREGUARD => Ok(known_or_none(known)),
            () if again || windows && (part == VPN || by_user || is_missing()) => self.ask(&question).await,
            () if part == VPN && by_user => Ok(known_or_none(known)),
            () if passwords::needed(part, &question.settings, hints, false).is_empty() => Ok(known),
            () => Err(Refusal::InternalError("a password is missing, but no window is allowed".into())),
        }
    }

    async fn window(&self, ask: &Ask) -> Result<Reply, Refusal> {
        let window = Window::open(ask, None).await.map_err(|e| Refusal::InternalError(format!("{e:#}")))?;
        window.reply().await.ok_or_else(|| Refusal::UserCanceled("User canceled the password dialog".into()))
    }

    async fn ask(&self, question: &Question<'_>) -> Result<Properties, Refusal> {
        let _turn = self.turn.lock().await;
        if question.part == VPN {
            return self.ask_for_vpn(question).await;
        }
        let Question { all, part, settings, hints, again } = question;
        let texts = Texts::load("plasmanetworkmanagement-kded");
        let Some(key) = passwords::needed(part, settings, hints, *again).first().copied() else { return Err(Refusal::InternalError("No secrets were requested".into())) };
        let wifi = all.get(WIFI).filter(|_| [WIFI_SECURITY, COMPANY].contains(part)).map(|w| bus::bytes(&bus::list::<u8>(w, "ssid")));
        let text = match (&wifi, again) {
            (Some(_), true) => "Incorrect password for the Wi-Fi network \"%1\". Please try again.",
            (Some(_), false) => "Enter the password for the Wi-Fi network \"%1\":",
            (None, true) => "Incorrect password for the connection \"%1\". Please try again.",
            (None, false) => "Enter the password for the connection \"%1\":",
        };
        let label = if key == "pin" { Texts::load("plasmanetworkmanagement-libs").get("", "PIN:") } else { texts.get("", "Password:") };
        let ask = Ask {
            title: fill(&texts.get("@title:dialog The placeholder is the type of connection, e.g. 'Wi-Fi'", "%1 Password"), &[&kind(all)]),
            text: fill(&texts.get("", text), &[&wifi.unwrap_or_else(|| names(all)[0].clone())]),
            icon: "dialog-password".into(),
            fields: vec![Field { label, pattern: passwords::pattern(part, settings).into(), ..Field::default() }],
            ..Ask::default()
        };
        let reply = self.window(&ask).await?;
        let mut found = Properties::new();
        if !reply.text().is_empty() {
            found.extend(Value::from(reply.text()).try_into_owned().map(|v| (key.to_owned(), v)));
        }
        // Everybody who uses a connection of the whole computer has the password from NetworkManager itself.
        let is_own = all.get("connection").is_some_and(|c| !bus::list::<String>(c, "permissions").is_empty()) || passwords::is_ours(settings, key);
        if is_own && passwords::is_kept(settings, key) {
            self.keep(all, part, passwords::to_words(part, &found));
        }
        Ok(found)
    }

    async fn ask_for_vpn(&self, question: &Question<'_>) -> Result<Properties, Refusal> {
        let Question { all, part, settings, hints, again } = question;
        let ([id, uuid], service) = (names(all), bus::text(settings, "service-type"));
        let [data, secrets] = ["data", "secrets"].map(|key| passwords::words(settings, key));
        let Some(form) = vpn::form(&service, &data, &secrets, hints) else {
            let own = vpn::own(&service).ok_or_else(|| Refusal::InternalError(format!("nobody knows how to ask for {service}")))?;
            let about = About { id: &id, uuid: &uuid, service: &service, data: &data, secrets: &secrets, hints, again: *again };
            let found = vpn::ask(&own, &about).await.map_err(|e| Refusal::InternalError(format!("{e:#}")))?;
            return found.map(|f| passwords::vpn(&f)).ok_or_else(|| Refusal::UserCanceled("User canceled the password dialog".into()));
        };
        let (names, fields): (Vec<_>, Vec<_>) = form.fields.into_iter().unzip();
        if fields.is_empty() {
            return Ok(passwords::vpn(&secrets));
        }
        let texts = Texts::load("plasmanetworkmanagement-kded");
        let text = fill(&texts.get("", "Provide the secrets for the VPN connection \"%1\":"), &[&id]);
        let ask = Ask {
            title: fill(&texts.get("", "VPN secrets (%1) dialog"), &[vpn::short(&service)]),
            text: if form.text.is_empty() { text } else { format!("{text}\n\n{}", form.text) },
            icon: "dialog-password".into(),
            fields,
            ..Ask::default()
        };
        let reply = self.window(&ask).await?;
        let found: Words = names.into_iter().zip(reply.texts).filter(|(_, text)| !text.is_empty()).flat_map(|(keys, text)| keys.into_iter().map(move |k| (k, text.clone()))).collect();
        // Only those that the user wants to have remembered here
        let kept: Words = found.iter().filter(|(key, _)| data.get(&format!("{key}-flags")).is_some_and(|f| f == "1")).map(|(k, v)| (k.clone(), v.clone())).collect();
        self.keep(all, part, passwords::to_words(part, &passwords::vpn(&kept)));
        Ok(passwords::vpn(&found))
    }

    /// Adds something to what the wallet has for this. NetworkManager doesn't have to wait for that.
    fn keep(&self, all: &Settings, part: &str, words: Words) {
        if !words.is_empty() {
            let _ = self.jobs.try_send(Job::Add(key(all, part), part.to_owned(), words));
        }
    }
}

#[interface(name = "org.freedesktop.NetworkManager.SecretAgent")]
impl Agent {
    async fn get_secrets(&self, connection: Settings, connection_path: OwnedObjectPath, setting_name: String, hints: Vec<String>, flags: u32, #[zbus(header)] header: Header<'_>) -> Result<Settings, Refusal> {
        self.check(&header).await?;
        let key = (connection_path.to_string(), setting_name);
        let (sender, end) = async_channel::bounded::<()>(1);
        // That ends the same question from before.
        locked(&self.asked).insert(key.clone(), sender);
        let over = async {
            let _ = end.recv().await;
            Err(Refusal::AgentCanceled("Agent canceled the password dialog".into()))
        };
        let found = future::or(self.find(&key.0, &connection, &key.1, &hints, flags), over).await;
        if !end.is_closed() {
            locked(&self.asked).remove(&key);
        }
        found.map(|f| Settings::from([(key.1, f)]))
    }

    async fn cancel_get_secrets(&self, connection_path: OwnedObjectPath, setting_name: String, #[zbus(header)] header: Header<'_>) -> Result<(), Refusal> {
        self.check(&header).await?;
        locked(&self.asked).remove(&(connection_path.to_string(), setting_name));
        Ok(())
    }

    async fn save_secrets(&self, connection: Settings, _connection_path: OwnedObjectPath, #[zbus(header)] header: Header<'_>) -> Result<(), Refusal> {
        self.check(&header).await?;
        let mut all: Vec<_> = connection.iter().map(|(part, s)| (key(&connection, part), passwords::to_words(part, s))).collect();
        if all.iter().any(|(_, words)| !words.is_empty()) {
            all.retain(|(_, words)| !words.is_empty());
        } else {
            all.retain(|(key, _)| key.split_once(';').is_some_and(|(_, part)| passwords::can_be_secret(part)));
        }
        self.save(all).await.map_err(|e| Refusal::InternalError(format!("Could not store secrets in secure storage. {e:#}")))
    }

    async fn delete_secrets(&self, connection: Settings, connection_path: OwnedObjectPath, #[zbus(header)] header: Header<'_>) -> Result<(), Refusal> {
        self.check(&header).await?;
        // An answer from now on would come back into the wallet.
        locked(&self.asked).retain(|(path, _), _| *path != connection_path.as_str());
        let all: Vec<_> = connection.keys().filter(|part| passwords::can_be_secret(part)).map(|part| (key(&connection, part), Words::new())).collect();
        self.save(all).await.map_err(|e| Refusal::InternalError(format!("{e:#}")))
    }
}
