// SPDX-FileCopyrightText: 2007-2014 Dominik Haumann <dhaumann@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How KDE writes sizes, such as 4.00 KiB. People can choose among three ways.
use crate::config::Config;
use crate::text::{QtTexts, separators};

/// In kdeglobals, a way is a number. Translators know it by this name.
const WAYS: [(&str, f64, [&str; 7]); 3] = [
    ("IECBinaryDialect", 1024., ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"]),
    ("JEDECBinaryDialect", 1024., ["B", "KB", "MB", "GB", "TB", "PB", "EB"]),
    ("MetricBinaryDialect", 1000., ["B", "kB", "MB", "GB", "TB", "PB", "EB"]),
];

pub struct Sizes {
    texts: QtTexts,
    way: usize,
    /// Before the digits after the comma, and between thousands
    signs: (String, String),
}

impl Sizes {
    /// `domain` is the library whose texts they are.
    pub fn new(domain: &str) -> Self {
        let way = Config::open("kdeglobals").get("Locale", "BinaryUnitDialect", 0i32);
        Self { texts: QtTexts::load(domain), way: way.try_into().ok().filter(|w| *w < WAYS.len()).unwrap_or(0), signs: separators() }
    }

    /// Whether it's too small for another unit
    pub fn is_in_bytes(&self, size: u64) -> bool { (size as f64) < WAYS[self.way].1 }

    /// With so many digits after the comma
    pub fn text(&self, size: u64, digits: usize) -> String {
        let (name, step, units) = WAYS[self.way];
        let (mut size, mut unit) = (size as f64, 0);
        while size >= step && unit < units.len() - 1 {
            size /= step;
            unit += 1;
        }
        // Qt makes 1.13 of 1.125, and Rust 1.12.
        let mut number = format!("{:.digits$}", size.next_up());
        // Never more than four digits before the comma
        if number.find('.').unwrap_or(number.len()) > 3 {
            number = format!("{}{}{}", &number[..1], self.signs.1, number[1..].replace('.', &self.signs.0));
        } else {
            number = number.replace('.', &self.signs.0);
        }
        self.texts.get(name, &format!("%1 {}", units[unit])).replace("%1", &number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways() {
        let text = |way, size, digits| Sizes { texts: QtTexts::default(), way, signs: (",".into(), ".".into()) }.text(size, digits);
        assert_eq!([text(0, 4096, 2), text(0, 1_048_575, 2), text(1, 4096, 1), text(2, 4096, 2), text(2, 999_999, 2)], ["4,00 KiB", "1.024,00 KiB", "4,0 KB", "4,10 kB", "1.000,00 kB"]);
        assert_eq!([text(0, 5 << 30, 1), text(0, u64::MAX, 0), text(0, 0, 0)], ["5,0 GiB", "16 EiB", "0 B"]);
        assert_eq!([text(0, 1152, 2), text(0, 1280, 1), text(0, 1408, 2)], ["1,13 KiB", "1,3 KiB", "1,38 KiB"]);
    }
}
