// SPDX-FileCopyrightText: 1993, 1998 The Open Group
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT-open-group AND GPL-3.0-or-later

//! Messages of the X11 session protocol: ICE underneath, XSMP on top. Everything is in units of eight bytes, and each side
//! writes numbers its own way.

/// First byte of messages that belong to ICE itself.
pub const ICE: u8 = 0;
/// What we call XSMP in our messages. Others may choose another number.
pub const XSMP: u8 = 1;

pub mod ice {
    pub const ERROR: u8 = 0;
    pub const BYTE_ORDER: u8 = 1;
    pub const CONNECTION_SETUP: u8 = 2;
    pub const AUTH_REQUIRED: u8 = 3;
    pub const AUTH_REPLY: u8 = 4;
    pub const AUTH_NEXT_PHASE: u8 = 5;
    pub const CONNECTION_REPLY: u8 = 6;
    pub const PROTOCOL_SETUP: u8 = 7;
    pub const PROTOCOL_REPLY: u8 = 8;
    pub const PING: u8 = 9;
    pub const PING_REPLY: u8 = 10;
    pub const WANT_TO_CLOSE: u8 = 11;
    pub const NO_CLOSE: u8 = 12;
}

pub mod xsmp {
    pub const ERROR: u8 = 0;
    pub const REGISTER_CLIENT: u8 = 1;
    pub const REGISTER_CLIENT_REPLY: u8 = 2;
    pub const SAVE_YOURSELF: u8 = 3;
    pub const SAVE_YOURSELF_REQUEST: u8 = 4;
    pub const INTERACT_REQUEST: u8 = 5;
    pub const INTERACT: u8 = 6;
    pub const INTERACT_DONE: u8 = 7;
    pub const SAVE_YOURSELF_DONE: u8 = 8;
    pub const DIE: u8 = 9;
    pub const SHUTDOWN_CANCELLED: u8 = 10;
    pub const CLOSE_CONNECTION: u8 = 11;
    pub const SET_PROPERTIES: u8 = 12;
    pub const DELETE_PROPERTIES: u8 = 13;
    pub const GET_PROPERTIES: u8 = 14;
    pub const PROPERTIES_REPLY: u8 = 15;
    pub const SAVE_YOURSELF_PHASE_2_REQUEST: u8 = 16;
    pub const SAVE_YOURSELF_PHASE_2: u8 = 17;
    pub const SAVE_COMPLETE: u8 = 18;
}

/// What was wrong with a message.
pub mod wrong {
    pub const MINOR: u16 = 0x8000;
    pub const STATE: u16 = 0x8001;
    pub const LENGTH: u16 = 0x8002;
    pub const VALUE: u16 = 0x8003;
    pub const MAJOR: u16 = 0;
    pub const NO_AUTHENTICATION: u16 = 1;
    pub const NO_VERSION: u16 = 2;
    pub const SETUP_FAILED: u16 = 3;
    pub const REJECTED: u16 = 4;
    pub const PROTOCOL_TWICE: u16 = 6;
    pub const MAJOR_TWICE: u16 = 7;
    pub const UNKNOWN_PROTOCOL: u16 = 8;
}

/// How bad an error is.
#[derive(Clone, Copy, PartialEq)]
pub enum Fatal {
    No = 0,
    Protocol = 1,
    Connection = 2,
}

pub const HEADER: usize = 8;

/// A message as it came.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub major: u8,
    pub minor: u8,
    /// Two bytes that mean something else in each message.
    pub small: [u8; 2],
    pub body: Vec<u8>,
}

/// The length of what follows the header.
pub fn body_length(header: [u8; HEADER], swap: bool) -> usize {
    let length = u32::from_ne_bytes([header[4], header[5], header[6], header[7]]);
    (if swap { length.swap_bytes() } else { length }) as usize * 8
}

#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub name: Vec<u8>,
    pub kind: Vec<u8>,
    pub values: Vec<Vec<u8>>,
}

/// Puts a message together. Lengths and padding come by themselves.
pub struct Writer {
    out: Vec<u8>,
    swap: bool,
}

impl Writer {
    pub fn new(major: u8, minor: u8, small: [u8; 2]) -> Self { Self { out: vec![major, minor, small[0], small[1], 0, 0, 0, 0], swap: false } }

    /// Like a computer that writes numbers the other way round.
    pub fn other_order(self, swap: bool) -> Self { Self { swap, ..self } }

    pub fn bytes(mut self, bytes: &[u8]) -> Self {
        self.out.extend_from_slice(bytes);
        self
    }

    pub fn u16(self, n: u16) -> Self {
        let n = if self.swap { n.swap_bytes() } else { n };
        self.bytes(&n.to_ne_bytes())
    }

    pub fn u32(self, n: usize) -> Self {
        let n = if self.swap { (n as u32).swap_bytes() } else { n as u32 };
        self.bytes(&n.to_ne_bytes())
    }

    fn pad(mut self, to: usize) -> Self {
        self.out.resize(self.out.len().next_multiple_of(to), 0);
        self
    }

    /// ICE's texts.
    pub fn string(self, text: &[u8]) -> Self { self.u16(text.len() as u16).bytes(text).pad_from(text.len() + 2, 4) }

    /// XSMP's texts.
    pub fn array(self, text: &[u8]) -> Self { self.u32(text.len()).bytes(text).pad(8) }

    fn pad_from(self, length: usize, to: usize) -> Self {
        let more = length.next_multiple_of(to) - length;
        self.bytes(&[0; 8][..more])
    }

    pub fn arrays(self, all: &[Vec<u8>]) -> Self { all.iter().fold(self.u32(all.len()).u32(0), |w, a| w.array(a)) }

    pub fn properties(self, all: &[Property]) -> Self { all.iter().fold(self.u32(all.len()).u32(0), |w, p| w.array(&p.name).array(&p.kind).arrays(&p.values)) }

    pub fn end(self) -> Vec<u8> {
        let swap = self.swap;
        let mut out = self.pad(8).out;
        let length = ((out.len() - HEADER) / 8) as u32;
        let length = if swap { length.swap_bytes() } else { length };
        out[4..8].copy_from_slice(&length.to_ne_bytes());
        out
    }
}

/// Takes a body apart. Nothing comes out where it is too short.
pub struct Reader<'a> {
    rest: &'a [u8],
    swap: bool,
}

impl<'a> Reader<'a> {
    pub fn new(body: &'a [u8], swap: bool) -> Self { Self { rest: body, swap } }

    pub fn left(&self) -> usize { self.rest.len() }

    pub fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.rest.split_at_checked(length)?;
        self.rest = rest;
        Some(taken)
    }

    pub fn u16(&mut self) -> Option<u16> {
        let n = u16::from_ne_bytes(self.take(2)?.try_into().ok()?);
        Some(if self.swap { n.swap_bytes() } else { n })
    }

    pub fn u32(&mut self) -> Option<usize> {
        let n = u32::from_ne_bytes(self.take(4)?.try_into().ok()?);
        Some(if self.swap { n.swap_bytes() } else { n } as usize)
    }

    pub fn string(&mut self) -> Option<&'a [u8]> {
        let length = self.u16()? as usize;
        let text = self.take(length)?;
        self.take((length + 2).next_multiple_of(4) - length - 2)?;
        Some(text)
    }

    pub fn array(&mut self) -> Option<Vec<u8>> {
        let length = self.u32()?;
        let text = self.take(length)?.to_vec();
        self.take((length + 4).next_multiple_of(8) - length - 4)?;
        Some(text)
    }

    pub fn arrays(&mut self) -> Option<Vec<Vec<u8>>> {
        let count = self.u32()?;
        self.take(4)?;
        // One at a time, so that a wrong number doesn't take all the memory.
        (0..count).map(|_| self.array()).collect()
    }

    pub fn properties(&mut self) -> Option<Vec<Property>> {
        let count = self.u32()?;
        self.take(4)?;
        (0..count).map(|_| Some(Property { name: self.array()?, kind: self.array()?, values: self.arrays()? })).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let all = vec![
            Property { name: b"Program".to_vec(), kind: b"ARRAY8".to_vec(), values: vec![b"/usr/bin/kate".to_vec()] },
            Property { name: b"RestartCommand".to_vec(), kind: b"LISTofARRAY8".to_vec(), values: vec![b"kate".to_vec(), Vec::new(), b"-session".to_vec()] },
            Property { name: b"RestartStyleHint".to_vec(), kind: b"CARD8".to_vec(), values: vec![vec![3]] },
        ];
        let message = Writer::new(XSMP, xsmp::SET_PROPERTIES, [0; 2]).properties(&all).end();
        assert_eq!(body_length(message[..8].try_into().unwrap(), false), message.len() - 8);
        assert_eq!(Reader::new(&message[8..], false).properties().as_ref(), Some(&all));
        // Every cut is noticed.
        for end in 8..message.len() {
            assert_eq!(Reader::new(&message[8..end], false).properties(), None, "{end}");
        }
    }

    #[test]
    fn texts() {
        for length in 0..20 {
            let text = vec![b'x'; length];
            let message = Writer::new(ICE, ice::CONNECTION_REPLY, [0; 2]).string(&text).string(b"1.0").end();
            let mut r = Reader::new(&message[8..], false);
            assert_eq!((r.string(), r.string()), (Some(&*text), Some(&b"1.0"[..])));
            assert!(r.left() < 8);
        }
    }

    #[test]
    fn other_byte_order() {
        let mut r = Reader::new(&[1, 2, 1, 2, 3, 4], true);
        assert_eq!((r.u16(), r.u32()), (Some(u16::from_ne_bytes([2, 1])), Some(u32::from_ne_bytes([4, 3, 2, 1]) as usize)));
        assert_eq!(body_length([0, 0, 0, 0, 0, 0, 0, 2], cfg!(target_endian = "little")), 16);
    }
}
