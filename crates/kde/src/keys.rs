// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keys that work in every program. The window manager looks after them, and people can change them in the settings.
use crate::service::{self, Place};
use anyhow::Result;
use futures_lite::{Stream, StreamExt};
use zbus::message::Type;
use zbus::{Connection, MatchRule};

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

/// The actions of a program that ends before its connection does. Their keys work for as long as somebody has this.
pub struct Keys {
    bus: Connection,
    all: Vec<(Action, Vec<i32>)>,
}

impl Keys {
    pub fn new(bus: &Connection, all: impl IntoIterator<Item = (Action, Vec<i32>)>) -> Self { Self { bus: bus.clone(), all: all.into_iter().collect() } }

    /// Without them, everything else goes on.
    pub async fn register(&self, first_time: bool) {
        for (action, keys) in &self.all {
            if let Err(e) = register(&self.bus, action, keys, first_time).await {
                return eprintln!("no keys for {}: {e}", action[0]);
            }
        }
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        let (bus, all) = (self.bus.clone(), std::mem::take(&mut self.all));
        service::leave(&self.bus, async move {
            for (action, _) in all {
                let _ = give_up(&bus, &action).await;
            }
        });
    }
}

/// The keys do nothing any more, until somebody registers them again.
pub async fn give_up(bus: &Connection, action: &Action) -> zbus::Result<()> { service::tell(bus, PLACE, "setInactive", &(&action[..],)).await }

/// What somebody does with a key
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Down,
    /// Still down
    Held,
    Up,
}

/// Actions of a program, and what happens with their keys, in this order: somebody can be very quick.
pub async fn moves(bus: &Connection, program: &str) -> Result<impl Stream<Item = (String, Move)> + use<>> {
    let rule = MatchRule::builder().msg_type(Type::Signal).path(format!("/component/{program}"))?.interface("org.kde.kglobalaccel.Component")?.build();
    Ok(service::listen(bus, rule).await?.filter_map(|message| {
        let message = message.ok()?;
        let how = match message.header().member()?.as_str() {
            "globalShortcutPressed" => Move::Down,
            "globalShortcutRepeated" => Move::Held,
            "globalShortcutReleased" => Move::Up,
            _ => return None,
        };
        let (_, action, _): (String, String, i64) = message.body().deserialize().ok()?;
        Some((action, how))
    }))
}

/// Actions of a program whose keys somebody presses, and whether it is only because they hold them.
pub async fn pressed(bus: &Connection, program: &str) -> Result<impl Stream<Item = (String, bool)> + use<>> {
    Ok(moves(bus, program).await?.filter_map(|(action, how)| (how != Move::Up).then_some((action, how == Move::Held))))
}

/// Every time the window manager starts again and knows nothing any more.
pub async fn forgotten(bus: &Connection) -> Result<impl Stream<Item = ()> + use<>> {
    let changes = service::owners(bus, &[(0, PLACE[0])]).await?;
    Ok(changes.filter_map(|c| c.args().is_ok_and(|a| a.new_owner().is_some()).then_some(())))
}
