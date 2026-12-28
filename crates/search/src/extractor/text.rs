// SPDX-FileCopyrightText: 2012 Vishesh Handa <me@vhanda.in>
// SPDX-FileCopyrightText: 2024 Sergey Katunin <sulmpx60@yandex.ru>
// SPDX-FileCopyrightText: 2025 Stefan Brüns <stefan.bruens@rwth-aachen.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Texts, line by line. Those in UTF-8 or UTF-16 we read. Old encodings nobody can tell apart for sure, and KDE's program
//! has a large library that guesses.
use super::found::{Found, Stop, kind, property};
use crate::words::is_text;

/// KDE decides by the first part of a file what it is.
const START: usize = 256 << 10;
/// So many letters say whether it's a text.
const FIRST: usize = 512;

/// A text that is decoded, and how much of it was in the first part of the file
pub struct Text {
    pub text: String,
    pub start: usize,
}

/// Only what has just one meaning
pub fn decode(bytes: &[u8]) -> Result<Text, Stop> {
    let is_wide = |mark: [u8; 2]| bytes.starts_with(&mark);
    if bytes.starts_with(&[0, 0, 0xfe, 0xff]) || bytes.starts_with(&[0xff, 0xfe, 0, 0]) {
        return Err(Stop::Theirs);
    }
    if is_wide([0xfe, 0xff]) || is_wide([0xff, 0xfe]) {
        let read = if bytes[0] == 0xfe { u16::from_be_bytes } else { u16::from_le_bytes };
        // Half a letter at the end doesn't count.
        let units: Vec<u16> = bytes[2..].as_chunks().0.iter().map(|b| read(*b)).collect();
        let text = String::from_utf16(&units).map_err(|_| Stop::Theirs)?;
        let start = String::from_utf16_lossy(&units[..units.len().min(START / 2 - 1)]).len();
        return Ok(Text { start: start.min(text.len()), text });
    }
    let (rest, mark) = bytes.strip_prefix(b"\xef\xbb\xbf").map_or((bytes, 0), |rest| (rest, 3));
    let text = std::str::from_utf8(rest).map_err(|_| Stop::Theirs)?;
    let first = &rest[..rest.len().min(START - mark)];
    // Two Asian encodings have only plain letters, and something special before each change. And where every second byte is
    // zero, it may be UTF-16 without a mark.
    let is_special = |b: &u8| *b < b' ' && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0c);
    if mark == 0 && (first.iter().any(is_special) || first.array_windows().any(|w| w == b"~{")) {
        return Err(Stop::Theirs);
    }
    Ok(Text { text: text.into(), start: first.len() })
}

impl Text {
    pub fn is_text(&self) -> bool { is_text(&self.text.encode_utf16().take(FIRST).collect::<Vec<_>>()) }

    /// How its lines end. The first one says it for all.
    fn end(&self) -> &'static str {
        let start = &self.text.as_bytes()[..self.start];
        match start.iter().position(|b| *b == b'\n') {
            Some(at) if at > 0 && start[at - 1] == b'\r' => "\r\n",
            None if start.contains(&b'\r') => "\r",
            _ => "\n",
        }
    }
}

pub fn read(bytes: &[u8]) -> Result<Found, Stop> {
    let mut found = Found::default();
    let text = decode(bytes)?;
    if !text.is_text() {
        return Ok(found);
    }
    let end = text.end();
    let mut lines = 0;
    // What comes after the last end is only a line if there is something.
    for line in text.text.strip_suffix(end).unwrap_or(&text.text).split(end) {
        lines += 1;
        found.text(line)?;
    }
    found.kind(kind::TEXT);
    found.count(property::LINES, lines)?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::super::found::tests::show;
    use super::*;

    fn words(bytes: &[u8]) -> Result<String, Stop> { read(bytes).map(|f| show(f).0) }

    #[test]
    fn lines() -> Result<(), Stop> {
        assert_eq!(words(b"One two\nthree\n")?, "T8, X20-2, one 1, three 3, two 2");
        assert_eq!(words(b"one\r\ntwo\nthree\r\n\r\n")?, "T8, X20-3, one 1, three 3, two 2");
        assert_eq!(words(b"one\rtwo\rthree")?, "T8, X20-3, one 1, three 3, two 2");
        assert_eq!(words(b"\none\rtwo")?, "T8, X20-2, one 1, two 2");
        // What comes later doesn't change how lines end.
        assert_eq!(words(&[&b"words and\rmore "[..], &b"x".repeat(START), b"\nword"].concat())?.split(", ").nth(1), Some("X20-2"));
        // Not a text
        assert_eq!([words(b"")?, words(b"a")?, words("£$€a".as_bytes())?], ["", "", ""]);
        Ok(())
    }

    #[test]
    fn encodings() -> Result<(), Stop> {
        let all = "T8, X20-2, große 1, 猫🐈 2";
        assert_eq!(words("Größe\n猫🐈".as_bytes())?, all);
        assert_eq!(words("\u{feff}Größe\n猫🐈".as_bytes())?, all);
        let units: Vec<u16> = "\u{feff}Größe\n猫🐈".encode_utf16().collect();
        assert_eq!(words(&units.iter().flat_map(|u| u.to_be_bytes()).collect::<Vec<_>>())?, all);
        let mut little: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(words(&little)?, all);
        little.push(b'x');
        assert_eq!(words(&little)?, all);
        for odd in [&b"Gr\xf6\xdfe"[..], b"text \x1b$B", b"a\0b\0", b"~{ text", b"\xff\xfea\0\0\xd8", b"\xff\xfe\0\0", b"\0\0\xfe\xff", b"text \xe2\x82", b"\xef\xbb\xbf\xff"] {
            assert_eq!(words(odd), Err(Stop::Theirs), "{odd:?}");
        }
        // The first part of the file ends in the middle of a letter.
        assert!(words(&[&b"ab".repeat(START / 2 - 1)[..], "ä🐈".as_bytes()].concat())?.contains("T8"));
        Ok(())
    }

    #[test]
    fn too_large() { assert_eq!(words("a. ".repeat(super::super::found::MOST_TEXT / 3 + 1).as_bytes()), Err(Stop::TooLarge)); }
}
