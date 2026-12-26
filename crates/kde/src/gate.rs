// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls that aren't for us don't get further than this: somebody can pass them on, or start first what they are for. In
//! KDE's programs, Qt shows them every message. Here, whoever reads the messages from the bus leaves some out.
use anyhow::{Context, Result, bail};
use async_channel::{Receiver, Sender};
use async_io::Async;
use serde::{Serialize, Serializer};
use std::os::fd::OwnedFd;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::{fmt, io};
use zbus::address::transport::{Transport, UnixSocket};
use zbus::conn::AuthMechanism;
use zbus::connection::socket::{BoxedSplit, ReadHalf, Split};
use zbus::fdo::ConnectionCredentials;
use zbus::message::{Body, Flags, Message, Type};
use zbus::zvariant::{DynamicType, Signature, Structure, StructureBuilder};
use zbus::{Address, Connection, connection};

type Filter = Box<dyn Fn(&Message) -> bool + Send + Sync>;

struct Gate {
    bus: Box<dyn ReadHalf>,
    /// Which calls are for the objects of this program
    is_ours: Filter,
    others: Sender<Message>,
}

impl fmt::Debug for Gate {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("Gate") }
}

#[async_trait::async_trait]
impl ReadHalf for Gate {
    async fn receive_message(&mut self, number: u64, bytes: &mut Vec<u8>, files: &mut Vec<OwnedFd>) -> zbus::Result<Message> {
        loop {
            let message = self.bus.receive_message(number, bytes, files).await?;
            if message.message_type() != Type::MethodCall || (self.is_ours)(&message) {
                return Ok(message);
            }
            let _ = self.others.try_send(message);
        }
    }

    async fn recvmsg(&mut self, to: &mut [u8]) -> io::Result<(usize, Vec<OwnedFd>)> { self.bus.recvmsg(to).await }

    fn can_pass_unix_fd(&self) -> bool { self.bus.can_pass_unix_fd() }

    async fn peer_credentials(&mut self) -> io::Result<ConnectionCredentials> { self.bus.peer_credentials().await }

    fn auth_mechanism(&self) -> AuthMechanism { self.bus.auth_mechanism() }
}

/// The session's bus, like `service::session`. Calls that aren't ours come out at the other end.
pub async fn session(is_ours: impl Fn(&Message) -> bool + Send + Sync + 'static) -> Result<(Connection, Receiver<Message>)> {
    let address = Address::session()?;
    let Transport::Unix(place) = address.transport() else { bail!("the session's bus isn't on this computer") };
    let stream = match place.path() {
        UnixSocket::File(path) => UnixStream::connect(path)?,
        UnixSocket::Abstract(name) => UnixStream::connect_addr(&SocketAddr::from_abstract_name(name.as_bytes())?)?,
        _ => bail!("there is no session's bus yet"),
    };
    let (others, calls) = async_channel::unbounded();
    let (read, write) = BoxedSplit::from(Async::new(stream)?).take();
    let gate: Box<dyn ReadHalf> = Box::new(Gate { bus: read, is_ours: Box::new(is_ours), others });
    let bus = connection::Builder::socket(Split::new(gate, write)).internal_executor(false).build().await?;
    Ok((bus, calls))
}

/// Whatever is in a message
pub enum Content<'a> {
    None,
    Some(Structure<'a>),
}

impl<'a> Content<'a> {
    /// `body` is that of `message`.
    pub fn of(message: &Message, body: &'a Body) -> zbus::Result<Self> {
        if *body.signature() == Signature::Unit {
            return Ok(Self::None);
        }
        let all: Structure = body.deserialize()?;
        // zbus makes no difference between two things, and one thing that has two parts.
        let is_one = written(message.data()).is_some_and(|s| s != body.signature().to_string_no_parens().as_bytes());
        Ok(Self::Some(if is_one { StructureBuilder::new().append_field(all.into()).build()? } else { all }))
    }
}

/// The signature of what is in a message, as it stands there
fn written(message: &[u8]) -> Option<&[u8]> {
    const FIELDS: usize = 16;
    const SIGNATURE: u8 = 8;
    let number = |at: usize| {
        let four = *message.get(at..)?.first_chunk()?;
        Some(if message.first() == Some(&b'l') { u32::from_le_bytes(four) } else { u32::from_be_bytes(four) } as usize)
    };
    let (mut at, end) = (FIELDS, FIELDS + number(FIELDS - 4)?);
    while at < end {
        // Its number, and what kind of thing it is: a text, a signature or a number
        let [field, 1, kind, 0] = *message.get(at..)?.first_chunk()? else { return None };
        at += 4;
        at += match kind {
            b'g' => {
                let len = usize::from(*message.get(at)?);
                if field == SIGNATURE {
                    return message.get(at + 1..at + 1 + len);
                }
                len + 2
            }
            b'u' => 4,
            b's' | b'o' => number(at)? + 5,
            _ => return None,
        };
        at = at.next_multiple_of(8);
    }
    None
}

impl Serialize for Content<'_> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::None => ().serialize(to),
            Self::Some(all) => all.serialize(to),
        }
    }
}

impl DynamicType for Content<'_> {
    fn signature(&self) -> Signature {
        match self {
            Self::None => Signature::Unit,
            Self::Some(all) => all.signature().clone(),
        }
    }
}

/// Says no, if whoever has called wants to know.
pub async fn refuse(bus: &Connection, call: &Message, name: &str, why: &str) -> zbus::Result<()> {
    if !call.primary_header().flags().contains(Flags::NoReplyExpected) {
        bus.reply_error(&call.header(), name, &why).await?;
    }
    Ok(())
}

/// Gives a call to somebody else, and what comes back to the one who called. For `to`, we are the ones who call. Says
/// what came back, if it isn't an error.
pub async fn pass_on(bus: &Connection, call: &Message, to: &str) -> Result<Option<Message>> {
    let (header, body) = (call.header(), call.body());
    let (path, member) = (header.path().context("no path")?, header.member().context("no name")?);
    let what = Content::of(call, &body)?;
    if call.primary_header().flags().contains(Flags::NoReplyExpected) {
        // The bus only keeps in mind so many calls that somebody waits for.
        let new = Message::method_call(path, member)?.destination(to)?.with_flags(Flags::NoReplyExpected)?;
        let new = if let Some(interface) = header.interface() { new.interface(interface)? } else { new };
        bus.send(&new.build(&what)?).await?;
        return Ok(None);
    }
    let reply = bus.call_method(Some(to), path, header.interface(), member, &what).await;
    match reply {
        Ok(reply) => {
            bus.reply(&header, &Content::of(&reply, &reply.body())?).await?;
            return Ok(Some(reply));
        }
        Err(zbus::Error::MethodError(name, text, _)) => bus.reply_error(&header, name, &text.unwrap_or_default()).await?,
        Err(e) => bus.reply_error(&header, "org.freedesktop.DBus.Error.Failed", &e.to_string()).await?,
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    #[test]
    fn contents_stay_the_same() {
        let call = |body: &Content| Message::method_call("/a", "b").unwrap().build(body).unwrap();
        let first = Message::method_call("/a", "b").unwrap().build(&(1u32, "x", vec![(true, Value::from("y"))])).unwrap();
        let new = || Message::method_call("/a/bc", "b").unwrap().destination("org.a").unwrap();
        // One thing with two parts isn't the same as two things.
        let all = [first, new().build(&()).unwrap(), new().build(&((1u32, 2u32),)).unwrap(), new().build(&(1u32, 2u32)).unwrap(), new().build(&"x").unwrap(), new().build(&(("x",),)).unwrap(), new().build(&(("x",), 1u8)).unwrap()];
        let texts = all.each_ref().map(|m| written(m.data()).map(|s| String::from_utf8_lossy(s).into_owned()));
        assert_eq!(texts.each_ref().map(|t| t.as_deref()), [Some("usa(bv)"), None, Some("(uu)"), Some("uu"), Some("s"), Some("(s)"), Some("(s)y")]);
        for (message, text) in all.iter().zip(texts) {
            let body = message.body();
            let second = call(&Content::of(message, &body).unwrap());
            assert_eq!(written(second.data()).map(|s| String::from_utf8_lossy(s).into_owned()), text);
            assert_eq!((body.signature(), body.data().bytes()), (second.body().signature(), second.body().data().bytes()));
        }
    }
}
