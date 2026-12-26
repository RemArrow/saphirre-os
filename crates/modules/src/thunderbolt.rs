// SPDX-FileCopyrightText: 2018-2019 Daniel Vrátil <dvratil@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Asks what to do with a new Thunderbolt device. These can read all of the computer's memory, so they do nothing until
//! somebody trusts them. The service "bolt" looks after them.
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Timer;
use futures_lite::{StreamExt, future, stream};
use saphirre_kde::bus::{self, properties};
use saphirre_kde::notify::{Answer, Event, Shown, Words};
use saphirre_kde::service::{self, Place};
use saphirre_kde::text::{Texts, fill};
use std::time::Duration;
use zbus::message::Type;
use zbus::zvariant::{ObjectPath, OwnedObjectPath};
use zbus::{Connection, MatchRule, MessageStream, fdo};

const BOLT: Place = ["org.freedesktop.bolt", "/org/freedesktop/bolt", "org.freedesktop.bolt1.Manager"];
const DEVICE: &str = "org.freedesktop.bolt1.Device";
const NAME: &str = "kded_bolt";
/// Devices that are plugged into each other come together.
const PAUSE: Duration = Duration::from_millis(500);
/// Without a key for later, and with a note for the computer's start
const HOW: &str = "nokey | boot";

#[derive(Clone, Debug, PartialEq)]
struct Device {
    path: String,
    id: String,
    name: String,
    /// The device it is plugged into
    parent: String,
}

impl Device {
    /// Nothing if nobody has to be asked.
    async fn read(system: &Connection, path: &str) -> Option<Self> {
        let all = properties(system, BOLT[0], path, DEVICE).await.inspect_err(|e| eprintln!("{path}: {e:#}")).ok()?;
        let text = |key| bus::text(&all, key);
        let new = !matches!(&*text("Status"), "authorized" | "authorizing" | "disconnected");
        new.then(|| Self { path: path.into(), id: text("Uid"), name: text("Name"), parent: text("Parent") })
    }
}

/// The computer only reaches a device through the one that it is plugged into.
fn in_order(mut devices: Vec<Device>) -> Vec<Device> {
    let mut out = Vec::new();
    while !devices.is_empty() {
        let next = devices.iter().position(|d| !devices.iter().any(|o| o.id == d.parent)).unwrap_or(0);
        out.push(devices.remove(next));
    }
    out
}

/// Names come from the device.
fn plain(text: &str) -> String { text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }

fn words(texts: &Texts, devices: &[Device]) -> Words {
    let text = match devices {
        [one] => fill(&texts.get("", "Unauthorized Thunderbolt device <b>%1</b> was detected. Do you want to authorize it?"), &[&plain(&one.name)]),
        _ => fill(&texts.count("", "%1 unauthorized Thunderbolt device was detected. Do you want to authorize it?",
            "%1 unauthorized Thunderbolt devices were detected. Do you want to authorize them?", devices.len() as u64), &[&devices.len().to_string()]),
    };
    Words {
        title: texts.get("", "New Thunderbolt Device Detected"),
        text,
        buttons: vec![texts.get("", "Authorize Now"), texts.get("", "Authorize Permanently")],
        stays: true,
        ..Words::default()
    }
}

async fn trust(session: &Connection, system: &Connection, devices: Vec<Device>, forever: bool) -> Result<()> {
    for device in in_order(devices) {
        let answer = if forever {
            service::ask(system, BOLT, "EnrollDevice", &(&*device.id, "auto", HOW)).await
        } else {
            service::ask(system, [BOLT[0], &device.path, DEVICE], "Authorize", &HOW).await
        };
        let Err(e) = answer else { continue };
        let reason = match &e {
            zbus::Error::MethodError(_, Some(text), _) => text.clone(),
            other => other.to_string(),
        };
        let texts = Texts::load(NAME);
        let text = fill(&texts.get("", "Failed to authorize Thunderbolt device <b>%1</b>: %2"), &[&plain(&device.name), &plain(&reason)]);
        let words = Words { title: texts.get("", "Thunderbolt Device Authorization Error"), text, ..Words::default() };
        // What is plugged into this one can't work either.
        return Shown::new(session, &Event::new(NAME, "deviceAuthError"), words).await.map(drop);
    }
    Ok(())
}

/// Until somebody answers, or `gone`
async fn question(session: &Connection, system: &Connection, devices: Vec<Device>, gone: async_channel::Receiver<()>) -> Result<()> {
    let event = Event::new(NAME, "unauthorizedDeviceConnected");
    let Some(mut shown) = Shown::new(session, &event, words(&Texts::load(NAME), &devices)).await? else { return Ok(()) };
    let answer = async { Some(shown.answer().await) };
    let gone = async {
        let _ = gone.recv().await;
        None
    };
    match future::or(answer, gone).await {
        Some(Answer::Button(which, _)) => trust(session, system, devices, which == 2).await,
        Some(_) => Ok(()),
        None => shown.close().await,
    }
}

enum News {
    /// These, or all that are there
    Come(Option<String>),
    Gone(String),
    Quiet,
}

fn news(message: &zbus::Message) -> Option<News> {
    let path = message.body().deserialize::<ObjectPath>().ok()?.to_string();
    match message.header().member()?.as_str() {
        "DeviceAdded" => Some(News::Come(Some(path))),
        "DeviceRemoved" => Some(News::Gone(path)),
        _ => None,
    }
}

pub async fn run(session: Connection) -> Result<()> {
    let system = service::system().await?;
    service::drive(&system, async {
        let [name, path, interface] = BOLT;
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(name)?.path(path)?.interface(interface)?.build();
        let signals = MessageStream::for_match_rule(rule, &system, Some(1024)).await?.filter_map(|m| news(&m.ok()?));
        let dbus = fdo::DBusProxy::new(&system).await?;
        let starts = dbus.receive_name_owner_changed_with_args(&[(0, name)]).await?.filter_map(|s| s.args().ok()?.new_owner().is_some().then_some(News::Come(None)));
        let mut all = stream::or(signals, starts);
        // Computers without Thunderbolt don't need the service, so nobody starts it here.
        let mut next = dbus.name_has_owner(name.try_into()?).await?.then_some(News::Come(None));
        let mut waiting: Vec<Device> = Vec::new();
        let mut asked: Vec<(Vec<Device>, Sender<()>)> = Vec::new();
        loop {
            let news = match next.take() {
                Some(news) => news,
                None => {
                    let quiet = async {
                        if waiting.is_empty() { future::pending().await } else { Timer::after(PAUSE).await };
                        Some(News::Quiet)
                    };
                    future::or(all.next(), quiet).await.context("the bus is gone")?
                }
            };
            asked.retain(|(_, open)| !open.is_closed());
            match news {
                News::Come(which) => {
                    let paths = match which {
                        Some(path) => vec![path],
                        None => service::ask(&system, BOLT, "ListDevices", &()).await?.body().deserialize::<Vec<OwnedObjectPath>>()?.iter().map(ToString::to_string).collect(),
                    };
                    for path in paths {
                        let known = waiting.iter().chain(asked.iter().flat_map(|(devices, _)| devices)).any(|d| d.path == path);
                        if !known && let Some(device) = Device::read(&system, &path).await {
                            waiting.push(device);
                        }
                    }
                }
                News::Gone(path) => {
                    waiting.retain(|d| d.path != path);
                    // Ask again about the others that came with it.
                    for (devices, open) in asked.extract_if(.., |(devices, _)| devices.iter().any(|d| d.path == path)) {
                        waiting.extend(devices.into_iter().filter(|d| d.path != path));
                        drop(open);
                    }
                }
                News::Quiet => {
                    // Meanwhile, bolt may have found out that it knows them.
                    let mut devices = Vec::new();
                    for device in waiting.drain(..) {
                        devices.extend(Device::read(&system, &device.path).await);
                    }
                    if devices.is_empty() {
                        continue;
                    }
                    let (sender, gone) = async_channel::bounded(1);
                    asked.push((devices.clone(), sender));
                    let (session, system) = (session.clone(), system.clone());
                    session.clone().executor().spawn(async move {
                        if let Err(e) = question(&session, &system, devices, gone).await {
                            eprintln!("Thunderbolt: {e:#}");
                        }
                    }, "Thunderbolt").detach();
                }
            }
        }
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, parent: &str) -> Device { Device { path: format!("/{id}"), id: id.into(), name: id.into(), parent: parent.into() } }

    fn order(devices: &[(&str, &str)]) -> String { in_order(devices.iter().map(|(id, parent)| device(id, parent)).collect()).into_iter().map(|d| d.id).collect() }

    #[test]
    fn plugged_into_each_other() {
        assert_eq!(order(&[("a", "host"), ("b", "a"), ("c", "host")]), "abc");
        assert_eq!(order(&[("c", "b"), ("b", "a"), ("a", "host")]), "abc");
        assert_eq!(order(&[("c", "b"), ("a", ""), ("b", "a")]), "abc");
        assert_eq!(order(&[("a", "b"), ("b", "a")]), "ab");
    }

    #[test]
    fn asking() {
        let texts = Texts::default();
        assert_eq!(words(&texts, &[device("<img>", "")]).text, "Unauthorized Thunderbolt device <b>&lt;img&gt;</b> was detected. Do you want to authorize it?");
        assert_eq!(words(&texts, &[device("a", ""), device("b", "a")]).text, "2 unauthorized Thunderbolt devices were detected. Do you want to authorize them?");
    }
}
