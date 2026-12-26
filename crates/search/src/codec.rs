// SPDX-FileCopyrightText: 2011 The LevelDB Authors
// SPDX-FileCopyrightText: 2014-2015 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How lists look inside of the index. KDE's programs read them, too, so each byte counts.

/// The files that a word is in, by their numbers
pub fn ids(list: &[u64]) -> Vec<u8> { list.iter().flat_map(|id| id.to_ne_bytes()).collect() }

/// Nothing if it is broken
pub fn read_ids(bytes: &[u8]) -> Vec<u64> {
    let (all, rest) = bytes.as_chunks();
    if rest.is_empty() { all.iter().map(|b| u64::from_ne_bytes(*b)).collect() } else { Vec::new() }
}

/// The words of one file. One that begins with the whole word before it only has the rest. `list` isn't empty.
pub fn words(list: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(list.iter().map(|w| w.len() + 1).sum());
    let mut before: Option<&[u8]> = None;
    for word in list {
        match before.and_then(|b| word.strip_prefix(b)) {
            Some(rest) => {
                bytes.extend_from_slice(rest);
                bytes.push(1);
            }
            None => {
                bytes.extend_from_slice(word);
                bytes.push(0);
            }
        }
        before = Some(word);
    }
    bytes
}

pub fn read_words(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut all: Vec<Vec<u8>> = Vec::new();
    for part in bytes.split_inclusive(|b| *b <= 1) {
        let mut word = match (part.last(), all.last()) {
            (Some(0), _) => Vec::new(),
            (Some(1), Some(before)) => before.clone(),
            // Broken from here on
            _ => break,
        };
        word.extend_from_slice(&part[..part.len() - 1]);
        all.push(word);
    }
    all
}

fn number(bytes: &mut Vec<u8>, mut n: u32) {
    while n >= 128 {
        bytes.push(n as u8 | 128);
        n >>= 7;
    }
    bytes.push(n as u8);
}

fn read_number(bytes: &mut &[u8]) -> Option<u32> {
    let mut n = 0;
    for shift in (0..=28).step_by(7) {
        let (byte, rest) = bytes.split_first()?;
        *bytes = rest;
        n |= u32::from(byte & 127) << shift;
        if byte & 128 == 0 {
            return Some(n);
        }
    }
    None
}

/// Where a word is in the texts of files. Each place is written as how far it is from the one before.
pub fn places(list: &[(u64, Vec<u32>)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (id, places) in list {
        bytes.extend_from_slice(&id.to_ne_bytes());
        number(&mut bytes, places.len() as u32);
        let mut before = 0;
        for place in places {
            number(&mut bytes, place.wrapping_sub(before));
            before = *place;
        }
    }
    bytes
}

/// Nothing if it is broken
pub fn read_places(mut bytes: &[u8]) -> Vec<(u64, Vec<u32>)> {
    let mut all = Vec::new();
    while !bytes.is_empty() {
        let mut one = || {
            let (id, rest) = bytes.split_first_chunk()?;
            bytes = rest;
            let count = read_number(&mut bytes)?;
            let mut place = 0u32;
            let places = (0..count).map(|_| {
                place = place.wrapping_add(read_number(&mut bytes)?);
                Some(place)
            });
            Some((u64::from_ne_bytes(*id), places.collect::<Option<_>>()?))
        };
        let Some(next) = one() else { return Vec::new() };
        all.push(next);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_there_and_back() {
        let list: Vec<Vec<u8>> = ["Fa", "Fab", "Fabc", "Fb", "Mtext"].map(|w| w.as_bytes().to_vec()).into();
        let bytes = words(&list);
        assert_eq!(bytes, b"Fa\0b\x01c\x01Fb\0Mtext\0");
        assert_eq!(read_words(&bytes), list);
        // What comes after the break is lost, not what was before it.
        assert_eq!(read_words(b"Fa\0b\x01rest"), list[..2]);
        assert_eq!(read_words(b"\x01a\0"), Vec::<Vec<u8>>::new());
    }

    #[test]
    fn places_there_and_back() {
        let list = vec![(7, vec![1, 2, 130, 40_000, 3_000_000_000]), (1 << 40, vec![5])];
        let bytes = places(&list);
        assert_eq!(bytes[8..13], [5, 1, 1, 0x80, 1]);
        assert_eq!(read_places(&bytes), list);
        assert_eq!(read_places(&bytes[..bytes.len() - 1]), []);
        assert_eq!(read_places(&[0; 5]), []);
    }

    #[test]
    fn numbers_of_files() {
        assert_eq!(read_ids(&ids(&[1, u64::MAX])), [1, u64::MAX]);
        assert_eq!(read_ids(&[0; 9]), Vec::<u64>::new());
    }
}
