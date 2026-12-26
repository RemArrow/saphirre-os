// SPDX-FileCopyrightText: 2009-2014 Lukáš Tinkl <ltinkl@redhat.com>, and the authors of Solid
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (LGPL-2.1-only OR LGPL-3.0-only) AND GPL-3.0-or-later

//! Opens a disk so that its files can be read, like KDE's Solid does. Other programs hear about it, and show what goes
//! wrong.
use crate::unlock;
use anyhow::Result;
use saphirre_kde::bus::{Objects, list, path};
use saphirre_kde::disks::{Object, objects};
use saphirre_kde::text::QtTexts;
use std::collections::HashMap;
use zbus::Connection;
use zbus::zvariant::{DynamicType, OwnedObjectPath, Value};

const SERVICE: &str = "org.freedesktop.UDisks2";
/// Of KDE's error numbers
const DENIED: i32 = 1;
const CANCELLED: i32 = 4;

pub fn drive<'a>(all: &'a Objects, block: &Object) -> Object<'a> { Object::new(all, block.path("Drive").as_deref()) }

/// The part of an unlocked disk that can be read
fn inside(block: &Object) -> Option<String> { path(block.with("CleartextDevice"), "CleartextDevice") }

/// Something with files that can be opened
pub fn is_volume(block: &Object) -> bool { block.is("Filesystem") || block.is("Encrypted") }

pub fn is_open(all: &Objects, block: &Object) -> bool {
    let is_mounted = |b: &Object| !list::<Vec<u8>>(b.with("MountPoints"), "MountPoints").is_empty();
    if block.is("Encrypted") { inside(block).is_some_and(|p| is_mounted(&Object::new(all, Some(&p)))) } else { is_mounted(block) }
}

/// Somebody has said that nobody should see it.
pub fn is_hidden(all: &Objects, block: &Object) -> bool {
    let options: Vec<String> = list(block.with("UserspaceMountOptions"), "UserspaceMountOptions");
    let image = block.file("BackingFile");
    let is_empty = block.is("PartitionTable") && !block.is("Filesystem") && !drive(all, block).yes("Optical");
    block.yes("HintIgnore") || options.iter().any(|o| o == "x-gdu.hide") || block.is("Swapspace") || is_empty || !image.is_empty() && !image.starts_with(&std::env::var("HOME").unwrap_or_default())
}

fn drive_icon(drive: &Object) -> String {
    let hint = drive.text("HintIconName");
    let is_reader = list::<String>(drive.with("MediaCompatibility"), "MediaCompatibility").iter().any(|m| m.contains("optical_"));
    match () {
        () if !hint.is_empty() => hint,
        () if is_reader => "drive-optical".into(),
        () if drive.yes("Removable") && !drive.yes("Optical") => if drive.text("ConnectionBus") == "usb" { "drive-removable-media-usb" } else { "drive-removable-media" }.into(),
        () => "drive-harddisk".into(),
    }
}

fn disc_icon(drive: &Object, media: &str) -> &'static str {
    let tracks = |key: &str| drive.with(key).get(key).and_then(|n| u32::try_from(n).ok()).unwrap_or(0) > 0;
    match (tracks("OpticalNumDataTracks"), tracks("OpticalNumAudioTracks")) {
        (true, true) => "media-optical-mixed-cd",
        (false, true) => "media-optical-audio",
        (true, false) => "media-optical-data",
        _ if drive.yes("OpticalBlank") => "media-optical-recordable",
        _ if media.starts_with("optical_dvd") || media.starts_with("optical_hddvd") => "media-optical-dvd",
        _ if media.starts_with("optical_bd") => "media-optical-blu-ray",
        _ => "media-optical",
    }
}

pub fn icon(all: &Objects, block: &Object) -> String {
    let (hint, drive) = (block.text("HintIconName"), drive(all, block));
    let media = drive.text("Media");
    if !hint.is_empty() {
        return hint;
    }
    if is_volume(block) && block.place("").is_some_and(|p| p == "/") {
        return "drive-harddisk-root".into();
    }
    if block.is("Loop") {
        let image = block.file("BackingFile");
        let (kind, is_unsure) = gio::content_type_guess(Some(&image), None::<&[u8]>);
        let name = gio::content_type_get_mime_type(&kind).map(|m| m.replace('/', "-"));
        return name.filter(|_| !image.is_empty() && !is_unsure).unwrap_or_else(|| "drive-harddisk".into());
    }
    if block.is("Swapspace") {
        return "drive-harddisk".into();
    }
    match &*media {
        "" => {}
        _ if drive.yes("Optical") => return disc_icon(&drive, &media).into(),
        "flash_ms" => return "media-flash-memory-stick".into(),
        "flash_sd" | "flash_sdhc" | "flash_sdxc" | "flash_mmc" => return "media-flash-sd-mmc".into(),
        "flash_sm" => return "media-flash-smart-media".into(),
        "thumb" => return "drive-removable-media-usb-pendrive".into(),
        "floppy" => return "media-floppy".into(),
        _ if media.starts_with("flash") => return "media-flash".into(),
        _ => {}
    }
    if drive.text("ConnectionBus") == "sdio" { "media-flash-sd-mmc".into() } else { drive_icon(&drive) }
}

/// KDE's number for it, and words for people
fn explain(e: &zbus::Error) -> (i32, String) {
    let (name, detail) = match e {
        zbus::Error::MethodError(name, detail, _) => (name.as_str(), detail.clone().unwrap_or_default()),
        e => ("", e.to_string()),
    };
    let (number, text) = match name.strip_prefix("org.freedesktop.UDisks2.Error.").unwrap_or(name) {
        "org.freedesktop.PolicyKit.Error.NotAuthorized" | "NotAuthorized" => (DENIED, "You are not authorized to perform this operation"),
        "DeviceBusy" => (2, "The device is currently busy"),
        "Failed" => (3, "The requested operation has failed"),
        "Cancelled" => (CANCELLED, "The requested operation has been canceled"),
        "OptionNotPermitted" => (5, "An invalid or malformed option has been given"),
        "NotSupported" => (6, "The kernel driver for this filesystem type is not available"),
        "AlreadyMounted" => (DENIED, "The device is already mounted"),
        "NotMounted" => (DENIED, "The device is not mounted"),
        "MountedByOtherUser" => (DENIED, "The device is mounted by another user"),
        "AlreadyUnmounting" => (DENIED, "The device is already unmounting"),
        "Timedout" => (DENIED, "The operation timed out"),
        "WouldWakeup" => (DENIED, "The operation would wake up a disk that is in a deep-sleep state"),
        "AlreadyCancelled" => (DENIED, "The operation has already been canceled"),
        "NotAuthorizedCanObtain" => (DENIED, "Cannot request authentication for this action. The PolicyKit authentication system appears to be not available."),
        "NotAuthorizedDismissed" => (CANCELLED, "The authentication prompt was canceled"),
        _ => (DENIED, "An unspecified error has occurred"),
    };
    (number, format!("{}: {detail}", QtTexts::load("solid6_qt").get("", text)))
}

/// Where Solid's signals about a device come from
fn place(id: &str) -> String {
    id.bytes().fold("/org/kde/solid/Device_".to_owned(), |all, b| if b.is_ascii_alphanumeric() { all + &char::from(b).to_string() } else { format!("{all}_{b:02X}") })
}

async fn say(bus: &Connection, id: &str, what: &str, with: &(impl serde::Serialize + DynamicType)) {
    if let Err(e) = bus.emit_signal(None::<&str>, place(id), "org.kde.Solid.Device", what, with).await {
        eprintln!("{id}: {e}");
    }
}

type Options = HashMap<&'static str, Value<'static>>;

/// Without an answer, the user doesn't want to say the password.
async fn set_up(bus: &Connection, system: &Connection, all: &Objects, id: &str) -> zbus::Result<Option<()>> {
    let block = Object::new(all, Some(id));
    let mut inner = inside(&block);
    if block.is("Encrypted") && inner.is_none() {
        let Some(reply) = unlock::ask(bus, all, id, None).await else { return Ok(None) };
        let new = system.call_method(Some(SERVICE), id, Some("org.freedesktop.UDisks2.Encrypted"), "Unlock", &(reply.text(), Options::new())).await?;
        inner = Some(new.body().deserialize::<OwnedObjectPath>()?.to_string());
        unlock::remember(bus, &block.text("IdUUID"), &reply).await;
    }
    let mut options = Options::new();
    if block.text("IdType") == "vfat" {
        // So that nobody waits for minutes before they can pull it out.
        options.insert("options", "flush".into());
    }
    system.call_method(Some(SERVICE), inner.as_deref().unwrap_or(id), Some("org.freedesktop.UDisks2.Filesystem"), "Mount", &options).await?;
    Ok(Some(()))
}

/// Whether that has worked. If not, other programs have heard why.
pub async fn open(bus: &Connection, system: &Connection, id: &str) -> Result<bool> {
    let all = objects(system).await?;
    say(bus, id, "setupRequested", &()).await;
    let (number, text) = match set_up(bus, system, &all, id).await {
        Ok(Some(())) => (0, String::new()),
        Ok(None) => (CANCELLED, String::new()),
        Err(e) => explain(&e),
    };
    say(bus, id, "setupDone", &(number, text)).await;
    Ok(number == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert_eq!(place("/org/a_b/sd-1.x"), "/org/kde/solid/Device__2Forg_2Fa_5Fb_2Fsd_2D1_2Ex");
    }
}
