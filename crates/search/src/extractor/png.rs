// SPDX-FileCopyrightText: 2022 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pictures in PNG, like every screenshot: how large they are, and the plain notes in them. KDE's program looks at those
//! with notes from a camera, with colours of their own, and with anything that isn't in the first version of PNG.
use super::found::{Found, Stop, kind, property};
use flate2::Crc;
use std::fs::File;
use std::os::unix::fs::FileExt;

/// Nobody needs more parts. The picture itself can be in many.
const MOST: usize = 1 << 20;
/// Parts that say nothing about the picture that anybody could look for, and how long they can be
const QUIET: [(&[u8; 4], u32); 10] = [(b"PLTE", 768), (b"tRNS", 256), (b"cHRM", 32), (b"gAMA", 4), (b"sRGB", 1), (b"sBIT", 4), (b"bKGD", 6), (b"hIST", 512), (b"pHYs", 9), (b"tIME", 7)];
const NOTES: [(&str, u32); 5] = [("Title", property::TITLE), ("Author", property::AUTHOR), ("Copyright", property::COPYRIGHT), ("Software", property::PROGRAM), ("Comment", property::COMMENT)];

fn need(is_so: bool) -> Result<(), Stop> { if is_so { Ok(()) } else { Err(Stop::Theirs) } }

/// Qt puts all notes into one text and takes them out again, so only simple ones come back as they were.
fn note(bytes: &[u8]) -> Result<(u32, &str), Stop> {
    let at = bytes.iter().position(|b| *b == 0).ok_or(Stop::Theirs)?;
    let [name, text] = [&bytes[..at], &bytes[at + 1..]].map(|part| str::from_utf8(part).unwrap_or_default());
    let is_simple = text.bytes().all(|b| b.is_ascii_alphanumeric() || b" ./-_,()+@".contains(&b)) && !text.contains("  ") && text.trim() == text && !text.is_empty();
    let property = NOTES.iter().find(|(known, _)| *known == name).filter(|_| is_simple);
    property.map(|(_, property)| (*property, text)).ok_or(Stop::Theirs)
}

pub fn read(file: &File) -> Result<Found, Stop> {
    let mut found = Found::default();
    found.kind(kind::IMAGE);
    let part = |at: u64, size: usize| -> Result<Vec<u8>, Stop> {
        let mut bytes = vec![0; size];
        file.read_exact_at(&mut bytes, at)?;
        Ok(bytes)
    };
    need(part(0, 8)? == b"\x89PNG\r\n\x1a\n")?;
    let (mut at, mut has_picture, mut known) = (8, false, Vec::new());
    for i in 0..MOST {
        let head = part(at, 8)?;
        let (Some(size), Some(name)) = (head.first_chunk().map(|b| u32::from_be_bytes(*b)), head.last_chunk::<4>()) else { return Err(Stop::Theirs) };
        let next = at + 12 + u64::from(size);
        need((name == b"IHDR") == (i == 0) && size < 1 << 31)?;
        if name == b"IDAT" {
            has_picture = true;
            // Nobody looks at the picture itself, only whether it's there.
            part(next - 1, 1)?;
            at = next;
            continue;
        }
        need(size <= if name == b"tEXt" { 1 << 12 } else { 768 })?;
        let rest = part(at + 8, size as usize + 4)?;
        let (bytes, sum) = rest.split_at(size as usize);
        let mut crc = Crc::new();
        crc.update(name);
        crc.update(bytes);
        need(crc.sum().to_be_bytes() == *sum)?;
        match name {
            b"IHDR" => {
                need(size == 13)?;
                for (at, property) in [(4, property::HEIGHT), (0, property::WIDTH)] {
                    let length = bytes[at..].first_chunk().map_or(0, |b| u32::from_be_bytes(*b));
                    // Neither of the libraries believes in larger ones.
                    need((1..=1_000_000).contains(&length))?;
                    found.count(property, length)?;
                }
                let is_known = matches!((bytes[9], bytes[8]), (0, 1 | 2 | 4 | 8 | 16) | (2 | 4 | 6, 8 | 16) | (3, 1 | 2 | 4 | 8));
                need(is_known && bytes[10..12] == [0, 0] && bytes[12] < 2)?;
            }
            b"tEXt" => {
                let (property, text) = note(bytes)?;
                // Notes after the picture are read by some and not by others.
                need(!has_picture && !known.contains(&property))?;
                known.push(property);
                found.say(property, text)?;
            }
            b"IEND" => return need(has_picture && size == 0).map(|()| found),
            _ => need(QUIET.iter().any(|(known, most)| *known == name && size <= *most))?,
        }
        at = next;
    }
    Err(Stop::Theirs)
}

#[cfg(test)]
mod tests {
    use super::super::found::tests::show;
    use super::super::zip::tests::file;
    use super::*;

    type Part<'a> = (&'a [u8; 4], &'a [u8]);

    fn png(parts: &[Part]) -> Vec<u8> {
        let mut all = b"\x89PNG\r\n\x1a\n".to_vec();
        for (name, bytes) in parts {
            let mut crc = Crc::new();
            crc.update(*name);
            crc.update(bytes);
            all.extend([&(bytes.len() as u32).to_be_bytes()[..], *name, bytes, &crc.sum().to_be_bytes()].concat());
        }
        all
    }

    #[test]
    fn parts() {
        let head = [0, 0, 1, 0, 0, 0, 0, 5, 8, 6, 0, 0, 0];
        let ask = |parts: &[Part]| read(&file(&png(parts))).map(|f| show(f).1);
        let (first, picture, last): (Part, Part, Part) = ((b"IHDR", &head), (b"IDAT", b"xx"), (b"IEND", b""));
        assert_eq!(ask(&[first, (b"gAMA", b"1234"), (b"tEXt", b"Software\0gnome-screenshot 3.1"), picture, picture, (b"tIME", b"1234567"), last]), Ok(r#"{"17":"gnome-screenshot 3.1","26":256,"27":5,"M":"a/b"}"#.into()));
        for odd in [
            &[first, last][..], &[first, picture], &[picture, last], &[first, first, picture, last], &[first, (b"eXIf", b"x"), picture, last], &[first, (b"iCCP", b"x"), picture, last], &[first, (b"tEXt", b"Software\0a: b"), picture, last],
            &[first, (b"tEXt", b"Description\0a"), picture, last], &[first, (b"tEXt", b"Title"), picture, last], &[first, picture, (b"tEXt", b"Title\0a"), last], &[first, (b"tEXt", b"Title\0a"), (b"tEXt", b"Title\0b"), picture, last],
            &[(b"IHDR", &[0; 13]), picture, last], &[(b"IHDR", b""), picture, last], &[first, (b"PLTE", &[0; 769]), picture, last],
        ] {
            assert_eq!(ask(odd), Err(Stop::Theirs), "{odd:?}");
        }
        let good = png(&[first, (b"tEXt", b"Title\0a"), picture, last]);
        for end in 0..good.len() {
            assert_eq!(read(&file(&good[..end])).err(), Some(Stop::Theirs), "{end}");
        }
    }
}
