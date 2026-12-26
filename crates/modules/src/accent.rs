// SPDX-FileCopyrightText: 2022 Tanbir Jishan <tantalising007@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The accent colour of the wallpaper. The desktop sends it with every new picture, and here it gets into the settings if
//! the user wants that.
use crate::host::Ready;
use anyhow::{Context, Result};
use futures_lite::future;
use saphirre_kde::colors::{self, Color};
use saphirre_kde::config::Config;
use saphirre_kde::service::{self, Offer};
use zbus::{Connection, interface};

const NAME: &str = "org.kde.plasmashell.accentColor";
const COMPOSITOR: [&str; 3] = ["org.kde.KWin", "/org/kde/KWin/BlendChanges", "org.kde.KWin.BlendChanges"];
/// How long the old colours fade into the new ones, in ms
const FADE: i32 = 300;

struct Accent;

#[interface(name = "org.kde.plasmashell.accentColor")]
impl Accent {
    /// One after the other, because all of them write the same file.
    #[zbus(name = "setAccentColor")]
    async fn set(&mut self, accent_color: u32, #[zbus(connection)] bus: &Connection) {
        if let Err(e) = take(bus, Color::argb(accent_color)).await {
            eprintln!("no new accent colour: {e:#}");
        }
    }
}

async fn take(bus: &Connection, color: Color) -> Result<()> {
    let mut settings = Config::open("kdeglobals");
    if !settings.get("General", "accentColorFromWallpaper", false) {
        return Ok(());
    }
    let name = settings.get("General", "ColorScheme", "BreezeLight".to_owned());
    let file = colors::find(&name).with_context(|| format!("no colour scheme {name}"))?;
    // It has to know before programs start to change. Other compositors don't have that.
    let _ = service::ask(bus, COMPOSITOR, "start", &FADE).await;
    colors::apply(&file, &mut settings, Some(color))?;
    if color == Color::CLEAR { settings.delete("General", "AccentColor") } else { settings.set("General", "AccentColor", &color) }
    colors::save(bus, &mut settings).await
}

pub async fn run(bus: Connection, ready: Ready) -> Result<()> {
    let mut offer = Offer::new(&bus, "/AccentColor", Accent).await?;
    offer.name(NAME).await?;
    drop(ready);
    future::pending().await
}
