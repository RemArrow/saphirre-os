// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the computer is, from GeoClue. It is not part of the system, only who installs it gets this.
use crate::sun::Place;
use anyhow::{Context, Result};
use futures_lite::StreamExt;
use saphirre_kde::service;
use zbus::proxy;
use zbus::zvariant::OwnedObjectPath;

#[proxy(interface = "org.freedesktop.GeoClue2.Manager", default_service = "org.freedesktop.GeoClue2", default_path = "/org/freedesktop/GeoClue2/Manager", gen_blocking = false)]
trait Manager {
    fn get_client(&self) -> zbus::Result<OwnedObjectPath>;
}

#[proxy(interface = "org.freedesktop.GeoClue2.Client", default_service = "org.freedesktop.GeoClue2", gen_blocking = false)]
trait Client {
    fn start(&self) -> zbus::Result<()>;
    #[zbus(signal)]
    fn location_updated(&self, old: OwnedObjectPath, new: OwnedObjectPath);
    #[zbus(property)]
    fn set_desktop_id(&self, id: &str) -> zbus::Result<()>;
    #[zbus(property)]
    fn set_requested_accuracy_level(&self, level: u32) -> zbus::Result<()>;
    #[zbus(property)]
    fn set_time_threshold(&self, seconds: u32) -> zbus::Result<()>;
}

#[proxy(interface = "org.freedesktop.GeoClue2.Location", default_service = "org.freedesktop.GeoClue2", gen_blocking = false)]
trait Location {
    #[zbus(property(emits_changed_signal = "false"))]
    fn latitude(&self) -> zbus::Result<f64>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn longitude(&self) -> zbus::Result<f64>;
}

/// The city is enough: the sun needs four minutes for a degree.
const CITY: u32 = 4;

/// Calls `found` for every place, and only ends when there is no way to know.
pub async fn watch(mut found: impl AsyncFnMut(Place) -> Result<()>) -> Result<()> {
    let bus = service::system().await?;
    service::drive(&bus, async {
        let path = ManagerProxy::new(&bus).await?.get_client().await.context("no location service")?;
        let client = ClientProxy::new(&bus, path).await?;
        client.set_desktop_id("org.kde.knighttimed").await?;
        client.set_requested_accuracy_level(CITY).await?;
        client.set_time_threshold(3600).await?;
        let mut updates = service::flow(&bus, client.receive_location_updated().await?);
        client.start().await.context("not allowed to know the location")?;
        while let Some(update) = updates.next().await {
            let location = LocationProxy::new(&bus, update.args()?.new).await?;
            if let Some(place) = Place::new(location.latitude().await?, location.longitude().await?) {
                found(place).await?;
            }
        }
        anyhow::bail!("the location service is gone")
    })
    .await
}
