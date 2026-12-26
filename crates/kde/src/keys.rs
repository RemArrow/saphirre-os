// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keys that work in every program. The window manager looks after them, and people can change them in the settings.
use crate::service::{self, Place};
use anyhow::Result;
use futures_lite::{Stream, StreamExt};
use zbus::fdo::DBusProxy;
use zbus::message::Type;
use zbus::{Connection, MatchRule, MessageStream};

pub const PLACE: Place = ["org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel"];
/// This is what the action has now, unless somebody chose another one, and this is what it had from the start.
const PRESENT: u32 = 2;
const DEFAULT: u32 = 8;

/// Something that keys can do: the program's identifier, the action's, and both names for people.
pub type Action = [String; 4];

/// One combination of keys, in Qt's numbers. 0 is none.
pub async fn register(bus: &Connection, action: &Action, keys: &[i32], first_time: bool) -> zbus::Result<()> {
    let action = &action[..];
    let keys: Vec<(Vec<i32>,)> = keys.iter().map(|k| (vec![*k, 0, 0, 0],)).collect();
    service::ask(bus, PLACE, "doRegister", &(action,)).await?;
    service::ask(bus, PLACE, "setShortcutKeys", &(action, &keys, PRESENT)).await?;
    if first_time {
        service::ask(bus, PLACE, "setShortcutKeys", &(action, &keys, DEFAULT)).await?;
    }
    Ok(())
}

/// The keys do nothing any more, until somebody registers them again.
pub async fn give_up(bus: &Connection, action: &Action) -> zbus::Result<()> { service::tell(bus, PLACE, "setInactive", &(&action[..],)).await }

/// Actions of a program whose keys somebody presses, and whether it is only because they hold them.
pub async fn pressed(bus: &Connection, program: &str) -> Result<impl Stream<Item = (String, bool)> + use<>> {
    let rule = MatchRule::builder().msg_type(Type::Signal).path(format!("/component/{program}"))?.interface("org.kde.kglobalaccel.Component")?.build();
    Ok(MessageStream::for_match_rule(rule, bus, None).await?.filter_map(|message| {
        let message = message.ok()?;
        let held = match message.header().member()?.as_str() {
            "globalShortcutPressed" => false,
            "globalShortcutRepeated" => true,
            _ => return None,
        };
        let (_, action, _): (String, String, i64) = message.body().deserialize().ok()?;
        Some((action, held))
    }))
}

/// Actions of a program whose keys nobody presses any more.
pub async fn released(bus: &Connection, program: &str) -> Result<impl Stream<Item = String> + use<>> {
    let rule = MatchRule::builder().msg_type(Type::Signal).path(format!("/component/{program}"))?.interface("org.kde.kglobalaccel.Component")?.member("globalShortcutReleased")?.build();
    Ok(MessageStream::for_match_rule(rule, bus, None).await?.filter_map(|message| {
        let (_, action, _): (String, String, i64) = message.ok()?.body().deserialize().ok()?;
        Some(action)
    }))
}

/// Every time the window manager starts again and knows nothing any more.
pub async fn forgotten(bus: &Connection) -> Result<impl Stream<Item = ()> + use<>> {
    let changes = DBusProxy::new(bus).await?.receive_name_owner_changed_with_args(&[(0, PLACE[0])]).await?;
    Ok(changes.filter_map(|c| c.args().is_ok_and(|a| a.new_owner().is_some()).then_some(())))
}
