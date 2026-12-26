// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the parts of a login say to each other: we and our helper, and we and the login screen, in KDE's format.
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// Somebody has typed a password.
    Password,
    /// The settings say who logs in.
    Automatic,
    /// The login screen itself
    Screen,
}

/// What the helper has to do. It gets this once.
#[derive(Serialize, Deserialize)]
pub struct Order {
    pub kind: Kind,
    pub user: String,
    pub password: Zeroizing<String>,
    /// Nothing if only the password is of interest, because this user has a session already.
    pub command: Option<String>,
    pub variables: BTreeMap<String, String>,
    pub namespaces: Vec<String>,
    /// Where the errors of the session go, seen from the user's folder
    pub log: String,
}

/// How far the helper is. When it ends, the session is over.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum News {
    /// For whoever logs in
    Says(String),
    /// The password is right.
    Known,
    Refused,
    Open,
}

/// What the login screen wants
#[derive(Debug, PartialEq)]
pub enum Wish {
    Hello,
    Login { user: String, password: Zeroizing<String>, is_x11: bool, session: String },
}

impl Wish {
    pub fn bytes(&self) -> Zeroizing<Vec<u8>> {
        // Growing would leave a copy of the password behind.
        let mut all = Zeroizing::new(Vec::with_capacity(MOST));
        match self {
            Self::Hello => all.extend(0u32.to_be_bytes()),
            Self::Login { user, password, is_x11, session } => {
                all.extend(1u32.to_be_bytes());
                add_text(&mut all, user);
                add_text(&mut all, password);
                all.extend(u32::from(!is_x11).to_be_bytes());
                add_text(&mut all, session);
            }
        }
        all
    }
}

fn add_text(to: &mut Vec<u8>, text: &str) {
    to.extend((text.encode_utf16().count() as u32 * 2).to_be_bytes());
    text.encode_utf16().for_each(|l| to.extend(l.to_be_bytes()));
}

/// Nobody types more than this.
const MOST: usize = 1 << 16;
const NOTHING: u32 = u32::MAX;

/// Bytes from the login screen. They may come in pieces.
#[derive(Default)]
pub struct Incoming(Zeroizing<Vec<u8>>);

/// Reads one wish. Nothing if some of it is missing.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn number(&mut self) -> Option<u32> {
        let (number, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u32::from_be_bytes(*number))
    }

    fn text(&mut self) -> Option<String> {
        let count = self.number()?;
        let (text, rest) = self.0.split_at_checked(if count == NOTHING { 0 } else { count as usize })?;
        self.0 = rest;
        let letters: Zeroizing<Vec<u16>> = Zeroizing::new(text.as_chunks().0.iter().map(|l| u16::from_be_bytes(*l)).collect());
        Some(String::from_utf16_lossy(&letters))
    }

    fn login(&mut self) -> Option<Wish> {
        Some(Wish::Login { user: self.text()?, password: self.text()?.into(), is_x11: self.number()? == 0, session: self.text()? })
    }
}

impl Incoming {
    pub fn add(&mut self, bytes: &[u8]) -> Result<()> {
        if self.0.len() + bytes.len() > MOST {
            bail!("the login screen says too much");
        }
        // Growing would leave a copy of the password behind.
        let room = MOST - self.0.len();
        self.0.reserve_exact(room);
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    pub fn wish(&mut self) -> Result<Option<Wish>> {
        let mut reader = Reader(&self.0);
        let wish = match reader.number() {
            None => None,
            Some(0) => Some(Wish::Hello),
            Some(1) => reader.login(),
            Some(other) => bail!("the login screen says something unknown: {other}"),
        };
        if wish.is_some() {
            let rest = reader.0.len();
            let done = self.0.len() - rest;
            self.0.copy_within(done.., 0);
            self.0[rest..].fill(0);
            self.0.truncate(rest);
        }
        Ok(wish)
    }
}

/// What it hears from us
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer<T = String> {
    Welcome,
    Refused,
    Says(T),
}

impl Answer<&str> {
    pub fn bytes(self) -> Vec<u8> {
        let mut all = Vec::new();
        match self {
            Self::Welcome => all.extend(0u32.to_be_bytes()),
            Self::Refused => all.extend(1u32.to_be_bytes()),
            Self::Says(text) => {
                all.extend(2u32.to_be_bytes());
                add_text(&mut all, text);
            }
        }
        all
    }
}

impl Answer {
    /// Waits for the next one.
    pub fn read(from: &mut impl Read) -> Result<Self> {
        let mut number = || -> Result<u32> {
            let mut bytes = [0; 4];
            from.read_exact(&mut bytes)?;
            Ok(u32::from_be_bytes(bytes))
        };
        Ok(match number()? {
            0 => Self::Welcome,
            1 => Self::Refused,
            2 => {
                let count = number()? as usize;
                if count > MOST {
                    bail!("a text that is much too long");
                }
                let mut bytes = [&(count as u32).to_be_bytes()[..], &vec![0; count]].concat();
                from.read_exact(&mut bytes[4..])?;
                Self::Says(Reader(&bytes).text().unwrap_or_default())
            }
            other => bail!("an unknown answer: {other}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Vec<u8> { Answer::Says(text).bytes()[4..].to_vec() }

    #[test]
    fn pieces() {
        let login = [&1u32.to_be_bytes()[..], &text("anna"), &text("pä🔑"), &1u32.to_be_bytes(), &text("plasma.desktop")].concat();
        let all = [&0u32.to_be_bytes()[..], &login, &login].concat();
        for size in 1..all.len() {
            let mut incoming = Incoming::default();
            let mut wishes = Vec::new();
            for piece in all.chunks(size) {
                incoming.add(piece).unwrap();
                while let Some(wish) = incoming.wish().unwrap() {
                    wishes.push(wish);
                }
            }
            let wish = || Wish::Login { user: "anna".into(), password: "pä🔑".to_owned().into(), is_x11: false, session: "plasma.desktop".into() };
            assert_eq!(wishes, [Wish::Hello, wish(), wish()]);
            assert!(incoming.0.is_empty());
        }
    }

    #[test]
    fn both_sides() {
        let wish = |is_x11| Wish::Login { user: "anna".into(), password: "pä🔑".to_owned().into(), is_x11, session: "plasma.desktop".into() };
        let mut incoming = Incoming::default();
        for wish in [Wish::Hello, wish(true), wish(false)] {
            incoming.add(&wish.bytes()).unwrap();
            assert_eq!(incoming.wish().unwrap(), Some(wish));
        }
        let all = [Answer::Refused, Answer::Says("Zu viele Versuche…"), Answer::Says(""), Answer::Welcome].map(Answer::<&str>::bytes).concat();
        let mut from = &*all;
        let heard: Vec<_> = std::iter::from_fn(|| Answer::read(&mut from).ok()).collect();
        assert_eq!(heard, [Answer::Refused, Answer::Says("Zu viele Versuche…".into()), Answer::Says(String::new()), Answer::Welcome]);
        assert!(Answer::read(&mut &[0, 0, 0, 2, 0xff, 0xff, 0xff, 0xf0][..]).is_err());
    }

    #[test]
    fn nonsense() {
        let mut incoming = Incoming::default();
        incoming.add(&7u32.to_be_bytes()).unwrap();
        assert!(incoming.wish().is_err());
        let mut incoming = Incoming::default();
        // A text without an end
        incoming.add(&[0, 0, 0, 1, 0xff, 0xff, 0xff, 0xf0]).unwrap();
        assert_eq!(incoming.wish().unwrap(), None);
        assert!(incoming.add(&vec![0; MOST]).is_err());
        // Qt has texts that are nothing.
        let mut incoming = Incoming::default();
        incoming.add(&[&1u32.to_be_bytes()[..], &[0xff; 8], &0u32.to_be_bytes(), &[0xff; 4]].concat()).unwrap();
        assert_eq!(incoming.wish().unwrap(), Some(Wish::Login { user: String::new(), password: String::new().into(), is_x11: true, session: String::new() }));
    }
}
