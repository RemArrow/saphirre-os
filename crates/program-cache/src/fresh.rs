// SPDX-FileCopyrightText: 2005-2009 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! Whether the file is still good. Its beginning says which folders and lists it was made from, and when they were changed.
use crate::cache::{VERSION, lists};
use crate::places::{Places, newest, stamp};

/// The file as far as it hasn't been read. Nothing in it can be trusted.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (bytes, left) = self.0.split_first_chunk()?;
        self.0 = left;
        Some(*bytes)
    }

    fn number(&mut self) -> Option<i32> { self.bytes().map(i32::from_be_bytes) }

    fn long(&mut self) -> Option<i64> { self.bytes().map(i64::from_be_bytes) }

    fn text(&mut self) -> Option<String> {
        // Below zero is no text at all.
        let length = usize::try_from(self.number()?).unwrap_or_default();
        let (text, left) = self.0.split_at_checked(length)?;
        self.0 = left;
        Some(String::from_utf16_lossy(&text.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()))
    }

    /// Names, and then the time of each
    fn stamps(&mut self) -> Option<Vec<(String, i64)>> {
        let count = self.number()?;
        let names = (0..count).map(|_| self.text()).collect::<Option<Vec<_>>>()?;
        names.into_iter().map(|n| Some((n, self.long()?))).collect()
    }
}

/// Nothing if the file is broken, or from another time
fn read(bytes: &[u8]) -> Option<[Vec<(String, i64)>; 2]> {
    let mut reader = Reader(bytes);
    if reader.number()? < VERSION {
        return None;
    }
    while reader.number()? != 0 {
        reader.number()?;
    }
    reader.text()?;
    reader.long().filter(|t| *t != 0)?;
    reader.text()?;
    reader.number()?;
    Some([reader.stamps()?, reader.stamps()?])
}

/// KDE's programs decide the same.
pub fn is_good(bytes: &[u8], places: &Places) -> bool {
    let Some([folders, files]) = read(bytes) else { return false };
    let mut lists = lists(places);
    lists.sort_by_cached_key(|f| f.encode_utf16().collect::<Vec<_>>());
    files.iter().map(|(f, _)| f).eq(&lists) && folders.iter().all(|(f, t)| newest(f) <= *t) && files.iter().all(|(f, t)| stamp(f).is_some_and(|s| s <= *t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::out::Out;

    #[test]
    fn beginnings() {
        let mut out = Out::default();
        [VERSION, 6, 0, 0].iter().for_each(|n| out.number(*n));
        out.text("/a:/b");
        out.long(5);
        out.text("de");
        out.number(0);
        out.count(1);
        out.text("/a/\u{e4}");
        out.long(7);
        out.count(0);
        let wanted = [vec![("/a/\u{e4}".to_owned(), 7)], vec![]];
        assert_eq!(read(&out.0), Some(wanted));
        assert!((0..out.0.len()).all(|n| read(&out.0[..n]).is_none()));
        // Numbers that are too big, or below zero, don't do anything.
        for at in 0..out.0.len() {
            for new in [0, 0x7f, 0xff] {
                let mut bytes = out.0.clone();
                bytes[at] = new;
                read(&bytes);
            }
        }
    }
}
