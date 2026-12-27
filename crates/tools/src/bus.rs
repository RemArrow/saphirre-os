// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user's bus, for programs that say one thing and end.
use anyhow::Result;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Duration;
use zbus::blocking::connection::Builder;
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::DynamicType;
use zbus::{Error, MatchRule};

const BUS: [&str; 3] = ["org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus"];
/// As long as Qt waits
const PATIENCE: Duration = Duration::from_secs(25);

/// Keys that have changed, in their groups
pub type News = BTreeMap<String, Vec<Vec<u8>>>;

pub fn session() -> Result<Connection, Error> {
    static BUS: OnceLock<Connection> = OnceLock::new();
    if let Some(bus) = BUS.get() {
        return Ok(bus.clone());
    }
    let bus = Builder::session()?.method_timeout(PATIENCE).build()?;
    Ok(BUS.get_or_init(|| bus).clone())
}

/// An error as programs get it
pub struct Wrong {
    pub name: String,
    pub text: String,
}

impl From<Error> for Wrong {
    fn from(error: Error) -> Self {
        let known = |name: &str, text: &str| Self { name: name.into(), text: text.into() };
        match error {
            Error::MethodError(name, text, _) => known(&name, &text.unwrap_or_default()),
            Error::InputOutput(e) if e.kind() == std::io::ErrorKind::TimedOut => known("org.freedesktop.DBus.Error.NoReply", "Did not receive a reply. Possible causes include: the remote application did not send a reply, the message bus security policy blocked the reply, the reply timeout expired, or the network connection was broken."),
            _ => known("org.freedesktop.DBus.Error.Disconnected", "Not connected to D-Bus server"),
        }
    }
}

/// Calls a method and waits until it is done. Without an interface, the program looks for the method in all of its own.
pub fn ask(name: &str, path: &str, interface: &str, method: &str, body: &(impl Serialize + DynamicType)) -> Result<(), Wrong> {
    session()?.call_method(Some(name), path, Some(interface).filter(|i| !i.is_empty()), method, body)?;
    Ok(())
}

pub fn has(name: &str) -> Result<bool, Error> { session()?.call_method(Some(BUS[0]), BUS[1], Some(BUS[2]), "NameHasOwner", &name)?.body().deserialize() }

/// Tells all programs, and waits until the bus has heard it. KDE's often ends before that, and then nobody hears it.
pub fn tell(path: &str, interface: &str, signal: &str, body: &(impl Serialize + DynamicType)) -> Result<()> {
    let bus = session()?;
    bus.emit_signal(None::<&str>, path, interface, signal, body)?;
    // It answers one after the other.
    bus.call_method(Some(BUS[0]), BUS[1], Some(BUS[2]), "GetId", &())?;
    Ok(())
}

/// Tells all programs which settings of a file are different now. They read them again.
pub fn changed(path: &str, news: &News) -> Result<()> { if news.is_empty() { Ok(()) } else { tell(path, "org.kde.kconfig.notify", "ConfigChanged", &(news,)) } }

/// Everything that happens to this name from now on: whether somebody has it
pub fn watch(name: &str) -> Result<impl Iterator<Item = bool> + use<>, Error> {
    let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(BUS[0])?.interface(BUS[2])?.member("NameOwnerChanged")?.add_arg(name.to_owned())?.build().into_owned();
    let all = MessageIterator::for_match_rule(rule, &session()?, None)?;
    let name = name.to_owned();
    // Any program can send something like this to us alone.
    let is_real = |m: &zbus::Message| m.header().sender().is_some_and(|s| s == BUS[0]);
    let owners = all.map_while(Result::ok).filter(is_real).filter_map(|m| m.body().deserialize::<(String, String, String)>().ok());
    Ok(owners.filter(move |(whose, ..)| *whose == name).map(|(_, _, new)| !new.is_empty()))
}
