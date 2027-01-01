// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bytes of Qt's `QDataStream`, as it was in version 5.3.

/// For KDE's programs, a text that isn't there is something else than an empty one, also in the file.
pub type Text = Option<String>;

const NOTHING: u32 = u32::MAX;
/// What Qt calls the kinds of its values
const TEXT: u32 = 10;
const LIST: u32 = 11;
const MAP: u32 = 8;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(Text),
    List(Vec<String>),
}

#[derive(Default)]
pub struct Out(pub Vec<u8>);

impl Out {
    /// Where the next byte goes. Everything in the file is found by such numbers, and KDE's cuts them off as well.
    pub fn place(&self) -> i32 { self.0.len() as i32 }

    pub fn byte(&mut self, n: u8) { self.0.push(n); }

    pub fn number(&mut self, n: i32) { self.0.extend(n.to_be_bytes()); }

    pub fn long(&mut self, n: i64) { self.0.extend(n.to_be_bytes()); }

    pub fn count(&mut self, n: usize) { self.number(n as i32); }

    /// Writes over what is there already.
    pub fn numbers_at(&mut self, place: usize, numbers: &[i32]) {
        for (n, to) in numbers.iter().zip(self.0[place..].as_chunks_mut::<4>().0) {
            to.copy_from_slice(&n.to_be_bytes());
        }
    }

    pub fn text(&mut self, text: &str) {
        let letters: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        self.count(letters.len());
        self.0.extend(letters);
    }

    pub fn maybe(&mut self, text: &Text) {
        match text {
            Some(text) => self.text(text),
            None => self.number(NOTHING as i32),
        }
    }

    pub fn list(&mut self, list: &[String]) {
        self.count(list.len());
        list.iter().for_each(|t| self.text(t));
    }

    fn kind(&mut self, kind: u32, is_nothing: bool) {
        self.number(kind as i32);
        self.byte(is_nothing.into());
    }

    pub fn value(&mut self, value: &Value) {
        match value {
            Value::Text(text) => {
                self.kind(TEXT, false);
                self.maybe(text);
            }
            Value::List(list) => {
                self.kind(LIST, false);
                self.list(list);
            }
        }
    }

    pub fn values(&mut self, all: &[(String, Value)]) {
        self.count(all.len());
        for (key, value) in all {
            self.text(key);
            self.value(value);
        }
    }

    /// As one value, or none
    pub fn map(&mut self, all: Option<&[(String, Value)]>) {
        self.kind(if all.is_some() { MAP } else { 0 }, all.is_none());
        all.into_iter().for_each(|a| self.values(a));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes() {
        let mut out = Out::default();
        out.text("a\u{20ac}");
        out.maybe(&None);
        out.list(&[String::new()]);
        out.map(None);
        out.value(&Value::Text(Some(String::new())));
        out.numbers_at(0, &[5]);
        assert_eq!(out.0, b"\0\0\0\x05\0a\x20\xac\xff\xff\xff\xff\0\0\0\x01\0\0\0\0\0\0\0\0\x01\0\0\0\x0a\0\0\0\0\0");
    }
}
