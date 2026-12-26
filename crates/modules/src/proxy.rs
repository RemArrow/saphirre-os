// SPDX-FileCopyrightText: 2022 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (GPL-2.0-only OR GPL-3.0-only) AND GPL-3.0-or-later

//! Says so when every program waits for the network because it looks for a proxy that isn't there. That happens in most
//! networks if somebody lets programs find the proxy by themselves.
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Timer;
use futures_lite::StreamExt;
use saphirre_kde::bus::properties;
use saphirre_kde::config::Config;
use saphirre_kde::notify::{self, Answer, Event, Words};
use saphirre_kde::service;
use saphirre_kde::text::Texts;
use std::process::{Command, Stdio};
use std::time::Duration;
use zbus::zvariant::Value;
use zbus::{Connection, fdo};

const NETWORK: service::Place = ["org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager", "org.freedesktop.NetworkManager"];
const FILE: &str = "kioslaverc";
const GROUP: &str = "Proxy Settings";
const WANTED: &str = "CheckWpad";
/// How the settings write that programs find it by themselves.
const AUTOMATIC: i64 = 3;
/// Looks for a proxy like all programs do.
const PROGRAM: &str = "/usr/lib/wpad-detector-helper";
/// The login has more important things to do first.
const START: Duration = Duration::from_secs(4);
const LIMIT: Duration = Duration::from_secs(1);

/// How far the network reaches. In between, there are steps that say nothing.
fn reach(state: u32) -> u32 {
    match state {
        20 | 30 => 1,
        50 | 60 | 70 => state,
        _ => 0,
    }
}

async fn is_slow() -> Result<bool> {
    let settings = Config::without_globals(FILE);
    if !settings.get(GROUP, WANTED, true) || settings.get(GROUP, "ProxyType", 0) != AUTOMATIC {
        return Ok(false);
    }
    let mut command = Command::new(PROGRAM);
    command.stdin(Stdio::null());
    match service::wait(command, LIMIT).await {
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => Ok(true),
        other => other.map(|_| false).with_context(|| format!("can't run {PROGRAM}")),
    }
}

async fn tell(bus: &Connection) -> Result<()> {
    let texts = Texts::load("kio-extras_kcms");
    let words = Words {
        title: texts.get("@title", "Slow network performance detected"),
        text: texts.get("@info", "Automatic proxy discovery has been enabled, but is reducing the system's network performance. Check your proxy settings to make sure that using this setting is really necessary."),
        icon: "network-wired-activated-limited-symbolic".into(),
        buttons: vec![texts.get("@action:button", "Open Settings"), texts.get("@action:button ignore notification", "Ignore Forever")],
        ..Words::default()
    };
    let event = Event::new("plasma_workspace", "warning");
    event.sound();
    match notify::ask(bus, &event, words).await? {
        Answer::Button(1, token) => crate::start("systemsettings", &["kcm_proxy"], token),
        Answer::Button(2, _) => {
            let mut settings = Config::without_globals(FILE);
            settings.set(GROUP, WANTED, &false);
            settings.save()
        }
        _ => Ok(()),
    }
}

pub async fn run(bus: Connection) -> Result<()> {
    let system = service::system().await?;
    service::drive(&system, async {
        let [name, path, interface] = NETWORK;
        let network = fdo::PropertiesProxy::builder(&system).destination(name)?.path(path)?.build().await?;
        let mut changes = network.receive_properties_changed_with_args(&[(0, interface)]).await?;
        Timer::after(START).await;
        let state = |value: &Value| u32::try_from(value).ok().map(reach);
        let mut now = properties(&system, name, path, interface).await.ok().and_then(|p| state(p.get("State")?));
        // The message may stay for a long time. Nobody needs a second one.
        let mut open: Option<Sender<()>> = None;
        loop {
            match is_slow().await {
                Ok(true) if open.as_ref().is_none_or(Sender::is_closed) => {
                    let (sender, closed) = async_channel::bounded(1);
                    open = Some(sender);
                    let own = bus.clone();
                    bus.executor().spawn(async move {
                        if let Err(e) = tell(&own).await {
                            eprintln!("the slow proxy: {e:#}");
                        }
                        drop(closed);
                    }, "proxy").detach();
                }
                Ok(_) => {}
                Err(e) => eprintln!("the proxy: {e:#}"),
            }
            loop {
                let change = changes.next().await.context("the bus is gone")?;
                let new = change.args().ok().and_then(|a| state(a.changed_properties().get("State")?));
                if new.is_some() && new != now {
                    now = new;
                    break;
                }
            }
        }
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network() {
        // Connecting is as good as unknown.
        assert_eq!([0, 10, 20, 30, 40, 50, 60, 70].map(reach), [0, 0, 1, 1, 0, 50, 60, 70]);
    }
}
