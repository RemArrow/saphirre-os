// SPDX-FileCopyrightText: 2023 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2025 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Another picture for the desktop, the lock screen or both.
use crate::questions::{Answer, CANCELLED, DONE, Questions, Who};
use crate::values::{Options, clean, flag, text};
use crate::windows;
use anyhow::{Result, bail, ensure};
use saphirre_kde::config::{Config, INSIDE};
use saphirre_kde::service::{self, Place};
use saphirre_portal::{Ask, What};
use std::collections::HashMap;
use zbus::Connection;
use zbus::zvariant::{OwnedObjectPath, Value};

const SHELL: Place = ["org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell"];
/// What shows a single picture
const PLUGIN: &str = "org.kde.image";
const DESKTOP: [&str; 2] = ["Allow %1 to change the desktop wallpaper?", "Allow an unidentifiable application to change the desktop wallpaper?"];
const LOCK_SCREEN: [&str; 2] = ["Allow %1 to change the lock screen wallpaper?", "Allow an unidentifiable application to change the lock screen wallpaper?"];
const BOTH: [&str; 2] = ["Allow %1 to change desktop and lock screen wallpapers?", "Allow an unidentifiable application to change desktop and lock screen wallpapers?"];

type Call = (OwnedObjectPath, String, String, String, Options);

/// Nothing else has pictures in it.
fn is_picture(address: &str) -> bool {
    let kind = address.split_once(':').map(|(kind, rest)| (kind.to_ascii_lowercase(), rest));
    kind.is_some_and(|(kind, rest)| ["file", "http", "https"].contains(&&*kind) && !rest.trim_matches('/').is_empty() && !address.chars().any(char::is_control))
}

fn is_here(address: &str) -> bool { address.to_ascii_lowercase().starts_with("file:///") }

async fn on_desktop(bus: &Connection, address: &str) -> Result<()> {
    let count = blocking::unblock(windows::screens).await;
    for screen in 0..count {
        service::ask(bus, SHELL, "setWallpaper", &(PLUGIN, HashMap::from([("Image", Value::from(address))]), screen)).await?;
    }
    Ok(())
}

fn on_lock_screen(address: &str) -> Result<()> {
    let mut config = Config::open("kscreenlockerrc");
    config.set("Greeter", "WallpaperPlugin", &PLUGIN.to_owned());
    config.set(&["Greeter", "Wallpaper", PLUGIN, "General"].join(&INSIDE.to_string()), "Image", &address.to_owned());
    config.save()
}

pub async fn ask(questions: Questions, (_, id, parent, address, options): Call) -> Result<Answer> {
    let (desktop, lock_screen, [named, unknown]) = match text(&options, "set-on").as_deref() {
        Some("background") => (true, false, DESKTOP),
        Some("lockscreen") => (false, true, LOCK_SCREEN),
        Some("both") => (true, true, BOTH),
        _ => bail!("a wallpaper for an unknown place"),
    };
    ensure!(is_picture(&address), "this is no wallpaper: {address:?}");
    // Without one, the front half has asked already.
    if flag(&options, "show-preview") != Some(false) {
        let who = Who::find(&id).await;
        let word = |context, text| who.words.get(context, text);
        let ask = Ask {
            title: word("@title:window", "Wallpaper Change Requested"),
            text: who.question(["@info %1 is the application name", named], ["@info", unknown]),
            icon: "preferences-desktop-wallpaper".into(),
            yes: word("@action:button Allow the application to change the wallpaper", "Allow"),
            no: word("@action:button Deny the applicatinon's request to change the wallpaper", "Deny"),
            what: What::Picture { is_here: is_here(&address), address: if is_here(&address) { address.clone() } else { clean(&address) } },
            ..who.ask(parent, &options)
        };
        if !questions.ask(ask).await?.yes {
            return Ok((CANCELLED, HashMap::new()));
        }
    }
    if desktop {
        on_desktop(questions.bus(), &address).await?;
    }
    if lock_screen {
        blocking::unblock(move || on_lock_screen(&address)).await?;
    }
    Ok((DONE, HashMap::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert!(["file:///a.png", "FILE:///a b", "https://a.org/b.jpg", "http://a"].iter().all(|a| is_picture(a)));
        assert!(!["", "/a.png", "a", "file:", "file:///", "http://", "javascript:alert(1)", "image://package/get", "file:///a\nb"].iter().any(|a| is_picture(a)));
        assert!(is_here("file:///a.png") && !is_here("file://server/a.png") && !is_here("https://a/file:///"));
    }
}
