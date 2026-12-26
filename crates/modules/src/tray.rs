// SPDX-FileCopyrightText: 2009 Marco Martin <notmart@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Knows the icons in the tray. Programs say here that they have one, and the panel asks here for all of them.
use crate::host::Ready;
use anyhow::{Context, Result, bail};
use async_io::Timer;
use enumflags2::BitFlags;
use futures_lite::{StreamExt, future};
use saphirre_kde::service::{self, Offer};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use zbus::fdo::{DBusProxy, RequestNameReply};
use zbus::message::Header;
use zbus::names::BusName;
use zbus::object_server::SignalEmitter;
use zbus::{Connection, interface};

const NAME: &str = "org.kde.StatusNotifierWatcher";
const PATH: &str = "/StatusNotifierWatcher";
const DAEMON: &str = "org.kde.kded6";
/// Where a program has its icon if it doesn't say so.
const USUAL: &str = "/StatusNotifierItem";

struct Item {
    /// Name and path in one.
    id: String,
    /// The program is there. Until that is known, nobody hears about the icon.
    there: bool,
}

#[derive(Clone, Default)]
struct Tray(Arc<Mutex<Vec<Item>>>);

impl Tray {
    fn items(&self) -> MutexGuard<'_, Vec<Item>> { self.0.lock().unwrap_or_else(PoisonError::into_inner) }

    /// Takes away everything of this program, and says what others have known of it.
    fn gone(&self, program: &str) -> Vec<String> {
        let gone = self.items().extract_if(.., |i| i.id.strip_prefix(program).is_some_and(|path| path.starts_with('/'))).collect::<Vec<_>>();
        gone.into_iter().filter(|i| i.there).map(|i| i.id).collect()
    }
}

async fn is_there(bus: &Connection, program: &str) -> bool {
    let Ok(name) = program.try_into() else { return false };
    match DBusProxy::new(bus).await {
        Ok(names) => names.name_has_owner(name).await.unwrap_or(false),
        Err(_) => false,
    }
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Tray {
    /// Either a path in the program that calls, or the name of a program.
    async fn register_status_notifier_item(&self, service: String, #[zbus(header)] header: Header<'_>, #[zbus(connection)] bus: &Connection, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        let (program, path) = match header.sender() {
            Some(sender) if service.starts_with('/') => (sender.to_string(), service),
            _ => (service, USUAL.into()),
        };
        let id = format!("{program}{path}");
        {
            let mut items = self.items();
            if items.iter().any(|i| i.id == id) {
                return;
            }
            // Before asking, so that we notice if the program goes away right now.
            items.push(Item { id: id.clone(), there: false });
        }
        if !is_there(bus, &program).await {
            self.items().retain(|i| i.id != id);
            return;
        }
        let known = self.items().iter_mut().find(|i| i.id == id).map(|i| i.there = true);
        if known.is_some() {
            let _ = Self::status_notifier_item_registered(&emitter, &id).await;
        }
    }

    /// Everybody may show the tray. We don't have to know who does.
    fn register_status_notifier_host(&self, _service: String) {}

    #[zbus(property(emits_changed_signal = "false"))]
    fn registered_status_notifier_items(&self) -> Vec<String> { self.items().iter().filter(|i| i.there).map(|i| i.id.clone()).collect() }

    #[zbus(property(emits_changed_signal = "false"))]
    fn is_status_notifier_host_registered(&self) -> bool { true }

    #[zbus(property(emits_changed_signal = "false"))]
    fn protocol_version(&self) -> i32 { 0 }

    #[zbus(signal)]
    async fn status_notifier_item_registered(emitter: &SignalEmitter<'_>, service: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn status_notifier_item_unregistered(emitter: &SignalEmitter<'_>, service: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn status_notifier_host_unregistered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// KDE's daemon takes the names of all its modules, even of those that it leaves to others, or waits in line for them.
/// So it has ours if this program ended unexpectedly, and only gives it back when it ends itself.
async fn take_name(bus: &Connection) -> Result<()> {
    let names = DBusProxy::new(bus).await?;
    // zbus' usual flags would take the name away from another one of us.
    let mut ours = names.receive_name_acquired_with_args(&[(0, NAME)]).await?;
    if bus.request_name_with_flags(NAME, BitFlags::empty()).await? != RequestNameReply::InQueue {
        return Ok(());
    }
    let owner = async |name| anyhow::Ok(names.get_name_owner(BusName::from_static_str(name)?).await?);
    if owner(NAME).await? != owner(DAEMON).await? {
        bail!("somebody else has the tray");
    }
    service::ask(bus, service::SYSTEMD, "RestartUnit", &("plasma-kded6.service", "replace")).await?;
    let late = async { Timer::after(Duration::from_secs(10)).await; None };
    future::or(ours.next(), late).await.map(|_| ()).context("KDE's daemon doesn't let go of the tray")
}

pub async fn run(bus: Connection, ready: Ready) -> Result<()> {
    let tray = Tray::default();
    // Whoever loses a name and has no other owner for it. The bus says that for every program that ends.
    let mut endings = DBusProxy::new(&bus).await?.receive_name_owner_changed_with_args(&[(2, "")]).await?;
    let mut own = Offer::new(&bus, PATH, tray.clone()).await?;
    take_name(&bus).await?;
    own.keep(NAME);
    drop(ready);
    let emitter = SignalEmitter::new(&bus, PATH)?;
    while let Some(ending) = endings.next().await {
        let Ok(ending) = ending.args() else { continue };
        for id in tray.gone(ending.name()) {
            Tray::status_notifier_item_unregistered(&emitter, &id).await?;
        }
    }
    bail!("the bus is gone")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings() {
        let tray = Tray::default();
        tray.items().extend([(":1.5/a", true), (":1.5/b", false), (":1.50/a", true), ("org.x/StatusNotifierItem", true)].map(|(id, there)| Item { id: id.into(), there }));
        assert_eq!(tray.gone(":1.5"), [":1.5/a"]);
        assert_eq!(tray.gone("org"), [""; 0]);
        assert_eq!(tray.gone("org.x"), ["org.x/StatusNotifierItem"]);
        assert_eq!(tray.items().len(), 1);
    }
}
