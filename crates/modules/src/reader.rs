// SPDX-FileCopyrightText: 2025 Nicolas Fella <nicolas.fella@gmx.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Switches the program on and off that reads the screen aloud. systemd starts it, also at the next login.
use crate::host::Ready;
use anyhow::Result;
use futures_lite::future;
use saphirre_kde::config::Config;
use saphirre_kde::service::{self, Offer};
use zbus::zvariant::OwnedValue;
use zbus::{Connection, interface};

const UNIT: &str = "orca.service";
const STATE: service::Place = ["org.freedesktop.systemd1", "/org/freedesktop/systemd1/unit/orca_2eservice", "org.freedesktop.DBus.Properties"];

async fn is(bus: &Connection, key: &str, wanted: &str) -> bool {
    let reply = service::ask(bus, STATE, "Get", &("org.freedesktop.systemd1.Unit", key)).await;
    reply.is_ok_and(|r| r.body().deserialize::<OwnedValue>().is_ok_and(|v| String::try_from(v).is_ok_and(|v| v == wanted)))
}

/// Whether that has worked
async fn switch(bus: &Connection, on: bool) -> bool {
    let files = if on { service::ask(bus, service::SYSTEMD, "EnableUnitFiles", &([UNIT].as_slice(), false, false)).await } else { service::ask(bus, service::SYSTEMD, "DisableUnitFiles", &([UNIT].as_slice(), false)).await };
    let unit = service::ask(bus, service::SYSTEMD, if on { "StartUnit" } else { "StopUnit" }, &(UNIT, "replace")).await;
    let errors: Vec<_> = [files, unit].into_iter().filter_map(Result::err).collect();
    for e in &errors {
        eprintln!("the screen reader doesn't go {}: {e}", if on { "on" } else { "off" });
    }
    errors.is_empty()
}

struct Reader;

#[interface(name = "org.kde.screenreader")]
impl Reader {
    #[zbus(name = "toggle")]
    async fn toggle(&self, #[zbus(connection)] bus: &Connection) { _ = switch(bus, !is(bus, "ActiveState", "active").await).await }

    #[zbus(name = "enabled")]
    async fn enabled(&self, #[zbus(connection)] bus: &Connection) -> bool { is(bus, "UnitFileState", "enabled").await }

    #[zbus(name = "enabledByDefault")]
    fn enabled_by_default(&self) -> bool { false }

    #[zbus(name = "setEnabled")]
    async fn set_enabled(&self, enabled: bool, #[zbus(connection)] bus: &Connection) { _ = switch(bus, enabled).await }
}

pub async fn run(bus: Connection, ready: Ready) -> Result<()> {
    // Older versions of KDE started it themselves.
    let (mut settings, group) = (Config::open("kaccessrc"), "ScreenReader");
    if !settings.get(group, "SystemdManaged", false) {
        // If there is none yet, it's switched on after somebody has installed one.
        if !settings.get(group, "Enabled", false) || switch(&bus, true).await {
            settings.set(group, "SystemdManaged", &true);
            settings.delete(group, "Enabled");
            settings.saved().await?;
        }
    }
    let _own = Offer::new(&bus, "/modules/screenreader", Reader).await?;
    drop(ready);
    future::pending().await
}
