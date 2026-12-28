// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bytes that Qt makes of a `QVariantMap`. KDE's programs send these to helpers with root's rights, and expect them
//! back. Only simple values are read: nobody may send us anything to unpack that we don't need. And what Qt reads in bytes
//! that aren't text.
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Yes(bool),
    Number(i32),
    Whole(u32),
    Text(String),
    List(Vec<String>),
}

pub type Map = BTreeMap<String, Value>;

const NOTHING: u32 = u32::MAX;
const YES: u32 = 1;
const NUMBER: u32 = 2;
const WHOLE: u32 = 3;
const TEXT: u32 = 10;
const LIST: u32 = 11;
const BYTES: u32 = 12;

/// For whoever has other values in there
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (now, later) = self.0.split_at_checked(count)?;
        self.0 = later;
        Some(now)
    }

    pub fn number(&mut self) -> Option<u32> { Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?)) }

    pub fn bytes(&mut self) -> Option<&'a [u8]> {
        let count = self.number()?;
        self.take(if count == NOTHING { 0 } else { count.try_into().ok()? })
    }

    pub fn text(&mut self) -> Option<String> {
        let (letters, rest) = self.bytes()?.as_chunks::<2>();
        let letters: Vec<u16> = letters.iter().map(|l| u16::from_be_bytes(*l)).collect();
        // Programs cut texts wherever they like, also in the middle of a letter.
        rest.is_empty().then(|| String::from_utf16_lossy(&letters))
    }

    fn value(&mut self) -> Option<Value> {
        let kind = self.number()?;
        // Whether it is null. The value follows anyway.
        self.take(1)?;
        Some(match kind {
            YES => Value::Yes(self.take(1)? != [0]),
            NUMBER => Value::Number(self.number()?.cast_signed()),
            WHOLE => Value::Whole(self.number()?),
            TEXT => Value::Text(self.text()?),
            BYTES => Value::Text(str::from_utf8(self.bytes()?).ok()?.into()),
            LIST => Value::List((0..self.number()?).map(|_| self.text()).collect::<Option<_>>()?),
            _ => return None,
        })
    }

    fn map(&mut self) -> Option<Map> {
        let count = self.number()?;
        (0..count).map(|_| Some((self.text()?, self.value()?))).collect()
    }
}

/// Nothing if anything about it is odd.
pub fn read(bytes: &[u8]) -> Option<Map> {
    let mut from = Reader(bytes);
    let map = from.map()?;
    from.0.is_empty().then_some(map)
}

/// What a helper with root's rights says: values, or why there are none.
pub fn read_answer(bytes: &[u8]) -> Option<Result<Map, String>> {
    let mut from = Reader(bytes);
    let map = from.map()?;
    let (error, _, why) = (from.number()?.cast_signed(), from.number()?, from.text()?);
    Some(if error == 0 { Ok(map) } else { Err(format!("{why} ({error})")) })
}

pub fn write_text(to: &mut Vec<u8>, text: Option<&str>) {
    let Some(text) = text else { return to.extend(NOTHING.to_be_bytes()) };
    let letters: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    to.extend((letters.len() as u32).to_be_bytes());
    to.extend(letters);
}

pub fn write(to: &mut Vec<u8>, map: &Map) {
    to.extend((map.len() as u32).to_be_bytes());
    for (name, value) in map {
        write_text(to, Some(name));
        let kind = match value {
            Value::Yes(_) => YES,
            Value::Number(_) => NUMBER,
            Value::Whole(_) => WHOLE,
            Value::Text(_) => TEXT,
            Value::List(_) => LIST,
        };
        to.extend(kind.to_be_bytes());
        to.push(0);
        match value {
            Value::Yes(yes) => to.push(u8::from(*yes)),
            Value::Number(number) => to.extend(number.to_be_bytes()),
            Value::Whole(number) => to.extend(number.to_be_bytes()),
            Value::Text(text) => write_text(to, Some(text)),
            Value::List(list) => {
                to.extend((list.len() as u32).to_be_bytes());
                list.iter().for_each(|text| write_text(to, Some(text)));
            }
        }
    }
}

/// Qt puts one sign in place of every byte that makes no sense. Rust often has a single one for several.
pub fn text(bytes: &[u8]) -> String {
    let mut rest = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut out = String::new();
    while let Err(e) = str::from_utf8(rest) {
        let (good, bad) = rest.split_at(e.valid_up_to());
        out += str::from_utf8(good).unwrap_or_default();
        out.push(char::REPLACEMENT_CHARACTER);
        rest = &bad[1..];
    }
    out + str::from_utf8(rest).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_bytes() {
        for (bytes, expected) in [(b"\xef\xbb\xbfGr\xc3\xbcn" as &[u8], "Grün"), (b"a\xe2\x82b\xff", "a\u{fffd}\u{fffd}b\u{fffd}"), (b"\xe2\x82", "\u{fffd}\u{fffd}"), (b"", "")] {
            assert_eq!(text(bytes), expected);
        }
    }

    #[test]
    fn there_and_back() {
        let map = Map::from([("a".into(), Value::Number(-7)), ("b".into(), Value::Whole(u32::MAX)), ("ü".into(), Value::Text("grün 🔋".into())), ("y".into(), Value::List(vec!["ä".into(), String::new()])), ("z".into(), Value::Yes(true))]);
        let mut bytes = Vec::new();
        write(&mut bytes, &map);
        assert_eq!(read(&bytes), Some(map));
        // Never more or less than it says.
        for end in 0..bytes.len() {
            assert_eq!(read(&bytes[..end]), None);
        }
        bytes.push(0);
        assert_eq!(read(&bytes), None);
    }

    #[test]
    fn as_qt_writes_it() {
        let bytes = b"\0\0\0\x01\0\0\0\x02\0a\0\0\0\x02\0\0\0\x01\0";
        assert_eq!(read(bytes), Some(Map::from([("a".into(), Value::Number(256))])));
        assert_eq!(read(b"\0\0\0\0"), Some(Map::new()));
        // A picture, and a number of values that can't be.
        assert_eq!(read(b"\0\0\0\x01\0\0\0\x02\0a\0\0\x10\x06\0"), None);
        assert_eq!(read(b"\0\0\0\x01\0\0\0\x02\0a\0\0\0\x0a\0\0\0\0\x04\xd8\x3d\0a"), Some(Map::from([("a".into(), Value::Text("\u{fffd}a".into()))])));
        assert_eq!(read(b"\xff\xff\xff\xfe"), None);
        // And a list of more texts than there is memory.
        assert_eq!(read(b"\0\0\0\x01\0\0\0\x02\0a\0\0\0\x0b\0\xff\xff\xff\xfe\0\0\0\0"), None);
    }
}
