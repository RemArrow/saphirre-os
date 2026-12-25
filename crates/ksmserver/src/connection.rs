// SPDX-FileCopyrightText: 1993, 1998 The Open Group
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT-open-group AND GPL-3.0-or-later

//! One program's connection, from its first byte. It has to show the secret from the user's file before anything else
//! happens, once for ICE and once for XSMP. Errors that programs can see are those of libICE and libSM.
use crate::wire::{Fatal, HEADER, ICE, Message, Property, Reader, Writer, XSMP, ice, wrong, xsmp};
use async_channel::Sender;

const COOKIE: &[u8] = b"MIT-MAGIC-COOKIE-1";
/// Both protocols have only ever had one version.
const VERSION: (u16, u16) = (1, 0);

pub mod save {
    pub const GLOBAL: u8 = 0;
    pub const LOCAL: u8 = 1;
    pub const BOTH: u8 = 2;
}

/// What a program may ask people while it saves.
pub mod talk {
    pub const NOTHING: u8 = 0;
    pub const ERRORS: u8 = 1;
    pub const ANYTHING: u8 = 2;
}

/// What a program wants, once everything about it is right.
#[derive(Debug, PartialEq)]
pub enum Said {
    /// Nothing that anyone else has to know.
    Nothing,
    /// It wants to belong to the session. `welcome` or `refuse` it.
    Hello,
    Register(Option<Vec<u8>>),
    /// To save something now: what, during a logout, how much it may ask, in a hurry, and whether all others should, too.
    SaveRequest { kind: u8, shutdown: bool, style: u8, fast: bool, global: bool },
    /// To save something after all others.
    SecondPhase,
    Saved,
    /// To ask people something.
    MayTalk,
    Talked { cancel: bool },
    Set(Vec<Property>),
    Delete(Vec<Vec<u8>>),
    Get,
    /// The connection is over.
    End,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    /// Nothing is known, not even how it writes numbers.
    New,
    Setup,
    /// The secret for the connection is still missing. Which of its versions we took.
    Secret(u8),
    Open,
    /// The secret for XSMP is missing. The number it wants to have for XSMP, and which version.
    SecondSecret(u8, u8),
    /// We know the secret, and `Said::Hello` is not answered yet.
    Waiting(u8, u8),
}

pub struct Connection {
    out: Sender<Vec<u8>>,
    secret: [u8; 16],
    stage: Stage,
    swap: bool,
    received: usize,
    /// Its number for XSMP, once that works.
    major: Option<u8>,
    registered: bool,
    saving: bool,
    style: u8,
    can_cancel: bool,
    talking: bool,
}

impl Connection {
    pub fn new(out: Sender<Vec<u8>>, secret: [u8; 16]) -> Self {
        let c = Self { out, secret, stage: Stage::New, swap: false, received: 0, major: None, registered: false, saving: false, style: talk::NOTHING, can_cancel: false, talking: false };
        c.send(Writer::new(ICE, ice::BYTE_ORDER, [u8::from(cfg!(target_endian = "big")), 0]));
        c
    }

    fn send(&self, message: Writer) {
        // If it is gone, somebody else notices.
        let _ = self.out.try_send(message.end());
    }

    fn simple(&self, major: u8, minor: u8) { self.send(Writer::new(major, minor, [0; 2])); }

    fn error(&self, major: u8, minor: u8, fatal: Fatal, class: u16, more: impl FnOnce(Writer) -> Writer) {
        // ERROR is 0 in both.
        self.send(more(Writer::new(major, ice::ERROR, class.to_ne_bytes()).bytes(&[minor, fatal as u8, 0, 0]).u32(self.received)));
    }

    fn bad_state(&self, major: u8, minor: u8) -> Said {
        self.error(major, minor, Fatal::No, wrong::STATE, |w| w);
        Said::Nothing
    }

    fn bad_value(&self, major: u8, minor: u8, at: usize, value: &[u8]) -> Said {
        self.error(major, minor, Fatal::No, wrong::VALUE, |w| w.u32(at).u32(value.len()).bytes(value));
        Said::Nothing
    }

    /// Before XSMP is there, that is the end.
    fn bad_length(&self, major: u8, minor: u8, fatal: Fatal) -> Said {
        self.error(major, minor, fatal, wrong::LENGTH, |w| w);
        if fatal == Fatal::Connection { Said::End } else { Said::Nothing }
    }

    pub fn take(&mut self, m: &Message) -> Said {
        self.received += 1;
        if self.stage == Stage::New {
            return match (m.major, m.minor) {
                (ICE, ice::BYTE_ORDER) if !m.body.is_empty() => self.bad_length(ICE, m.minor, Fatal::Connection),
                (ICE, ice::BYTE_ORDER) if m.small[0] > 1 => {
                    self.bad_value(ICE, m.minor, 2, &m.small[..1]);
                    Said::End
                }
                (ICE, ice::BYTE_ORDER) => {
                    self.swap = (m.small[0] == 1) != cfg!(target_endian = "big");
                    self.stage = Stage::Setup;
                    Said::Nothing
                }
                (ICE, minor) => {
                    self.error(ICE, minor, Fatal::Connection, wrong::STATE, |w| w);
                    Said::End
                }
                (major, minor) => {
                    self.error(ICE, minor, Fatal::Connection, wrong::MAJOR, |w| w.bytes(&[major]));
                    Said::End
                }
            };
        }
        match m.major {
            ICE => self.core(m),
            major if self.major == Some(major) => self.session(m),
            major => {
                self.error(ICE, m.minor, Fatal::No, wrong::MAJOR, |w| w.bytes(&[major]));
                Said::Nothing
            }
        }
    }

    fn core(&mut self, m: &Message) -> Said {
        let open = !matches!(self.stage, Stage::New | Stage::Setup | Stage::Secret(_));
        match (m.minor, self.stage) {
            (ice::CONNECTION_SETUP, Stage::Setup) => self.connection_setup(m),
            (ice::AUTH_REPLY, Stage::Secret(_) | Stage::SecondSecret(..)) => self.secret(m),
            (ice::PROTOCOL_SETUP, Stage::Open) => self.protocol_setup(m).unwrap_or_else(|| self.bad_length(ICE, m.minor, Fatal::Connection)),
            (ice::PING | ice::WANT_TO_CLOSE | ice::PING_REPLY | ice::NO_CLOSE, _) if !m.body.is_empty() => self.bad_length(ICE, m.minor, Fatal::Connection),
            (ice::PING, _) if open => {
                self.simple(ICE, ice::PING_REPLY);
                Said::Nothing
            }
            // It closes the connection without asking when it is done.
            (ice::WANT_TO_CLOSE, _) if open => {
                self.simple(ICE, ice::NO_CLOSE);
                Said::Nothing
            }
            (ice::ERROR, _) => {
                eprintln!("a program complains: message {}, error {}", m.body.first().unwrap_or(&0), u16::from_ne_bytes(m.small));
                Said::Nothing
            }
            (minor, _) if minor > ice::NO_CLOSE || minor == ice::BYTE_ORDER => {
                self.error(ICE, m.minor, Fatal::No, wrong::MINOR, |w| w);
                Said::Nothing
            }
            _ => self.bad_state(ICE, m.minor),
        }
    }

    fn connection_setup(&mut self, m: &Message) -> Said {
        let (versions, ways) = (m.small[0], m.small[1]);
        let mut r = Reader::new(&m.body, self.swap);
        let Some((must, version, way)) = (|| {
            let must = r.take(8)?[0];
            // Who made the program's library, and which one it is.
            r.string()?;
            r.string()?;
            let (way, version) = Self::choose(&mut r, ways, versions)?;
            Some((must, version, way))
        })() else {
            return self.bad_length(ICE, m.minor, Fatal::Connection);
        };
        if must > 1 {
            self.bad_value(ICE, m.minor, 8, &[must]);
            return Said::End;
        }
        let class = match (version, way) {
            (Some(version), Some(way)) => {
                self.send(Writer::new(ICE, ice::AUTH_REQUIRED, [way, 0]).bytes(&[0; 8]));
                self.stage = Stage::Secret(version);
                return Said::Nothing;
            }
            (None, _) => wrong::NO_VERSION,
            _ => wrong::NO_AUTHENTICATION,
        };
        self.error(ICE, m.minor, Fatal::Connection, class, |w| w);
        Said::End
    }

    /// Which of its ways to authenticate and of its versions we take.
    fn choose(r: &mut Reader, ways: u8, versions: u8) -> Option<(Option<u8>, Option<u8>)> {
        let ways: Vec<_> = (0..ways).map(|_| r.string()).collect::<Option<_>>()?;
        let versions: Vec<_> = (0..versions).map(|_| Some((r.u16()?, r.u16()?))).collect::<Option<_>>()?;
        let place = |at: Option<usize>| at.and_then(|n| u8::try_from(n).ok());
        (r.left() < HEADER).then(|| (place(ways.iter().position(|w| *w == COOKIE)), place(versions.iter().position(|v| *v == VERSION))))
    }

    fn protocol_setup(&mut self, m: &Message) -> Option<Said> {
        let ([major, must], mut r) = (m.small, Reader::new(&m.body, self.swap));
        let &[versions, ways, ..] = r.take(8)? else { return None };
        let name = r.string()?;
        r.string()?;
        r.string()?;
        let (way, version) = Self::choose(&mut r, ways, versions)?;
        if must > 1 {
            return Some(self.bad_value(ICE, m.minor, 4, &[must]));
        }
        let class = if self.major == Some(major) || major == ICE {
            self.error(ICE, m.minor, Fatal::Protocol, wrong::MAJOR_TWICE, |w| w.bytes(&[major]));
            return Some(Said::Nothing);
        } else if self.major.is_some() && name == b"XSMP" {
            self.error(ICE, m.minor, Fatal::Protocol, wrong::PROTOCOL_TWICE, |w| w.string(name));
            return Some(Said::Nothing);
        } else if name != b"XSMP" {
            self.error(ICE, m.minor, Fatal::Protocol, wrong::UNKNOWN_PROTOCOL, |w| w.string(name));
            return Some(Said::Nothing);
        } else {
            match (version, way) {
                (Some(version), Some(way)) => {
                    self.send(Writer::new(ICE, ice::AUTH_REQUIRED, [way, 0]).bytes(&[0; 8]));
                    self.stage = Stage::SecondSecret(major, version);
                    return Some(Said::Nothing);
                }
                (None, _) => wrong::NO_VERSION,
                _ => wrong::NO_AUTHENTICATION,
            }
        };
        self.error(ICE, m.minor, Fatal::Protocol, class, |w| w);
        Some(Said::Nothing)
    }

    fn secret(&mut self, m: &Message) -> Said {
        let mut r = Reader::new(&m.body, self.swap);
        let shown = (|| {
            let length = r.u16()? as usize;
            r.take(6)?;
            let shown = r.take(length)?;
            (r.left() < HEADER).then_some(shown)
        })();
        let first = matches!(self.stage, Stage::Secret(_));
        let Some(shown) = shown else {
            return self.bad_length(ICE, m.minor, if first { Fatal::Connection } else { Fatal::Protocol });
        };
        // Always looks at all of it, so that the time tells nothing.
        let right = shown.len() == self.secret.len() && shown.iter().zip(&self.secret).fold(0, |all, (a, b)| all | (a ^ b)) == 0;
        if !right {
            self.error(ICE, m.minor, Fatal::Protocol, wrong::REJECTED, |w| w.string(b"MIT-MAGIC-COOKIE-1 authentication rejected"));
        }
        match self.stage {
            Stage::Secret(version) if right => {
                self.send(Writer::new(ICE, ice::CONNECTION_REPLY, [version, 0]).string(b"MIT").string(b"1.0"));
                self.stage = Stage::Open;
                Said::Nothing
            }
            Stage::SecondSecret(major, version) if right => {
                self.stage = Stage::Waiting(major, version);
                Said::Hello
            }
            Stage::Secret(_) => Said::End,
            _ => {
                self.stage = Stage::Open;
                Said::Nothing
            }
        }
    }

    pub fn welcome(&mut self) {
        if let Stage::Waiting(major, version) = self.stage {
            self.send(Writer::new(ICE, ice::PROTOCOL_REPLY, [version, XSMP]).string(b"KDE").string(b"1.0"));
            (self.major, self.stage) = (Some(major), Stage::Open);
        }
    }

    pub fn refuse(&mut self, why: &str) {
        self.error(ICE, ice::PROTOCOL_SETUP, Fatal::Protocol, wrong::SETUP_FAILED, |w| w.string(why.as_bytes()));
        self.stage = Stage::Open;
    }

    fn session(&mut self, m: &Message) -> Said {
        if !self.registered && !matches!(m.minor, xsmp::REGISTER_CLIENT | xsmp::ERROR) {
            self.error(XSMP, m.minor, Fatal::Protocol, wrong::STATE, |w| w);
            return Said::Nothing;
        }
        // How long a message has to be.
        let lengths = match m.minor {
            xsmp::INTERACT_REQUEST | xsmp::INTERACT_DONE | xsmp::SAVE_YOURSELF_DONE | xsmp::SAVE_YOURSELF_PHASE_2_REQUEST | xsmp::GET_PROPERTIES => 0..=0,
            xsmp::SAVE_YOURSELF_REQUEST => 8..=8,
            xsmp::ERROR | xsmp::CLOSE_CONNECTION | xsmp::DELETE_PROPERTIES => 8..=usize::MAX,
            _ => 0..=usize::MAX,
        };
        let expected = match m.minor {
            xsmp::INTERACT_REQUEST => self.saving && self.style != talk::NOTHING,
            xsmp::INTERACT_DONE => self.talking,
            xsmp::SAVE_YOURSELF_PHASE_2_REQUEST | xsmp::SAVE_YOURSELF_DONE => self.saving,
            _ => true,
        };
        if !expected {
            return self.bad_state(XSMP, m.minor);
        } else if !lengths.contains(&m.body.len()) {
            return self.bad_length(XSMP, m.minor, Fatal::Protocol);
        }
        let mut r = Reader::new(&m.body, self.swap);
        let flag = m.small[0];
        match m.minor {
            xsmp::ERROR => {
                eprintln!("a program complains about the session: message {}, error {}", m.body.first().unwrap_or(&0), u16::from_ne_bytes(m.small));
                Said::Nothing
            }
            xsmp::REGISTER_CLIENT => match r.array() {
                Some(id) => Said::Register((!id.is_empty()).then_some(id)),
                None => self.bad_length(ICE, m.minor, Fatal::Protocol),
            },
            xsmp::INTERACT_REQUEST if flag > 1 => self.bad_value(XSMP, m.minor, 2, &[flag]),
            // 1 is about something normal, 0 about an error.
            xsmp::INTERACT_REQUEST if flag == 1 && self.style != talk::ANYTHING => self.bad_state(XSMP, m.minor),
            xsmp::INTERACT_REQUEST => Said::MayTalk,
            xsmp::INTERACT_DONE if flag > 1 => self.bad_value(XSMP, m.minor, 2, &[flag]),
            xsmp::INTERACT_DONE if flag == 1 && !self.can_cancel => self.bad_state(XSMP, m.minor),
            xsmp::INTERACT_DONE => {
                self.talking = false;
                Said::Talked { cancel: flag == 1 }
            }
            xsmp::SAVE_YOURSELF_REQUEST => {
                let limits = [save::BOTH, 1, talk::ANYTHING, 1, 1];
                if let Some(n) = (0..limits.len()).find(|n| m.body[*n] > limits[*n]) {
                    return self.bad_value(XSMP, m.minor, HEADER + n, &m.body[n..=n]);
                }
                Said::SaveRequest { kind: m.body[0], shutdown: m.body[1] == 1, style: m.body[2], fast: m.body[3] == 1, global: m.body[4] == 1 }
            }
            xsmp::SAVE_YOURSELF_PHASE_2_REQUEST => Said::SecondPhase,
            xsmp::SAVE_YOURSELF_DONE if flag > 1 => self.bad_value(XSMP, m.minor, 2, &[flag]),
            xsmp::SAVE_YOURSELF_DONE => {
                (self.saving, self.style) = (false, talk::NOTHING);
                Said::Saved
            }
            xsmp::CLOSE_CONNECTION if r.arrays().is_some() => Said::End,
            xsmp::SET_PROPERTIES => r.properties().map_or_else(|| self.bad_length(ICE, m.minor, Fatal::Protocol), Said::Set),
            xsmp::DELETE_PROPERTIES => r.arrays().map_or_else(|| self.bad_length(ICE, m.minor, Fatal::Protocol), Said::Delete),
            xsmp::GET_PROPERTIES => Said::Get,
            xsmp::CLOSE_CONNECTION => self.bad_length(ICE, m.minor, Fatal::Protocol),
            minor => {
                self.error(XSMP, minor, Fatal::No, wrong::MINOR, |w| w);
                Said::Nothing
            }
        }
    }

    pub fn registered(&mut self, id: &[u8]) {
        self.send(Writer::new(XSMP, xsmp::REGISTER_CLIENT_REPLY, [0; 2]).array(id));
        self.registered = true;
    }

    pub fn save(&mut self, kind: u8, shutdown: bool, style: u8, fast: bool) {
        self.send(Writer::new(XSMP, xsmp::SAVE_YOURSELF, [0; 2]).bytes(&[kind, shutdown.into(), style, fast.into()]));
        (self.saving, self.style, self.can_cancel) = (true, style, shutdown && style != talk::NOTHING);
    }

    pub fn save_second_phase(&self) { self.simple(XSMP, xsmp::SAVE_YOURSELF_PHASE_2); }

    /// It is the only one that may ask people something now.
    pub fn talk(&mut self) {
        self.simple(XSMP, xsmp::INTERACT);
        self.talking = true;
    }

    pub fn save_complete(&self) { self.simple(XSMP, xsmp::SAVE_COMPLETE); }

    pub fn end(&self) { self.simple(XSMP, xsmp::DIE); }

    pub fn cancelled(&mut self) {
        self.simple(XSMP, xsmp::SHUTDOWN_CANCELLED);
        self.can_cancel = false;
    }

    pub fn properties(&self, all: &[Property]) { self.send(Writer::new(XSMP, xsmp::PROPERTIES_REPLY, [0; 2]).properties(all)); }
}
