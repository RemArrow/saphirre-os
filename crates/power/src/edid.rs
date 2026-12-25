// SPDX-FileCopyrightText: 2008 Red Hat, Inc.
// SPDX-FileCopyrightText: 2008 Richard Hughes <richard@hughsie.com>
// SPDX-FileCopyrightText: 2012 Alejandro Fiestas Olivares <afiestas@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a screen says about itself: who made it, and what it's called.
use std::fs;

const MAKERS: &str = "/usr/share/hwdata/pnp.ids";
const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// base64, as the compositor sends and wants it
pub fn encode(data: &[u8]) -> String {
    let mut text = String::new();
    for part in data.chunks(3) {
        let bits = part.iter().chain(&[0, 0]).take(3).fold(0, |all, b| all << 8 | usize::from(*b));
        text.extend((0..4).map(|i| if i <= part.len() { char::from(DIGITS[bits >> (18 - 6 * i) & 63]) } else { '=' }));
    }
    text
}

pub fn decode(text: &str) -> Vec<u8> {
    let (mut data, mut bits, mut count) = (Vec::new(), 0u32, 0);
    for digit in text.bytes().map_while(|b| DIGITS.iter().position(|d| *d == b)) {
        (bits, count) = (bits << 6 | digit as u32, count + 6);
        if count >= 8 {
            count -= 8;
            data.push((bits >> count) as u8);
        }
    }
    data
}

fn simplified(text: &str) -> String { text.split_whitespace().collect::<Vec<_>>().join(" ") }

/// The maker and the name, if the screen has them.
pub fn read(data: &[u8]) -> [Option<String>; 2] { read_with(data, &fs::read(MAKERS).map(|f| String::from_utf8_lossy(&f).into_owned()).unwrap_or_default()) }

fn read_with(data: &[u8], makers: &str) -> [Option<String>; 2] {
    if data.len() < 128 || data[..2] != [0, 0xff] {
        return [None, None];
    }
    // Three letters of five bits each
    let id = u16::from_be_bytes([data[8], data[9]]);
    let letters: String = [10, 5, 0].map(|by| char::from(b'A' - 1 + (id >> by & 31) as u8)).iter().collect();
    let maker = makers.lines().find_map(|l| l.strip_prefix(&*letters)?.strip_prefix('\t').map(simplified));
    // Four blocks. The last one with a name counts.
    let blocks = data[54..126].chunks(18).rev().filter(|b| b[0] == 0 && b[2] == 0 && b[3] == 0xfc);
    let name = blocks.map(|b| {
        let text: String = b[5..].iter().map(|b| char::from(*b)).collect();
        simplified(&text).chars().map(|c| if c.is_control() { '-' } else { c }).collect::<String>()
    });
    [maker.filter(|m| !m.is_empty()), name.into_iter().find(|n| !n.is_empty())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        for (data, text) in [("", ""), ("a", "YQ=="), ("ab", "YWI="), ("abc", "YWJj"), ("abcd", "YWJjZA==")] {
            assert_eq!((encode(data.as_bytes()), decode(text)), (text.to_owned(), data.as_bytes().to_vec()));
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(decode(&encode(&all)), all);
    }

    #[test]
    fn a_screen() {
        let mut data = [0; 128];
        data[1] = 0xff;
        // D, E and L
        data[8..10].copy_from_slice(&(4u16 << 10 | 5 << 5 | 12).to_be_bytes());
        data[72..90].copy_from_slice(b"\0\0\0\xfc\0DELL  U2720Q\n");
        assert_eq!(read_with(&data, "ACR\tAcer\nDEL\tDell  Inc.\n"), [Some("Dell Inc.".into()), Some("DELL U2720Q".into())]);
        assert_eq!(read_with(&data, ""), [None, Some("DELL U2720Q".into())]);
        assert_eq!(read_with(&data[..100], ""), [None, None]);
    }
}
