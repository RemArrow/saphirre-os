// SPDX-FileCopyrightText: 2025 Stefan Brüns <stefan.bruens@rwth-aachen.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tables as text. What stands between two fields, and how a line ends, the first lines have to show. All that matters are
//! plain letters, so this goes through bytes. Where KDE's never comes to an end, because a quote is never closed, ours
//! goes on as if it was closed at the end of the file.
use super::found::{Found, Stop, kind, property};
use super::text;

const QUOTE: u8 = b'"';
/// What can stand between two fields
const BETWEEN: [u8; 3] = *b",;\t";

fn find(bytes: &[u8], what: &[u8], from: usize) -> Option<usize> { bytes.get(from..)?.windows(what.len()).position(|w| w == what).map(|at| at + from) }

fn find_byte(bytes: &[u8], what: impl Fn(u8) -> bool, from: usize) -> usize { bytes[from.min(bytes.len())..].iter().position(|b| what(*b)).map_or(bytes.len(), |at| at + from) }

/// Where a text in quotes ends that begins before `from`. Two quotes stand for one in the text.
fn closing(bytes: &[u8], mut from: usize) -> usize {
    loop {
        let at = find_byte(bytes, |b| b == QUOTE, from);
        if bytes.get(at + 1) != Some(&QUOTE) {
            return at;
        }
        from = at + 2;
    }
}

/// What comes after the first line, how it ends, and how often there is each of what can stand between two fields
fn first_line(bytes: &[u8]) -> (&[u8], &'static [u8], [usize; 3]) {
    let (mut at, mut counts) = (0, [0; 3]);
    while at < bytes.len() {
        let end = find_byte(bytes, |b| matches!(b, QUOTE | b'\r' | b'\n'), at);
        for (count, what) in counts.iter_mut().zip(BETWEEN) {
            *count += bytes[at..end].iter().filter(|b| **b == what).count();
        }
        match bytes.get(end) {
            Some(&QUOTE) => at = closing(bytes, end + 1) + 1,
            Some(b'\r') if bytes.get(end + 1) == Some(&b'\n') => return (&bytes[end + 2..], b"\r\n", counts),
            Some(b'\r') => return (&bytes[end + 1..], b"\r", counts),
            Some(_) => return (&bytes[end + 1..], b"\n", counts),
            None => break,
        }
    }
    (&[], b"\n", counts)
}

/// What stands between two fields, and how a line ends
fn style(bytes: &[u8]) -> (u8, &'static [u8]) {
    let (mut rest, end, [mut commas, mut semicolons, mut tabs]) = first_line(bytes);
    for _ in 0..10 {
        if rest.is_empty() {
            break;
        }
        let (next, _, now) = first_line(rest);
        // What is as often in the next line, too, is the one.
        let is_new = [now[0] != commas, now[1] != semicolons, now[2] != tabs];
        let only = [commas > 0, semicolons > 0, tabs > 0];
        if is_new[1] && is_new[2] && only[0] || only == [true, false, false] {
            return (b',', end);
        } else if is_new[0] && is_new[2] && only[1] || only == [false, true, false] {
            return (b';', end);
        } else if only == [false, false, true] {
            return (b'\t', end);
        }
        (rest, [commas, semicolons, tabs]) = (next, now);
    }
    let most = if semicolons > commas && semicolons > tabs { b';' } else if tabs > commas && tabs > semicolons { b'\t' } else { b',' };
    (most, end)
}

pub fn read(bytes: &[u8]) -> Result<Found, Stop> {
    let mut found = Found::default();
    found.kind(kind::DOCUMENT);
    found.kind(kind::SPREADSHEET);
    let decoded = text::decode(bytes)?;
    if !decoded.is_text() {
        return Ok(found);
    }
    let text = &*decoded.text;
    let bytes = text.as_bytes();
    let (between, end) = style(&bytes[..decoded.start]);
    let (mut at, mut line, mut rows) = (0, 0, 1);
    while at < bytes.len() {
        if line <= at {
            line = find(bytes, end, at).unwrap_or(bytes.len());
        }
        if bytes[at] == QUOTE {
            let last = closing(bytes, at + 1);
            found.text(&text[at + 1..last].replace("\"\"", "\""))?;
            at = last + 1;
        } else {
            let last = find_byte(&bytes[..line], |b| b == between, at + 1);
            found.text(&text[at..last])?;
            at = last;
        }
        let rest = text.get(at..).unwrap_or_default();
        if rest.as_bytes().starts_with(end) {
            at += end.len();
            rows += i64::from(at < bytes.len());
        } else {
            // There can be anything after the second quote. The first letter of that is lost.
            let letter = rest.chars().next().map_or(1, char::len_utf8);
            if letter > 3 {
                return Err(Stop::Theirs);
            }
            at += letter;
        }
    }
    found.count(property::LINES, rows)?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::super::found::tests::show;
    use super::*;

    fn words(text: &str) -> String { read(text.as_bytes()).map(|f| show(f).0).unwrap() }

    #[test]
    fn styles() {
        for (text, is) in [
            ("a,b\n1,2\n", (b',', "\n")), ("a;b\r\n1,5;2\r\n", (b';', "\r\n")), ("a\tb\rc\td", (b'\t', "\r")), ("", (b',', "\n")), ("a", (b',', "\n")),
            ("a,b;c\n1,2;3;4\n", (b';', "\n")), ("\"a\nb;;;\",c\r\n1,2", (b',', "\r\n")), ("\"a\"\"\n\";b\r;", (b';', "\r")), ("a,\"b", (b',', "\n")), ("\"a\",\"b\n;;;", (b',', "\n")),
        ] {
            assert_eq!(style(text.as_bytes()), (is.0, is.1.as_bytes()), "{text:?}");
        }
    }

    #[test]
    fn fields() {
        assert_eq!(words("one,two\nthree,\"four \"\"five\"\" \nsix\"\n"), "T5, T6, X20-2, five 5, four 4, one 1, six 6, three 3, two 2");
        assert_eq!(words("one,two\nthree,\"never closed\nsix,"), "T5, T6, X20-2, closed 5, never 4, one 1, six 6, three 3, two 2");
        assert_eq!(words("a,b\n\n\n,c"), "T5, T6, X20-4, a 1, b 2, c 3");
        assert_eq!(words("\"a\"ä,b\n\"c\""), "T5, T6, X20-2, a 1, b 2, c 3");
        assert_eq!(words("\"a"), "T5, T6, X20-1, a 1");
        assert_eq!(read("\"a\"🐈,b,c,d,e".as_bytes()).err(), Some(Stop::Theirs));
        assert_eq!(words("🐈🐈🐈"), "T5, T6");
    }
}
