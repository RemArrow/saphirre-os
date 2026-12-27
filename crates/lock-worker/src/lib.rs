// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the lock screen and its worker say to each other. One unnamed socket per attempt. Only its two ends can talk, and
//! closing either end wakes the other.
#![forbid(unsafe_code)]
use anyhow::{Result, ensure};
use rustix::net::{AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, recv, send, socketpair};
use std::os::fd::OwnedFd;
use zeroize::Zeroizing;

pub const SERVICES: [&str; 5] = ["kde", "kde-fingerprint", "kde-smartcard", "kde-face", "kde-u2f"];
pub const REGULAR: usize = 0;
pub const FINGER: usize = 1;
pub const LIMIT: usize = 65536;

pub fn pair() -> Result<(OwnedFd, OwnedFd)> {
    Ok(socketpair(AddressFamily::UNIX, SocketType::SEQPACKET, SocketFlags::CLOEXEC, None)?)
}

pub fn tell(fd: &OwnedFd, message: &[u8], wait: bool) -> Result<()> {
    ensure!(!message.is_empty() && message.len() <= LIMIT, "invalid message length");
    let flags = if wait { SendFlags::NOSIGNAL } else { SendFlags::NOSIGNAL | SendFlags::DONTWAIT };
    ensure!(send(fd, message, flags)? == message.len(), "short write");
    Ok(())
}

pub fn read(fd: &OwnedFd, wait: bool) -> Result<Zeroizing<Vec<u8>>> {
    let mut data = Zeroizing::new(vec![0; LIMIT]);
    let flags = if wait { RecvFlags::TRUNC } else { RecvFlags::TRUNC | RecvFlags::DONTWAIT };
    let (_, size) = recv(fd, &mut data[..], flags)?;
    ensure!((1..=LIMIT).contains(&size), "missing or oversized message");
    data.truncate(size);
    Ok(data)
}

#[derive(Debug, PartialEq)]
pub enum Message<'a> {
    Secret(&'a str),
    Question(&'a str),
    Info(&'a str),
    Error(&'a str),
    Delay(u32),
    Failed,
    Unavailable,
    Success,
}

impl<'a> Message<'a> {
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        Some(match bytes {
            b"yes" => Self::Success,
            b"no" => Self::Failed,
            b"absent" => Self::Unavailable,
            [b's', rest @ ..] => Self::Secret(std::str::from_utf8(rest).ok()?),
            [b'q', rest @ ..] => Self::Question(std::str::from_utf8(rest).ok()?),
            [b'i', rest @ ..] => Self::Info(std::str::from_utf8(rest).ok()?),
            [b'e', rest @ ..] => Self::Error(std::str::from_utf8(rest).ok()?),
            [b'd', rest @ ..] => Self::Delay(std::str::from_utf8(rest).ok()?.parse().ok()?),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_whole_message() {
        let (a, b) = pair().unwrap();
        for msg in ["q", "s🔐\nñ", "eyes", "yes"] { tell(&a, msg.as_bytes(), false).unwrap(); }
        assert!(tell(&a, &vec![0; LIMIT + 1], false).is_err());
        drop(a);
        for expected in [Message::Question(""), Message::Secret("🔐\nñ"), Message::Error("yes"), Message::Success] {
            assert_eq!(Message::parse(&read(&b, false).unwrap()), Some(expected));
        }
        assert!(read(&b, true).is_err());
        for broken in [b"".as_slice(), b"ye", b"yes\0", b"yesterday", b"d-1", b"s\xff"] {
            assert!(Message::parse(broken).is_none());
        }
    }
}
