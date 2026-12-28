// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keys that work in every program. The window manager looks after them, and people can change them in the settings.
use crate::key_names::Steps;
use crate::service::{self, Place};
use anyhow::Result;
use futures_lite::{Stream, StreamExt};
use zbus::message::{Flags, Type};
use zbus::zvariant::OwnedObjectPath;
use zbus::{Connection, MatchRule, Message};

pub const PLACE: Place = ["org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel"];
/// This is what the action has now, unless somebody chose another one, and this is what it had from the start.
const PRESENT: u32 = 2;
const DEFAULT: u32 = 8;
const COMPONENT: &str = "org.kde.kglobalaccel.Component";
/// Nobody has registered anything for this program.
const NOBODY: &str = "org.kde.kglobalaccel.NoSuchComponent";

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

/// What the service knows about an action
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub id: String,
    pub text: String,
    pub keys: Vec<Steps>,
}

type Wire = Vec<(Vec<i32>,)>;

fn from_wire(all: Wire) -> Vec<Steps> { all.iter().map(|(keys,)| std::array::from_fn(|i| keys.get(i).copied().unwrap_or(0))).filter(|keys: &Steps| keys[0] != 0).collect() }

/// All actions of a program, also those that do nothing at the moment
pub async fn known(bus: &Connection, program: &str) -> zbus::Result<Vec<Known>> {
    /// The action's identifier and name, those of its program and of a group of actions, its keys, and the usual ones
    type Info = (String, String, String, String, String, String, Vec<i32>, Vec<i32>);
    let place: OwnedObjectPath = match service::ask(bus, PLACE, "getComponent", &program).await {
        Err(zbus::Error::MethodError(name, ..)) if name.as_str() == NOBODY => return Ok(Vec::new()),
        reply => reply?.body().deserialize()?,
    };
    let infos: Vec<Info> = service::ask(bus, [PLACE[0], place.as_str(), COMPONENT], "allShortcutInfos", &()).await?.body().deserialize()?;
    let mut all = Vec::new();
    for (id, text, whose, _, _, _, first, _) in infos {
        if whose != program {
            continue;
        }
        // These are only the first steps.
        let keys = if first.is_empty() { Wire::new() } else { service::ask(bus, PLACE, "shortcutKeys", &(&[program, &id, "", ""][..],)).await?.body().deserialize()? };
        all.push(Known { id, text, keys: from_wire(keys) });
    }
    Ok(all)
}

/// Whether no action has these keys yet, nor longer or shorter ones that begin like them. The service itself lets several
/// have the same.
pub async fn are_free(bus: &Connection, keys: &Steps) -> zbus::Result<bool> { service::ask(bus, PLACE, "globalShortcutAvailable", &((keys.to_vec(),), "")).await?.body().deserialize() }

/// The action works from now on. If it's new, it gets these keys. `usual` are those that people can go back to in the settings.
/// Says which ones it has now.
pub async fn offer(bus: &Connection, action: &Action, keys: &[Steps], usual: Option<Steps>) -> zbus::Result<Vec<Steps>> {
    let action = &action[..];
    let wire = |keys: &[Steps]| -> Wire { keys.iter().map(|k| (k.to_vec(),)).collect() };
    service::ask(bus, PLACE, "doRegister", &(action,)).await?;
    if let Some(usual) = usual {
        service::ask(bus, PLACE, "setShortcutKeys", &(action, wire(&[usual]), DEFAULT)).await?;
    }
    Ok(from_wire(service::ask(bus, PLACE, "setShortcutKeys", &(action, wire(keys), PRESENT)).await?.body().deserialize()?))
}

/// The service doesn't know the action any more, and its keys are free.
pub async fn forget(bus: &Connection, program: &str, action: &str) -> zbus::Result<()> { service::ask(bus, PLACE, "unregister", &(program, action)).await.map(drop) }

/// Somebody has changed the keys of an action in the settings: the program, the action, and what it has now.
pub async fn changes(bus: &Connection) -> Result<impl Stream<Item = (String, String, Vec<Steps>)> + use<>> {
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(PLACE[0])?.path(PLACE[1])?.interface(PLACE[2])?.member("yourShortcutsChanged")?.build();
    Ok(service::listen(bus, rule).await?.filter_map(|message| {
        let (action, keys): (Vec<String>, Wire) = message.ok()?.body().deserialize().ok()?;
        let mut names = action.into_iter();
        Some((names.next()?, names.next()?, from_wire(keys)))
    }))
}

/// The keys do nothing any more, until somebody registers them again. At the end of the session, this doesn't start the service.
pub async fn give_up(bus: &Connection, action: &Action) -> zbus::Result<()> {
    let message = Message::method_call(PLACE[1], "setInactive")?.destination(PLACE[0])?.interface(PLACE[2])?.with_flags(Flags::NoReplyExpected)?.with_flags(Flags::NoAutoStart)?;
    bus.send(&message.build(&(&action[..],))?).await
}

/// What somebody does with a key
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Down,
    /// Still down
    Held,
    Up,
}

/// Where the service has a program. Several can have the same place.
fn place(program: &str) -> String {
    let is_plain = |c: u16| char::from_u32(c.into()).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    let name: String = program.encode_utf16().map(|c| if is_plain(c) { char::from(c as u8) } else { '_' }).collect();
    format!("/component/{name}")
}

/// The program, its action, what happens with its keys, and when
fn moved(message: zbus::Result<Message>) -> Option<(String, String, Move, i64)> {
    let message = message.ok()?;
    let how = match message.header().member()?.as_str() {
        "globalShortcutPressed" => Move::Down,
        "globalShortcutRepeated" => Move::Held,
        "globalShortcutReleased" => Move::Up,
        _ => return None,
    };
    let (program, action, time) = message.body().deserialize().ok()?;
    Some((program, action, how, time))
}

/// Actions of a program, and what happens with their keys, in this order: somebody can be very quick.
pub async fn moves(bus: &Connection, program: &str) -> Result<impl Stream<Item = (String, Move)> + use<>> {
    let rule = MatchRule::builder().msg_type(Type::Signal).path(format!("/component/{program}"))?.interface(COMPONENT)?.build();
    Ok(service::listen(bus, rule).await?.filter_map(|message| moved(message).map(|(_, action, how, _)| (action, how))))
}

/// The same with the time, for a program whose identifier can have any characters. Nobody but the service can say it.
pub async fn moves_in_time(bus: &Connection, program: &str) -> Result<impl Stream<Item = (String, Move, i64)> + use<>> {
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(PLACE[0])?.path(place(program))?.interface(COMPONENT)?.build();
    let program = program.to_owned();
    Ok(service::listen(bus, rule).await?.filter_map(move |message| moved(message).filter(|(whose, ..)| *whose == program).map(|(_, action, how, time)| (action, how, time))))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert_eq!(["kwin", "org.a-b.C_d", "ä\u{1f468}b"].map(place), ["/component/kwin", "/component/org_a_b_C_d", "/component/___b"]);
        assert_eq!(from_wire(vec![(vec![1, 2, 0, 0],), (vec![3],), (vec![],)]), [[1, 2, 0, 0], [3, 0, 0, 0]]);
    }
}
