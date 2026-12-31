// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What programs say about a notification or a job besides its texts. Each hint has a name, and a value of any kind. Only
//! kinds that somebody uses are read, and a picture stays what it is in the message, instead of a list of numbers.
use crate::limits;
use serde::de::{Error, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use zbus::zvariant::{SerializeValue, Signature, Type};

pub type Hints = BTreeMap<String, Hint>;

/// Bytes in one piece
#[derive(Clone, PartialEq, Type)]
#[zvariant(signature = "ay")]
pub struct Bytes(pub Vec<u8>);

/// Width, height, bytes in a line, whether one can see through it, bits of a color, colors of a dot, and all dots
pub type Picture = (i32, i32, i32, bool, i32, i32, Bytes);

#[derive(Clone, Debug, PartialEq)]
pub enum Hint {
    Yes(bool),
    Byte(u8),
    Short(i16),
    Positive(u16),
    Number(i32),
    Count(u32),
    Long(i64),
    Large(u64),
    Real(f64),
    Text(String),
    Texts(Vec<String>),
    Picture(Box<Picture>),
    /// Something that nobody can read, or a picture that nobody should. It isn't handed on.
    Other,
}

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { write!(f, "{} bytes", self.0.len()) }
}

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> { to.serialize_bytes(&self.0) }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct All;
        impl Visitor<'_> for All {
            type Value = Bytes;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("bytes") }
            // Too many come out as none. They don't have to be copied for that.
            fn visit_bytes<E>(self, all: &[u8]) -> Result<Bytes, E> { Ok(Bytes(if all.len() > limits::PICTURE { Vec::new() } else { all.into() })) }
        }
        from.deserialize_bytes(All)
    }
}

/// Whether KDE's shows it, and whether all of it is there. KDE's shows what was in the memory where something is missing.
fn is_whole((width, height, line, _, bits, colors, dots): &Picture) -> bool {
    let sizes = (1..limits::SIDE).contains(width) && (1..limits::SIDE).contains(height) && *line > 0 && *bits == 8 && matches!(colors, 3 | 4);
    // All these numbers are small, except the one for a line.
    sizes && i64::from(*line) * i64::from(height - 1) + i64::from(width * colors) <= dots.0.len() as i64
}

impl<'de> Deserialize<'de> for Hint {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Any;
        impl<'de> Visitor<'de> for Any {
            type Value = Hint;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("a value") }

            fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> Result<Hint, A::Error> {
                fn next<'de, T: Deserialize<'de>, A: SeqAccess<'de>>(from: &mut A) -> Result<T, A::Error> { from.next_element()?.ok_or_else(|| A::Error::custom("nothing")) }
                let text = |text: &str| cut(text);
                let kind: Signature = next(&mut from)?;
                Ok(match &*kind.to_string() {
                    "b" => Hint::Yes(next(&mut from)?),
                    "y" => Hint::Byte(next(&mut from)?),
                    "n" => Hint::Short(next(&mut from)?),
                    "q" => Hint::Positive(next(&mut from)?),
                    "i" => Hint::Number(next(&mut from)?),
                    "u" => Hint::Count(next(&mut from)?),
                    "x" => Hint::Long(next(&mut from)?),
                    "t" => Hint::Large(next(&mut from)?),
                    "d" => Hint::Real(next(&mut from)?),
                    "s" => Hint::Text(text(next(&mut from)?)),
                    "as" => Hint::Texts(next::<Vec<&str>, _>(&mut from)?.into_iter().take(limits::LIST).map(text).collect()),
                    "(iiibiiay)" => Some(next::<Picture, _>(&mut from)?).filter(is_whole).map_or(Hint::Other, |p| Hint::Picture(Box::new(p))),
                    _ => {
                        next::<IgnoredAny, _>(&mut from)?;
                        Hint::Other
                    }
                })
            }
        }
        from.deserialize_any(Any)
    }
}

fn cut(text: &str) -> String { limits::cut(text, limits::TITLE).into() }

impl Type for Hint {
    const SIGNATURE: &'static Signature = &Signature::Variant;
}

impl Serialize for Hint {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Yes(v) => SerializeValue(v).serialize(to),
            Self::Byte(v) => SerializeValue(v).serialize(to),
            Self::Short(v) => SerializeValue(v).serialize(to),
            Self::Positive(v) => SerializeValue(v).serialize(to),
            Self::Number(v) => SerializeValue(v).serialize(to),
            Self::Count(v) => SerializeValue(v).serialize(to),
            Self::Long(v) => SerializeValue(v).serialize(to),
            Self::Large(v) => SerializeValue(v).serialize(to),
            Self::Real(v) => SerializeValue(v).serialize(to),
            Self::Text(v) => SerializeValue(v).serialize(to),
            Self::Texts(v) => SerializeValue(v).serialize(to),
            Self::Picture(v) => SerializeValue(&**v).serialize(to),
            Self::Other => SerializeValue(&false).serialize(to),
        }
    }
}

macro_rules! from {
    ($($kind:ty => $name:ident)*) => { $(impl From<$kind> for Hint { fn from(value: $kind) -> Self { Self::$name(value) } })* };
}
from!(bool => Yes i32 => Number i64 => Long u32 => Count u64 => Large String => Text Vec<String> => Texts);

impl From<&str> for Hint {
    fn from(value: &str) -> Self { Self::Text(value.into()) }
}

/// Values of other kinds count as what KDE's programs make of them.
impl Hint {
    fn whole(&self) -> Option<i128> {
        Some(match self {
            Self::Yes(v) => (*v).into(),
            Self::Byte(v) => (*v).into(),
            Self::Short(v) => (*v).into(),
            Self::Positive(v) => (*v).into(),
            Self::Number(v) => (*v).into(),
            Self::Count(v) => (*v).into(),
            Self::Long(v) => (*v).into(),
            Self::Large(v) => (*v).into(),
            Self::Real(v) => v.round() as i128,
            Self::Text(v) => v.trim().parse().ok()?,
            _ => return None,
        })
    }

    pub fn text(&self) -> String {
        match self {
            Self::Text(v) => v.clone(),
            Self::Texts(v) if v.len() == 1 => v[0].clone(),
            Self::Yes(v) => v.to_string(),
            Self::Real(v) => v.to_string(),
            _ => self.whole().map(|n| n.to_string()).unwrap_or_default(),
        }
    }

    pub fn number(&self) -> Option<i64> { self.whole()?.try_into().ok() }

    pub fn count(&self) -> u64 { self.whole().and_then(|n| n.try_into().ok()).unwrap_or_default() }

    pub fn is_yes(&self) -> bool {
        match self {
            Self::Text(v) => !["", "0", "false"].iter().any(|no| v.eq_ignore_ascii_case(no)),
            Self::Texts(_) | Self::Picture(_) | Self::Other => false,
            _ => self.whole() != Some(0),
        }
    }

    pub fn texts(&self) -> Vec<String> {
        match self {
            Self::Texts(v) => v.clone(),
            Self::Text(v) => vec![v.clone()],
            _ => Vec::new(),
        }
    }
}

/// All that come with a message, as many as may
pub fn read(all: HashMap<&str, Hint>) -> Hints { all.into_iter().filter(|(k, v)| *v != Hint::Other && k.len() <= limits::NAME).map(|(k, v)| (k.into(), v)).take(limits::HINTS).collect() }

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::Message;
    use zbus::zvariant::Value;

    fn there_and_back(value: Value) -> Hint {
        let message = Message::method_call("/a", "b").unwrap().build(&HashMap::from([("a", value)])).unwrap();
        let body = message.body();
        let read: HashMap<&str, Hint> = body.deserialize().unwrap();
        let again = Message::method_call("/a", "b").unwrap().build(&read).unwrap();
        if read["a"] != Hint::Other {
            assert_eq!(again.body().data().bytes(), body.data().bytes());
        }
        read["a"].clone()
    }

    #[test]
    fn all_kinds() {
        assert_eq!(there_and_back(Value::from("x")), Hint::from("x"));
        assert_eq!(there_and_back(Value::from(vec!["x", "y"])), Hint::Texts(vec!["x".into(), "y".into()]));
        assert_eq!(there_and_back(Value::U8(2)).number(), Some(2));
        assert_eq!(there_and_back(Value::from(-3i16)).number(), Some(-3));
        assert_eq!(there_and_back(Value::from(u64::MAX)).number(), None);
        assert_eq!(there_and_back(Value::from(1.5)), Hint::Real(1.5));
        assert_eq!(there_and_back(Value::from((1, "x"))), Hint::Other);
        assert_eq!(there_and_back(Value::Value(Box::new(Value::from(1)))), Hint::Other);
        let yes = |v: Hint| v.is_yes();
        assert!(yes("true".into()) && yes("1".into()) && yes(5.into()) && !yes("FALSE".into()) && !yes(0.into()) && !yes("".into()));
        assert_eq!((Hint::from("7").count(), Hint::from(-1).count(), Hint::from(true).text()), (7, 0, "true".into()));
    }

    #[test]
    fn pictures() {
        let picture = |width: i32, height: i32, line: i32, bits: i32, colors: i32, bytes: usize| {
            let dots = zbus::zvariant::Array::from(vec![7u8; bytes]);
            let hint = there_and_back(Value::from(zbus::zvariant::StructureBuilder::new().add_field(width).add_field(height).add_field(line).add_field(true).add_field(bits).add_field(colors).append_field(dots.into()).build().unwrap()));
            matches!(hint, Hint::Picture(_))
        };
        assert!(picture(2, 2, 8, 8, 4, 16) && picture(2, 2, 7, 8, 3, 13));
        assert!(!picture(2, 2, 7, 8, 3, 12) && !picture(0, 2, 8, 8, 4, 16) && !picture(2, -1, 8, 8, 4, 16) && !picture(2, 2, 0, 8, 4, 16));
        assert!(!picture(2, 2, 8, 16, 4, 16) && !picture(2, 2, 8, 8, 2, 16) && !picture(2048, 1, 8192, 8, 4, 8192) && !picture(1, 1, i32::MAX, 8, 5, 4));
        assert!(picture(1, 1, i32::MAX, 8, 4, 4) && !picture(1, 2, i32::MAX, 8, 4, 8));
        assert!(picture(1024, 1024, 4096, 8, 4, limits::PICTURE) && !picture(1024, 1024, 4096, 8, 4, limits::PICTURE + 1));
    }

    #[test]
    fn long_and_many() {
        assert_eq!(there_and_back_length(), limits::TITLE);
        let many: HashMap<String, Hint> = (0..1000).map(|n| (n.to_string(), n.into())).collect();
        assert_eq!(read(many.iter().map(|(k, v)| (&**k, v.clone())).collect()).len(), limits::HINTS);
    }

    fn there_and_back_length() -> usize {
        let message = Message::method_call("/a", "b").unwrap().build(&HashMap::from([("a", Value::from("x".repeat(9999)))])).unwrap();
        message.body().deserialize::<HashMap<&str, Hint>>().unwrap()["a"].text().len()
    }
}
