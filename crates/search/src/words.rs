// SPDX-FileCopyrightText: 2014-2015 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: The Qt Company Ltd.
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What somebody can search for in a text. KDE's programs take a question apart with Baloo and Qt, so the same words have
//! to come out here, letter for letter.
use crate::letters::LETTERS;
use crate::thai;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{canonical_combining_class, compose};

/// Longer words are cut.
const LONGEST: usize = 25;

/// The classes of Unicode's rules for the ends of words, in Qt's order
mod class {
    pub const LF: u8 = 2;
    pub const EXTEND: u8 = 4;
    pub const JOINER: u8 = 5;
    pub const FORMAT: u8 = 6;
    pub const REGION: u8 = 7;
    pub const KATAKANA: u8 = 8;
    pub const HEBREW: u8 = 9;
    pub const LETTER: u8 = 10;
    pub const QUOTE: u8 = 11;
    pub const NUMBER: u8 = 16;
    pub const SPACE: u8 = 18;
}

const STAY: u8 = 0;
const BREAK: u8 = 1;
/// It depends on what comes after it: any letter. With 2 it has to be the same as before.
const ANY: u8 = 3;

/// Whether a word can end between these two
#[rustfmt::skip]
const BREAKS: [[u8; 19]; 19] = [
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 0, 0, 3, 2, 3, 3, 1, 0, 0, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 0, 0, 3, 1, 3, 3, 1, 0, 0, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 0, 0, 2, 1, 2, 1, 2, 0, 0, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 0, 1, 1, 1, 1, 1, 0, 0, 1],
    [1, 1, 1, 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0],
];

#[derive(Clone, Copy)]
struct Letter(u32);

impl Letter {
    fn of(c: u32) -> Self { Self(LETTERS[LETTERS.partition_point(|row| row >> 11 <= c) - 1]) }

    fn class(self) -> u8 { (self.0 & 31) as u8 }

    fn is_picture(self) -> bool { self.0 & 1 << 5 != 0 }

    fn is_mark(self) -> bool { self.0 >> 6 & 3 == 2 }

    /// Never the first one of a word
    fn is_skipped(self) -> bool { self.0 >> 6 & 3 != 0 }

    /// 0 for what all scripts have, 1 for Thai, 2 for the others
    fn script(self) -> u32 { self.0 >> 8 & 3 }
}

/// Whether this looks like a text, by its first letters. Other files have many marks and symbols in them, and what can't
/// be printed. Every end of a line also counts as one of those.
pub fn is_text(start: &[u16]) -> bool { start.iter().filter(|c| Letter::of((**c).into()).0 & 1 << 10 != 0).count() < start.len() / 2 }

/// What is at one place between two letters
#[derive(Clone, Copy, Default)]
pub struct Place {
    pub can_break: bool,
    /// Something that is a word begins or ends here.
    pub starts: bool,
    pub ends: bool,
}

/// The letter at this place, and how long it is
fn letter(text: &[u16], at: usize) -> (u32, usize) {
    match (text[at], text.get(at + 1)) {
        (high @ 0xd800..0xdc00, Some(&low @ 0xdc00..0xe000)) => (0x10000 + ((u32::from(high) & 0x3ff) << 10) + (u32::from(low) & 0x3ff), 2),
        (one, _) => (one.into(), 1),
    }
}

fn is_invisible(class: u8) -> bool { matches!(class, class::EXTEND | class::JOINER | class::FORMAT) }

/// The rules of Unicode's annex 29, with Qt's changes. One more place than there are letters.
fn places(text: &[u16]) -> Vec<Place> {
    let mut all = vec![Place::default(); text.len() + 1];
    // Before the first letter there is always a break. `seen` is the last one, also if it was invisible.
    let (mut before, mut seen, mut in_word) = (class::LF, class::LF, false);
    let mut at = 0;
    while at < text.len() {
        let place = at;
        let (c, size) = letter(text, at);
        at += size;
        let letter_now = Letter::of(c);
        let mut now = letter_now.class();
        let mut action = BREAKS[usize::from(before)][usize::from(now)];
        match action {
            BREAK if seen == class::JOINER && letter_now.is_picture() => action = STAY,
            BREAK => {}
            STAY => {
                if is_invisible(now) {
                    seen = now;
                    continue;
                }
                if before == class::REGION {
                    // Flags are pairs.
                    now = 0;
                }
                if now == class::SPACE && seen != class::SPACE {
                    action = BREAK;
                }
            }
            _ => {
                let wants_any = action == ANY;
                action = if now == class::QUOTE && before == class::HEBREW { STAY } else { BREAK };
                let mut ahead = at;
                while ahead < text.len() {
                    let (c, size) = letter(text, ahead);
                    ahead += size;
                    let next = Letter::of(c).class();
                    if is_invisible(next) {
                        continue;
                    }
                    if next == before || wants_any && matches!(next, class::HEBREW | class::LETTER) {
                        (at, now, action) = (ahead, next, STAY);
                    }
                    break;
                }
            }
        }
        (before, seen) = (now, now);
        if action == BREAK {
            all[place].can_break = true;
            all[place].ends = in_word;
            in_word = matches!(now, class::KATAKANA | class::HEBREW | class::LETTER | class::NUMBER);
            all[place].starts = in_word;
        }
    }
    let end = all.len() - 1;
    all[end].ends = in_word;
    all[end].can_break = true;
    for (from, to) in thai_parts(text) {
        thai::words(&text[from..to], &mut all[from..=to]);
    }
    all
}

/// Thai has no spaces between words.
fn thai_parts(text: &[u16]) -> Vec<(usize, usize)> {
    let (mut parts, mut from, mut script) = (Vec::new(), 0, 0);
    let mut at = 0;
    while at < text.len() {
        let (c, size) = letter(text, at);
        let now = Letter::of(c);
        // Whatever all scripts have belongs to what was before it, or to the first one. Marks belong to their letter.
        if now.script() != 0 && now.script() != script {
            if script == 0 {
                script = now.script();
            } else if !now.is_mark() {
                if script == 1 {
                    parts.push((from, at));
                }
                (from, script) = (at, now.script());
            }
        }
        at += size;
    }
    if script == 1 {
        parts.push((from, text.len()));
    }
    parts
}

/// Without accents, and in small letters
fn plain(word: &[u16]) -> Vec<u16> {
    let apart = char::decode_utf16(word.iter().copied()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).nfkd();
    let mut small = Vec::with_capacity(word.len());
    for c in apart {
        // Qt does this for halves of letters, so nothing happens to those that need two.
        if u32::from(c) > 0xffff {
            small.extend_from_slice(c.encode_utf16(&mut [0; 2]));
        } else if !Letter::of(c.into()).is_mark() {
            let mut lower = c.to_lowercase();
            // One letter stays one letter.
            let lower = lower.next().filter(|_| lower.next().is_none()).unwrap_or(c);
            small.extend_from_slice(lower.encode_utf16(&mut [0; 2]));
        }
    }
    let apart: String = char::decode_utf16(small).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).nfkd().collect();
    together(&apart.encode_utf16().collect::<Vec<_>>())
}

/// Puts letters and what belongs to them together again. After one that needs two halves, Qt goes on one half too late. KDE's
/// programs make their words like that when people search, so ours have to be the same.
fn together(all: &[u16]) -> Vec<u16> {
    let (mut out, mut at) = (Vec::with_capacity(all.len()), 0);
    // Where the last letter is, and whether something came after it
    let (mut start, mut last): (Option<(usize, char)>, _) = (None, 0);
    while let Some(c) = char::decode_utf16(all[at..].iter().copied()).next() {
        let half = all[at];
        at += c.as_ref().map_or(1, |c| c.len_utf16());
        let Ok(c) = c else {
            start = None;
            out.push(half);
            continue;
        };
        let class = canonical_combining_class(c);
        if let Some((place, letter)) = start && (out.len() == place + letter.len_utf16() || class > last) && let Some(whole) = compose(letter, c) {
            whole.encode_utf16(&mut out[place..]);
            start = Some((place, whole));
            if c.len_utf16() == 2 && at < all.len() {
                // This one it doesn't look at.
                out.push(all[at]);
                at += 1;
            }
            continue;
        }
        if class == 0 {
            start = Some((out.len(), c));
        }
        last = class;
        out.extend_from_slice(c.encode_utf16(&mut [0; 2]));
    }
    out
}

/// All words of a text, in their order
pub fn words(text: &str) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    each_word(text, |word| all.push(word));
    all
}

/// The same one by one, for long texts
pub fn each_word(text: &str, mut each: impl FnMut(Vec<u8>)) {
    let text: Vec<u16> = text.encode_utf16().collect();
    let places = places(&text);
    let skipped = |at: usize| Letter::of(text[at].into()).is_skipped();
    let underscore = |from: usize| text.iter().skip(from).position(|&c| c == u16::from(b'_')).map_or(text.len(), |n| from + n);
    let (mut start, mut end, mut next) = (0, 0, underscore(0));
    while end < text.len() {
        end += 1;
        while end < text.len() && !places[end].can_break {
            end += 1;
        }
        while start < end && skipped(start) {
            start += 1;
        }
        if start == end {
            continue;
        }
        // A word ends or begins. Most letters of Chinese and Japanese do neither.
        let mut is_whole = places[end].can_break && (places[end].starts || places[end].ends);
        if next < end {
            end = next.max(start);
            next = underscore(end + 1);
            is_whole = true;
        }
        if is_whole || end == text.len() || skipped(end) {
            let word = plain(&text[start..end]);
            let word = &word[..word.len().min(LONGEST)];
            if !word.is_empty() {
                // Half a letter at the end is left out.
                each(char::decode_utf16(word.iter().copied()).flatten().collect::<String>().into_bytes());
            }
            start = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_or_not() {
        let is_text = |text: &str| is_text(&text.encode_utf16().collect::<Vec<_>>());
        assert!(is_text("ab") && is_text("a\nb\n12") && is_text("日本") && is_text("... ,,"));
        // For KDE, the ends of lines aren't text, so short ones are too many.
        assert!(!is_text("a\nb\n1"));
        assert!(!is_text("") && !is_text("a") && !is_text("a\n") && !is_text("a\nb\n") && !is_text("+a") && !is_text("🐈cat") && is_text("🐈 cat"));
    }

    fn all(text: &str) -> Vec<String> { words(text).into_iter().map(|w| String::from_utf8(w).unwrap()).collect() }

    #[test]
    fn names_of_files() {
        assert_eq!(all("Rechnung_2024-März (Kopie).PDF"), ["rechnung", "2024", "marz", "kopie", "pdf"]);
        assert_eq!(all("don't.stop 3.14 1,000"), ["don't", "stop", "3.14", "1,000"]);
        assert_eq!(all("__a__b_"), ["a", "b"]);
        assert_eq!(all("...  "), Vec::<String>::new());
        assert_eq!(all(""), Vec::<String>::new());
    }

    #[test]
    fn long_words_are_cut() {
        assert_eq!(all(&"ä".repeat(40)), ["a".repeat(25)]);
        assert_eq!(all(&"𐐀".repeat(13)), ["𐐀".repeat(12)]);
    }

    #[test]
    fn other_scripts() {
        assert_eq!(all("ﬁne Ⅳ"), ["fine", "iv"]);
        assert_eq!(all("Ελλάδα Москва"), ["ελλαδα", "москва"]);
        assert_eq!(all("東京a"), ["東京", "a"]);
    }
}
