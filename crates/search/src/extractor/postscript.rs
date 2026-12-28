// SPDX-FileCopyrightText: 2018 Stefan Brüns <stefan.bruens@rwth-aachen.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The comments at the beginning of PostScript: title, pages and date. The rest is a program for printers.
use super::found::{Found, Stop, kind, property, whole};
use super::dates;

/// Without the brackets around it
fn inner(text: &str) -> &str { if text.starts_with('(') && text.ends_with(')') { text.get(1..text.len() - 1).unwrap_or_default() } else { text } }

/// Also says whether the comments ended somewhere in `bytes`. If not, more of the file could have some.
pub fn read(bytes: &[u8], kind: &str) -> Result<(Found, bool), Stop> {
    let mut found = Found::default();
    found.kind(if kind == "application/postscript" { kind::DOCUMENT } else { kind::IMAGE });
    if [&b"\xef\xbb\xbf"[..], b"\xfe\xff", b"\xff\xfe", b"\0\0\xfe\xff"].iter().any(|mark| bytes.starts_with(mark)) {
        return Err(Stop::Theirs);
    }
    for line in bytes.split(|b| *b == b'\n').filter(|l| l.starts_with(b"%%")) {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let value = |tag: &str| line.strip_prefix(tag.as_bytes()).map(|v| str::from_utf8(v).map_err(|_| Stop::Theirs)).transpose();
        if let Some(pages) = value("%%Pages:")? {
            if let Some(pages) = whole(pages) {
                found.count(property::PAGES, pages)?;
            }
        } else if let Some(title) = value("%%Title:")? {
            let title = inner(title.trim());
            if !title.is_empty() {
                found.say(property::TITLE, title)?;
            }
        } else if let Some(date) = value("%%CreationDate:")? {
            let date = inner(date.trim()).trim();
            found.add(property::CREATED, if date.starts_with("D:") && date.encode_utf16().count() >= 23 { dates::of_pdf(date)? } else { dates::of_c(date)? })?;
        } else if line.starts_with(b"%%EndComments") {
            return Ok((found, true));
        }
    }
    Ok((found, false))
}

#[cfg(test)]
mod tests {
    use super::super::found::tests::show;
    use super::*;

    #[test]
    fn comments() {
        let about = |text: &[u8]| read(text, "application/postscript").map(|(f, is_done)| (show(f).1, is_done));
        let text = b"%!PS-Adobe-3.0\n%%Pages: 3 \r\n%%Pages: (atend)\n%%Title: (A (large) t\xc3\xaftle)\n%%Other: \xff\n%%EndComments\n%%Pages: 4\n";
        assert_eq!(about(text), Ok((r#"{"15":"A (large) tïtle","18":3,"M":"a/b"}"#.into(), true)));
        assert_eq!(about(b"%!\n%%Title: ()\n%%Title:(\nnothing\n%%Pages: -2"), Ok((r#"{"15":"(","18":-2,"M":"a/b"}"#.into(), false)));
        assert_eq!([about(b"%%Title: \xff"), about(b"%%CreationDate: soon"), about(b"\xef\xbb\xbf%!")], [const { Err(Stop::Theirs) }; 3]);
    }
}
