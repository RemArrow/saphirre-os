// SPDX-FileCopyrightText: 2013-2015 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2019 Stefan Brüns <stefan.bruens@rwth-aachen.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What somebody has found in a file, on its way into the index: its texts become words with places, and its properties
//! both words with a number in front and a line of JSON that programs show.
use super::talk::Content;
use crate::index::Words;
use crate::words::each_word;
use std::collections::BTreeMap;
use std::io;

/// Nobody has written so much himself, and it would make the index slow for everybody. A test doesn't have to wait for it.
pub const MOST_WORDS: usize = if cfg!(test) { 64 << 10 } else { 8 << 20 };
pub const MOST_TEXT: usize = if cfg!(test) { 1 << 20 } else { 32 << 20 };
/// All properties together
const MOST_PROPERTIES: usize = MOST_TEXT / 8;

/// A number as Qt takes it: only plain digits, with space around them
pub fn whole(text: &str) -> Option<i32> { text.trim_matches(|c| matches!(c, ' ' | '\t'..='\r')).parse().ok() }

/// Why ours doesn't read a file to its end
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    /// It's odd, or broken, or of a kind that needs one of KDE's libraries. KDE's program looks at it, in its cell.
    Theirs,
    TooLarge,
}

impl From<io::Error> for Stop {
    fn from(_: io::Error) -> Self { Self::Theirs }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(i64),
    /// With thousandths of a second for programs, and without for searches
    Time(String, String),
}

/// KDE's numbers for properties
pub mod property {
    pub const GENRE: u32 = 4;
    pub const YEAR: u32 = 7;
    pub const COMMENT: u32 = 8;
    pub const AUTHOR: u32 = 14;
    pub const TITLE: u32 = 15;
    pub const SUBJECT: u32 = 16;
    pub const PROGRAM: u32 = 17;
    pub const PAGES: u32 = 18;
    pub const WORDS: u32 = 19;
    pub const LINES: u32 = 20;
    pub const LANGUAGE: u32 = 21;
    pub const COPYRIGHT: u32 = 22;
    pub const PUBLISHER: u32 = 23;
    pub const CREATED: u32 = 24;
    pub const KEYWORDS: u32 = 25;
    pub const WIDTH: u32 = 26;
    pub const HEIGHT: u32 = 27;
    pub const UNITS: u32 = 52;
    pub const TRANSLATED: u32 = 53;
    pub const DRAFTS: u32 = 54;
    pub const TRANSLATOR: u32 = 55;
    pub const REVISED: u32 = 56;
    pub const TEMPLATE: u32 = 57;
    pub const LICENSE: u32 = 71;
    pub const DESCRIPTION: u32 = 78;
}

/// KDE's numbers for kinds of files
pub mod kind {
    pub const IMAGE: u8 = 4;
    pub const DOCUMENT: u8 = 5;
    pub const SPREADSHEET: u8 = 6;
    pub const PRESENTATION: u8 = 7;
    pub const TEXT: u8 = 8;
}

#[derive(Debug, Default)]
pub struct Found {
    words: Words,
    /// Sorted like Qt sorts names in JSON, by their letters
    properties: BTreeMap<String, Vec<Value>>,
    /// Words, bytes of text, and bytes of properties so far
    count: usize,
    text: usize,
    about: usize,
}

impl Found {
    /// A text of its own: words of two of them don't touch.
    pub fn text(&mut self, text: &str) -> Result<(), Stop> {
        self.text += text.len();
        if self.text > MOST_TEXT {
            return Err(Stop::TooLarge);
        }
        let (words, count) = (&mut self.words, &mut self.count);
        each_word(text, |word| {
            *count += 1;
            if *count <= MOST_WORDS {
                words.entry(word).or_default().push(*count as u32);
            }
        });
        if self.count > MOST_WORDS { Err(Stop::TooLarge) } else { Ok(()) }
    }

    pub fn kind(&mut self, kind: u8) { self.words.entry(format!("T{kind}").into_bytes()).or_default(); }

    pub fn add(&mut self, property: u32, value: Value) -> Result<(), Stop> {
        let start = format!("X{property}-").into_bytes();
        let mut add = |word: &[u8]| _ = self.words.entry([&start, word].concat()).or_default();
        self.about += 16;
        match &value {
            Value::Text(text) => {
                self.about += text.len();
                if self.about <= MOST_PROPERTIES {
                    each_word(text, |word| add(&word));
                }
            }
            Value::Number(number) => add(number.to_string().as_bytes()),
            Value::Time(_, short) => add(short.as_bytes()),
        }
        self.properties.entry(property.to_string()).or_default().push(value);
        if self.about > MOST_PROPERTIES { Err(Stop::TooLarge) } else { Ok(()) }
    }

    pub fn say(&mut self, property: u32, text: impl Into<String>) -> Result<(), Stop> { self.add(property, Value::Text(text.into())) }

    pub fn count(&mut self, property: u32, number: impl Into<i64>) -> Result<(), Stop> { self.add(property, Value::Number(number.into())) }

    /// The same JSON as Qt's, to the last byte
    pub fn content(self, kind: &str) -> Content {
        let text = |text: &str| serde_json::Value::from(text).to_string();
        let show = |value: &Value| match value {
            Value::Text(t) | Value::Time(t, _) => text(t),
            Value::Number(n) => n.to_string(),
        };
        let mut about = String::from("{");
        for (name, values) in &self.properties {
            let all: Vec<String> = values.iter().map(show).collect();
            about += &format!("\"{name}\":{},", if let [one] = &all[..] { one.clone() } else { format!("[{}]", all.join(",")) });
        }
        about += &format!("\"M\":{}}}", text(kind));
        Content { words: self.words, about: about.into() }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// What a test wants to see: the words with their places, and the JSON
    pub fn show(found: Found) -> (String, String) {
        let content = found.content("a/b");
        let words = content.words.iter().map(|(word, places)| format!("{}{}", String::from_utf8_lossy(word), places.iter().map(|p| format!(" {p}")).collect::<String>()));
        (words.collect::<Vec<_>>().join(", "), String::from_utf8(content.about).unwrap())
    }

    #[test]
    fn words_and_json() -> Result<(), Stop> {
        let mut found = Found::default();
        found.kind(kind::TEXT);
        found.text("one two")?;
        found.text("One")?;
        found.count(property::LINES, 2)?;
        found.say(property::GENRE, "a \"b\"\n\u{1}\u{7f}ü")?;
        found.say(property::TITLE, "")?;
        found.say(property::KEYWORDS, "x")?;
        found.say(property::KEYWORDS, "y")?;
        found.add(property::CREATED, Value::Time("long".into(), String::new()))?;
        let (words, about) = show(found);
        assert_eq!(words, "T8, X20-2, X24-, X25-x, X25-y, X4-a, X4-b, X4-u, one 1 3, two 2");
        assert_eq!(about, "{\"15\":\"\",\"20\":2,\"24\":\"long\",\"25\":[\"x\",\"y\"],\"4\":\"a \\\"b\\\"\\n\\u0001\u{7f}ü\",\"M\":\"a/b\"}");
        Ok(())
    }

    #[test]
    fn too_much() {
        let mut found = Found::default();
        assert_eq!(found.say(property::TITLE, "a".repeat(MOST_PROPERTIES)), Err(Stop::TooLarge));
        assert_eq!(found.text(&" ".repeat(MOST_TEXT + 1)), Err(Stop::TooLarge));
        let (mut found, line) = (Found::default(), "a ".repeat(8 << 10));
        assert_eq!((0..8).try_for_each(|_| found.text(&line)), Ok(()));
        assert_eq!(found.text("b"), Err(Stop::TooLarge));
    }
}
