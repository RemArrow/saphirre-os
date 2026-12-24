// SPDX-FileCopyrightText: 2010 Fredrik Höglund <fredrik@kde.org>
// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Finds versions and model numbers in what drivers say about themselves.
use std::ops::RangeInclusive;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// Reads the first number with dots in a text. What is missing, or too large, is 0.
    pub fn parse(text: &[u8]) -> Version {
        let start = text.iter().position(u8::is_ascii_digit).unwrap_or(text.len());
        let mut parts = text[start..].split(|byte| !byte.is_ascii_digit() && *byte != b'.').next().unwrap_or_default().split(|byte| *byte == b'.');
        let mut next = || parts.next().and_then(|part| integer(part, 10)).unwrap_or(0) as u32;
        Version { major: next(), minor: next(), patch: next() }
    }

    pub fn is_valid(self) -> bool { self != Version::default() }
}

pub(crate) fn has(text: &[u8], part: &str) -> bool { text.windows(part.len()).any(|window| window == part.as_bytes()) }

/// A whole text as a number, read as Qt does: with spaces around it, a sign, and 0x before hexadecimal ones.
pub(crate) fn integer(text: &[u8], base: u32) -> Option<i32> {
    let text = std::str::from_utf8(text).ok()?.trim_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r']);
    let (sign, digits) = match text.as_bytes().first()? {
        b'-' => (-1, &text[1..]),
        b'+' => (1, &text[1..]),
        _ => (1, text),
    };
    let digits = if base == 16 { digits.strip_prefix("0x").or(digits.strip_prefix("0X")).unwrap_or(digits) } else { digits };
    if !digits.starts_with(|first: char| first.is_digit(base)) {
        return None; // a second sign
    }
    i32::try_from(sign * i64::from_str_radix(digits, base).ok()?).ok()
}

/// A number somewhere in a text.
pub(crate) struct Number<'a> {
    pub start: usize,
    pub value: u32,
    /// Whether a word begins at the start.
    pub fresh: bool,
    pub rest: &'a [u8],
}

impl Number<'_> {
    /// Whether the word ends with the number.
    pub fn ends(&self) -> bool { !self.rest.first().is_some_and(|byte| is_word(*byte)) }
}

pub(crate) fn is_word(byte: u8) -> bool { byte.is_ascii_alphanumeric() || byte == b'_' }

/// All places with this text and that many digits after it. If there are more digits, they belong to the rest.
pub(crate) fn numbers<'a>(text: &'a [u8], before: &'a str, digits: RangeInclusive<usize>) -> impl Iterator<Item = Number<'a>> {
    (0..text.len()).filter_map(move |start| {
        let after = text[start..].strip_prefix(before.as_bytes())?;
        let count = after.iter().take(*digits.end()).take_while(|byte| byte.is_ascii_digit()).count();
        let value = after[..count].iter().fold(0, |value, digit| value * 10 + u32::from(digit - b'0'));
        digits.contains(&count).then(|| Number { start, value, fresh: start == 0 || !is_word(text[start - 1]), rest: &after[count..] })
    })
}
