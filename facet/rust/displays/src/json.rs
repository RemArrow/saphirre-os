// SPDX-FileCopyrightText: 2016 The Qt Company Ltd.
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! JSON as Qt reads and writes it. KWin and System Settings know the file from before, so ours looks the same to the
//! last byte. Qt is also more patient than others: it takes numbers like `.5` and strange letters behind a backslash.
use std::fmt::Write;

/// Deeper than this, Qt gives up.
const DEEPEST: usize = 1024;

/// Text as Qt has it. Halves of letters can be in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Text(pub Vec<u16>);

impl Text {
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
}

impl From<&str> for Text {
    fn from(text: &str) -> Self { Self(text.encode_utf16().collect()) }
}

impl PartialEq<str> for Text {
    fn eq(&self, other: &str) -> bool { self.0.iter().copied().eq(other.encode_utf16()) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Integer(i64),
    Double(f64),
    Text(Text),
    List(Vec<Value>),
    Object(Object),
}

/// If a name comes twice, the last one counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Object(Vec<(Text, Value)>);

/// A whole number, if it's exactly that
fn whole(number: f64) -> Option<i64> { (number.fract() == 0.0 && (-2f64.powi(63)..2f64.powi(63)).contains(&number)).then_some(number as i64) }

impl From<bool> for Value {
    fn from(value: bool) -> Self { Self::Bool(value) }
}

impl From<i32> for Value {
    fn from(value: i32) -> Self { Self::Integer(value.into()) }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self { whole(value).filter(|_| value.abs() <= 2f64.powi(53)).map_or(Self::Double(value), Self::Integer) }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self { Self::Text(value.into()) }
}

impl From<&Text> for Value {
    fn from(value: &Text) -> Self { Self::Text(value.clone()) }
}

impl From<Vec<Value>> for Value {
    fn from(value: Vec<Value>) -> Self { Self::List(value) }
}

impl From<Object> for Value {
    fn from(value: Object) -> Self { Self::Object(value) }
}

impl Value {
    pub fn bool(&self) -> Option<bool> { if let Self::Bool(value) = self { Some(*value) } else { None } }

    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Integer(value) => Some(*value as f64),
            Self::Double(value) => Some(*value),
            _ => None,
        }
    }

    pub fn integer(&self) -> Option<i64> { if let Self::Integer(value) = self { Some(*value) } else { whole(self.number()?) } }

    pub fn int(&self) -> Option<i32> { self.integer()?.try_into().ok() }

    pub fn text(&self) -> Option<&Text> { if let Self::Text(value) = self { Some(value) } else { None } }

    pub fn list(&self) -> Option<&[Value]> { if let Self::List(value) = self { Some(value) } else { None } }

    pub fn object(&self) -> Option<&Object> { if let Self::Object(value) = self { Some(value) } else { None } }

    /// Reads a file. Nothing if it's broken, or if it's neither a list nor an object.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut rest = Reader { bytes: bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes), depth: 0 };
        rest.skip_space();
        let value = if matches!(rest.bytes, [b'[' | b'{', ..]) { rest.value()? } else { return None };
        rest.skip_space();
        rest.bytes.is_empty().then_some(value)
    }

    /// The whole file, for people to read
    pub fn write(&self) -> String {
        let mut to = String::new();
        self.write_to(&mut to, 0);
        to.push('\n');
        to
    }

    fn write_to(&self, to: &mut String, indent: usize) {
        match self {
            Self::Null => to.push_str("null"),
            Self::Bool(value) => _ = write!(to, "{value}"),
            Self::Integer(value) => _ = write!(to, "{value}"),
            Self::Double(value) => to.push_str(&number(*value)),
            Self::Text(value) => write_text(to, value),
            Self::List(all) => block(to, indent, ['[', ']'], all.iter(), |to, one| one.write_to(to, indent + 1)),
            Self::Object(all) => {
                let mut all: Vec<_> = all.0.iter().collect();
                all.sort_by(|a, b| a.0.cmp(&b.0));
                block(to, indent, ['{', '}'], all.into_iter(), |to, (name, value)| {
                    write_text(to, name);
                    to.push_str(": ");
                    value.write_to(to, indent + 1);
                });
            }
        }
    }
}

fn block<T>(to: &mut String, indent: usize, [start, end]: [char; 2], all: impl Iterator<Item = T>, write: impl Fn(&mut String, T)) {
    to.push(start);
    for (i, one) in all.enumerate() {
        to.push_str(if i == 0 { "\n" } else { ",\n" });
        to.push_str(&"    ".repeat(indent + 1));
        write(to, one);
    }
    to.push('\n');
    to.push_str(&"    ".repeat(indent));
    to.push(end);
}

fn write_text(to: &mut String, text: &Text) {
    to.push('"');
    for c in char::decode_utf16(text.0.iter().copied()) {
        match c {
            Ok(c @ ('"' | '\\')) => to.extend(['\\', c]),
            Ok('\u{8}') => to.push_str("\\b"),
            Ok('\u{c}') => to.push_str("\\f"),
            Ok('\n') => to.push_str("\\n"),
            Ok('\r') => to.push_str("\\r"),
            Ok('\t') => to.push_str("\\t"),
            Ok(c @ ..' ') => _ = write!(to, "\\u{:04x}", u32::from(c)),
            Ok(c) => to.push(c),
            Err(half) => _ = write!(to, "\\u{:04x}", half.unpaired_surrogate()),
        }
    }
    to.push('"');
}

/// The fewest digits that mean this number. Like Qt, it takes the shorter one of `0.00001` and `1e-05`.
fn number(value: f64) -> String {
    if !value.is_finite() {
        return "null".into();
    }
    let shortest = format!("{value:e}");
    // Right between two texts, Qt takes the one with the even digit at the end, and so does Rust when it knows how many it has to
    // write. That can be a text for the number below, though.
    let count = shortest.split('e').next().map_or(1, |digits| digits.bytes().filter(u8::is_ascii_digit).count());
    let even = format!("{value:.*e}", count - 1);
    let text = if even.parse() == Ok(value) { even } else { shortest };
    let (digits, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let (sign, digits) = digits.strip_prefix('-').map_or(("", digits), |d| ("-", d));
    let (digits, exponent) = (digits.replace('.', ""), exponent.parse::<i32>().unwrap_or(0));
    // Where the point is, counted from the first digit
    let (point, count) = (exponent + 1, digits.len() as i32);
    // What the other way needs besides the digits: the `e`, a sign and two more digits. A point isn't always there.
    let extra = if count > 1 && count <= point { 5 } else if count == 1 && point <= 0 { 3 } else { 4 };
    if if point <= 0 { 1 - point <= extra } else { point <= count + extra } {
        let zeros = |count: i32| "0".repeat(count.max(0) as usize);
        return match point {
            ..=0 => format!("{sign}0.{}{digits}", zeros(-point)),
            _ if point < count => format!("{sign}{}.{}", &digits[..point as usize], &digits[point as usize..]),
            _ => format!("{sign}{digits}{}", zeros(point - count)),
        };
    }
    let (first, rest) = digits.split_at(1);
    format!("{sign}{first}{}{rest}e{}{:02}", if rest.is_empty() { "" } else { "." }, if exponent < 0 { '-' } else { '+' }, exponent.abs())
}

impl Object {
    pub fn get(&self, name: &str) -> Option<&Value> { self.0.iter().rev().find(|(n, _)| n == name).map(|(_, value)| value) }

    pub fn is_empty(&self) -> bool { self.0.is_empty() }

    /// The number with this name, or 0
    pub fn int(&self, name: &str) -> i32 { self.get(name).and_then(Value::int).unwrap_or(0) }

    /// The object with this name, unless there is nothing in it
    pub fn object(&self, name: &str) -> Option<&Object> { self.get(name)?.object().filter(|o| !o.is_empty()) }

    pub fn set(&mut self, name: &str, value: impl Into<Value>) { self.0.push((name.into(), value.into())) }

    pub fn set_if(&mut self, name: &str, value: Option<impl Into<Value>>) {
        if let Some(value) = value {
            self.set(name, value);
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    depth: usize,
}

impl Reader<'_> {
    fn skip_space(&mut self) { self.bytes = self.bytes.trim_ascii_start_of_json(); }

    fn next(&mut self) -> Option<u8> {
        let (first, rest) = self.bytes.split_first()?;
        self.bytes = rest;
        Some(*first)
    }

    /// The next one that isn't a space
    fn mark(&mut self) -> Option<u8> {
        self.skip_space();
        self.next()
    }

    fn word(&mut self, word: &[u8], value: Value) -> Option<Value> {
        self.bytes = self.bytes.strip_prefix(word)?;
        Some(value)
    }

    fn value(&mut self) -> Option<Value> {
        self.skip_space();
        match self.bytes.first()? {
            b'n' => self.word(b"null", Value::Null),
            b't' => self.word(b"true", true.into()),
            b'f' => self.word(b"false", false.into()),
            b'"' => {
                self.next();
                self.text().map(Value::Text)
            }
            b'[' => self.inside(Self::list),
            b'{' => self.inside(Self::object),
            _ => self.number(),
        }
    }

    fn inside(&mut self, read: impl Fn(&mut Self) -> Option<Value>) -> Option<Value> {
        self.next();
        self.depth += 1;
        let value = if self.depth > DEEPEST { None } else { read(self) };
        self.depth -= 1;
        value
    }

    fn list(&mut self) -> Option<Value> {
        let mut all = Vec::new();
        self.skip_space();
        if self.bytes.first() == Some(&b']') {
            self.next();
            return Some(all.into());
        }
        loop {
            all.push(self.value()?);
            match self.mark()? {
                b',' => {}
                b']' => return Some(all.into()),
                _ => return None,
            }
        }
    }

    fn object(&mut self) -> Option<Value> {
        let mut all = Object::default();
        let mut mark = self.mark()?;
        while mark == b'"' {
            let name = self.text()?;
            if self.mark()? != b':' {
                return None;
            }
            all.0.push((name, self.value()?));
            mark = self.mark()?;
            if mark == b',' {
                mark = self.mark().filter(|m| *m == b'"')?;
            } else {
                break;
            }
        }
        (mark == b'}').then(|| all.into())
    }

    fn number(&mut self) -> Option<Value> {
        let digits = |bytes: &[u8]| bytes.iter().take_while(|b| b.is_ascii_digit()).count();
        let all = self.bytes;
        let mut at = usize::from(all.first() == Some(&b'-'));
        at += if all.get(at) == Some(&b'0') { 1 } else { digits(&all[at..]) };
        let mut is_whole = true;
        if all.get(at) == Some(&b'.') {
            is_whole = false;
            at += 1 + digits(&all[at + 1..]);
        }
        if matches!(all.get(at), Some(b'e' | b'E')) {
            is_whole = false;
            at += 1;
            at += usize::from(matches!(all.get(at), Some(b'+' | b'-')));
            at += digits(&all[at..]);
        }
        let (text, rest) = (str::from_utf8(&all[..at]).ok()?, &all[at..]);
        self.bytes = rest;
        if is_whole && let Ok(number) = text.parse() {
            return Some(Value::Integer(number));
        }
        // As in Qt, whole ones are kept as such, also a zero with a sign. What is too small for a number is as broken as what
        // is too large.
        let value = text.parse::<f64>().ok().filter(|n| n.is_finite())?;
        let is_zero = || !text.split(['e', 'E']).next().is_some_and(|digits| digits.contains(|d| matches!(d, '1'..='9')));
        (value != 0.0 || is_zero()).then(|| whole(value).map_or(Value::Double(value), Value::Integer))
    }

    /// What comes after the first quote, up to the second one
    fn text(&mut self) -> Option<Text> {
        let mut all = Vec::new();
        loop {
            let end = self.bytes.iter().position(|b| matches!(b, b'"' | b'\\'))?;
            all.extend(str::from_utf8(&self.bytes[..end]).ok()?.encode_utf16());
            self.bytes = &self.bytes[end..];
            if self.next()? == b'"' {
                return Some(Text(all));
            }
            all.push(match self.next()? {
                b'b' => 8,
                b'f' => 12,
                b'n' => 10,
                b'r' => 13,
                b't' => 9,
                b'u' => {
                    let (code, rest) = self.bytes.split_first_chunk::<4>()?;
                    self.bytes = rest;
                    code.iter().try_fold(0, |all, b| Some(all << 4 | char::from(*b).to_digit(16)? as u16))?
                }
                other => other.into(),
            });
        }
    }
}

trait Spaces {
    fn trim_ascii_start_of_json(&self) -> &Self;
}

impl Spaces for [u8] {
    /// Without the four kinds of spaces that JSON knows
    fn trim_ascii_start_of_json(&self) -> &Self {
        let count = self.iter().take_while(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r')).count();
        &self[count..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for (value, text) in [(0.1, "0.1"), (1.25, "1.25"), (-0.5, "-0.5"), (0.00001, "1e-05"), (0.000123, "0.000123"), (1e300, "1e+300"), (123456789.5, "123456789.5"), (f64::NAN, "null"), (1.5e-7, "1.5e-07"), (-2.5e-10, "-2.5e-10")] {
            assert_eq!(number(value), text);
        }
        // In the middle between two texts of the same length, and a power of two, where the closest one means the number below.
        for (value, text) in [(65537.0 / 131072.0, "0.5000076293945312"), (65539.0 / 131072.0, "0.5000228881835938"), (2f64.powi(-1007), "7.291122019556398e-304"), (2f64.powi(-44), "5.684341886080802e-14")] {
            assert_eq!(number(value), text);
        }
        assert_eq!(Value::from(2.0), Value::Integer(2));
        assert_eq!(Value::from(2.5), Value::Double(2.5));
        for (text, value) in [("-0.0", Some(Value::Integer(0))), ("0e-400", Some(Value::Integer(0))), ("1e17", Some(Value::Integer(100_000_000_000_000_000))), ("9223372036854775808", Some(Value::Double(2f64.powi(63)))), ("1e-323", Some(Value::Double(1e-323))), ("1e-324", None), ("-1.0e-400", None)] {
            assert_eq!(Value::read(format!("[{text}]").as_bytes()).map(|all| all.list().unwrap()[0].clone()), value, "{text}");
        }
    }

    #[test]
    fn there_and_back() {
        let text = "[\n    {\n        \"a\": [\n        ],\n        \"b\\n\": {\n        },\n        \"c\": \"\\u0001ä\\ud800\\\"\",\n        \"d\": [\n            1,\n            0.25,\n            null,\n            true\n        ]\n    }\n]\n";
        assert_eq!(Value::read(text.as_bytes()).unwrap().write(), text);
    }

    #[test]
    fn as_patient_as_qt() {
        let read = |text: &str| Value::read(text.as_bytes());
        for good in [" [1 , 2]\n", "{}", "[.5]", "[-1.]", "[\"\\q\"]", "\u{feff}[]", "[\"a\tb\"]", "{\"a\":1,\"a\":2}"] {
            assert!(read(good).is_some(), "{good}");
        }
        for bad in ["", "1", "[1,]", "{\"a\":1,}", "[01]", "[1 2]", "[-]", "[1e]", "[\"\\u12\"]", "[\"", "[] x", "{\"a\"}", "[nul]", "[1e999]", "{1:2}"] {
            assert!(read(bad).is_none(), "{bad}");
        }
        assert_eq!(read("{\"a\":1,\"a\":2}").unwrap().object().unwrap().int("a"), 2);
        assert!(read(&"[".repeat(1025)).is_none() && read(&("[".repeat(1024) + &"]".repeat(1024))).is_some());
        assert!(read(&("[".repeat(1025) + &"]".repeat(1025))).is_none());
    }

    #[test]
    fn kinds() {
        let all = Value::read(b"[2.0, 2.5, 9999999999, true, \"x\", -1]").unwrap();
        let ints: Vec<_> = all.list().unwrap().iter().map(Value::int).collect();
        assert_eq!(ints, [Some(2), None, None, None, None, Some(-1)]);
        assert_eq!(all.list().unwrap()[2].integer(), Some(9999999999));
    }
}
