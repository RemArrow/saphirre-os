// SPDX-FileCopyrightText: 2015 Martin Flöser <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a display says about itself (EDID). It comes through the cable, so it can be anything: cut off, damaged, or made
//! up by someone who wishes us ill.
//!
//! The first block of 128 bytes says the most. More of them can follow, of two kinds that matter here: CTA-861, which
//! televisions brought along, and DisplayID. Everything is read the way the library libdisplay-info 0.4 does it, which
//! KWin used for this, and that includes which mistakes of a display are overlooked.

use facet_color::{Xy, is_real};

const BLOCK: usize = 128;
const HEADER: [u8; 8] = [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0];
/// The first block ends with four of these, 18 bytes each. One is either a mode with exact timings or a note.
const ENTRIES: [usize; 4] = [54, 72, 90, 108];
const NAME: u8 = 0xfc;
const RANGES: u8 = 0xfd;
const TEXT: u8 = 0xfe;
const SERIAL: u8 = 0xff;

/// Red, green, blue and white.
pub type Colors = [Xy; 4];

#[derive(Clone, Copy, Debug)]
pub enum Gamut {
    /// The display doesn't say.
    Unknown,
    Real(Colors),
    /// The display says something that no display can do.
    Impossible(Colors),
}

impl Gamut {
    fn of(colors: Colors) -> Self {
        let [red, green, blue, white] = colors;
        if is_real(red, green, blue, white) { Self::Real(colors) } else { Self::Impossible(colors) }
    }
}

/// In candela per square meter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Brightness {
    pub darkest: f64,
    pub brightest: Option<f64>,
    /// What the whole picture can be at once.
    pub average: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Facts {
    /// In millimeters, 0 if the display doesn't know.
    pub size: (i32, i32),
    /// The three letters of the manufacturer.
    pub code: [u8; 3],
    /// Some text about the manufacturer, or the three letters.
    pub maker: Vec<u8>,
    pub name: Vec<u8>,
    pub serial: Vec<u8>,
    /// Tells displays apart, unless there are two with the same EDID.
    pub identifier: Vec<u8>,
    /// For pictures that don't say which colors they mean.
    pub default_gamut: Gamut,
    /// What the display can show. If that is impossible, the other one is better than nothing.
    pub gamut: Gamut,
    pub brightness: Brightness,
    /// Understands the brightness curve of HDR (PQ).
    pub pq: bool,
    pub bt2020: bool,
    /// The slowest refresh rate in Hertz, if the display names one.
    pub slowest: Option<u32>,
    pub native: Option<(i32, i32)>,
}

fn word(bytes: &[u8], at: usize) -> u16 { u16::from_le_bytes([bytes[at], bytes[at + 1]]) }

fn adds_up(bytes: &[u8]) -> bool { bytes.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte)) == 0 }

/// Without the spaces around it, the way Qt does it.
fn trimmed(text: &[u8]) -> &[u8] {
    let is_space = |byte: &u8| matches!(byte, 9..=13 | b' ');
    let Some(start) = text.iter().position(|byte| !is_space(byte)) else { return &[] };
    let end = text.iter().rposition(|byte| !is_space(byte)).map_or(start, |last| last + 1);
    &text[start..end]
}

/// Nothing if this isn't an EDID, or if its first block is damaged.
pub fn read(data: &[u8]) -> Option<Facts> {
    let first: &[u8; BLOCK] = data.first_chunk()?;
    if first[..8] != HEADER || first[18] != 1 || !adds_up(first) {
        return None;
    }
    let base = Base(first);
    // Whatever doesn't fill a block is of no use, and neither is what the first block doesn't know about.
    let more: Vec<&[u8; BLOCK]> = data[BLOCK..].as_chunks().0.iter().take(first[126].into()).collect();
    let notes = notes(&more);
    let note = |kind: u8| notes.iter().find(|note| note[0] == kind && note.len() > 2);

    let code = base.code();
    let number = u32::from_le_bytes([first[12], first[13], first[14], first[15]]);
    let mut serial = base.text(SERIAL).to_vec();
    if serial.is_empty() && number != 0 {
        serial = number.to_string().into_bytes();
    }
    let light = note(LIGHT);
    let colors = note(COLORS);
    Some(Facts {
        size: base.size(),
        code,
        maker: base.maker().unwrap_or(&code).to_vec(),
        name: base.text(NAME).to_vec(),
        serial,
        identifier: base.identifier(number),
        default_gamut: base.default_gamut(),
        gamut: Gamut::of(base.chromaticities()),
        brightness: light.map_or(Brightness::default(), |note| brightness(note)),
        pq: light.is_some_and(|note| note[1] & 4 != 0),
        // As RGB, or with brightness and color apart, which can be done in two ways.
        bt2020: colors.is_some_and(|note| note[1] & 0xe0 != 0),
        slowest: base.entries().find_map(|entry| base.slowest(entry)).filter(|rate| *rate != 0),
        // The first block often says what suits old computers, so DisplayID goes first.
        native: more.iter().find_map(|block| display_id(block)).and_then(|blocks| native(&blocks)).or_else(|| base.native()),
    })
}

/// The first block.
struct Base<'a>(&'a [u8; BLOCK]);

impl<'a> Base<'a> {
    fn revision(&self) -> u8 { self.0[19] }

    fn entries(&self) -> impl Iterator<Item = &'a [u8; 18]> + use<'a> { ENTRIES.iter().filter_map(|&at| self.0[at..].first_chunk()) }

    fn code(&self) -> [u8; 3] {
        let bits = u16::from_be_bytes([self.0[8], self.0[9]]);
        [10, 5, 0].map(|shift| b'@' + (bits >> shift & 31) as u8)
    }

    /// Mode and size in millimeters of the entries with exact timings.
    fn timings(&self) -> impl Iterator<Item = ((i32, i32), (i32, i32))> + use<'a> {
        self.entries().filter(|entry| entry[..2] != [0, 0]).map(|entry| {
            let long = |low: usize, high: u8| i32::from(entry[low]) | i32::from(high) << 8;
            let size = (long(12, entry[14] >> 4), long(13, entry[14] & 15));
            // Some give their shape instead of their size.
            let size = if matches!(size, (16, 9) | (4, 3)) { (0, 0) } else { size };
            ((long(2, entry[4] >> 4), long(5, entry[7] >> 4)), size)
        })
    }

    fn notes(&self) -> impl Iterator<Item = &'a [u8; 18]> + use<'a> { self.entries().filter(|entry| entry[..2] == [0, 0]) }

    /// The first one of this kind that isn't empty. Spaces are not nothing.
    fn text(&self, kind: u8) -> &'a [u8] {
        let texts = self.notes().filter(|note| note[3] == kind).filter_map(|note| note[5..].split(|byte| matches!(byte, 0 | b'\n')).next());
        texts.filter(|text| !text.is_empty()).map(trimmed).next().unwrap_or_default()
    }

    /// The first entry can't be this text, but a note there would not be looked at either.
    fn maker(&self) -> Option<&'a [u8]> { self.entries().skip(1).find(|entry| entry[..2] == [0, 0] && entry[3] == TEXT).map(|entry| trimmed(&entry[5..])) }

    fn identifier(&self, serial: u32) -> Vec<u8> {
        let year = if self.0[17] < 16 && self.revision() > 3 { 0 } else { u32::from(self.0[17]) + 1990 };
        let (week, made, model) = match self.0[16] {
            255 => (0, 0, year),
            week @ 0..=54 => (week, year, 0),
            _ => (0, year, 0),
        };
        let numbers = format!(" {} {serial} {week} {made} {model}", word(self.0, 10));
        [&self.code(), numbers.as_bytes()].concat()
    }

    /// The timings can be exact to the millimeter, but only believable ones count: those with roughly square pixels.
    fn size(&self) -> (i32, i32) {
        let ratio = |(width, height): (i32, i32)| f64::from(width) / f64::from(height);
        let is_known = |(width, height): (i32, i32)| width > 0 && height > 0;
        let exact = self.timings().find(|&(mode, size)| is_known(mode) && is_known(size) && (ratio(size) - ratio(mode)).abs() <= 0.1);
        exact.map(|(_, size)| size).unwrap_or(match (self.0[21], self.0[22]) {
            // One of them alone stands for a shape.
            (0, _) | (_, 0) => (0, 0),
            (width, height) => (i32::from(width) * 10, i32::from(height) * 10),
        })
    }

    /// Ten bits for each number, and the lowest two of them are elsewhere.
    fn chromaticities(&self) -> Colors {
        let low = u16::from_be_bytes([self.0[25], self.0[26]]);
        let number = |i: usize| f64::from(u16::from(self.0[27 + i]) << 2 | low >> (14 - 2 * i) & 3) / 1024.0;
        [0, 2, 4, 6].map(|i| Xy { x: number(i), y: number(i + 1) })
    }

    fn default_gamut(&self) -> Gamut {
        if self.0[24] & 4 != 0 {
            return Gamut::Real([(0.64f32, 0.33f32), (0.3, 0.6), (0.15, 0.06), (0.3127, 0.329)].map(|(x, y)| Xy { x: x.into(), y: y.into() }));
        }
        let colors = self.chromaticities();
        if colors.iter().all(|color| color.x > 0.0 && color.y > 0.0) { Gamut::of(colors) } else { Gamut::Unknown }
    }

    /// The slowest refresh rate, if this is a note about them that makes sense. Which ones do depends on the revision,
    /// and those after 1.4 don't exist yet.
    fn slowest(&self, note: &[u8; 18]) -> Option<u32> {
        if note[..2] != [0, 0] || note[3] != RANGES {
            return None;
        }
        let revision = self.revision();
        // How much to add to the lowest and the highest rate, because a byte ends at 255.
        let more = |flags: u8| match flags & 3 {
            0 => Some((0, 0)),
            1 => None,
            2 => Some((0, 255)),
            _ => Some((255, 255)),
        };
        let (rows, lines) = if revision > 3 { (more(note[4])?, more(note[4] >> 2)?) } else { ((0, 0), (0, 0)) };
        if revision <= 4 && note[5..9].contains(&0) {
            return None;
        }
        let range = |at: usize, more: (u32, u32)| (u32::from(note[at]) + more.0, u32::from(note[at + 1]) + more.1);
        let (rows, lines) = (range(5, rows), range(7, lines));
        if rows.0 > rows.1 || lines.0 > lines.1 {
            return None;
        }
        // Formulas for timings are only good for displays that can do everything in between.
        let is_continuous = self.0[24] & 1 != 0;
        let is_sound = match note[10] {
            0 | 2 => revision <= 3 || is_continuous,
            1 => revision > 3,
            // The preferred shape has to be one of five, and there has to be a preferred rate.
            4 => revision > 3 && is_continuous && note[15] >> 5 <= 4 && note[17] != 0,
            _ => revision > 4,
        };
        is_sound.then_some(rows.0)
    }

    /// The first mode, if the display says that it is the native one.
    fn native(&self) -> Option<(i32, i32)> {
        let is_native = self.revision() > 3 && self.0[24] & 2 != 0;
        self.timings().next().filter(|_| is_native).map(|(mode, _)| mode)
    }
}

/// The kinds of notes from CTA-861 that matter here.
const COLORS: u8 = 5;
const LIGHT: u8 = 6;

/// All notes of the kind that begins with a byte for what it is. They are in the blocks for CTA-861, but DisplayID 2 has
/// room for some as well.
fn notes<'a>(blocks: &[&'a [u8; BLOCK]]) -> Vec<&'a [u8]> {
    let mut found = Vec::new();
    for block in blocks {
        match block[0] {
            2 => {
                // They end where the timings begin. 0 means that there is neither.
                let end = usize::from(block[2]);
                if (4..BLOCK).contains(&end) {
                    walk(&block[4..end], true, &mut found);
                }
            }
            0x70 if block[1] >> 4 == 2 => {
                for part in parts(block, 8).into_iter().flatten().filter(|part| part[0] == 0x81) {
                    walk(&part[3..], false, &mut found);
                }
            }
            _ => {}
        }
    }
    found
}

/// Each begins with its kind (3 bits) and its length (5 bits). The last one can be cut off, but only some may be used then.
fn walk<'a>(mut rest: &'a [u8], can_be_cut: bool, found: &mut Vec<&'a [u8]>) {
    while let [head, after @ ..] = rest {
        let length = usize::from(head & 31);
        if length > after.len() && !can_be_cut {
            break;
        }
        let (note, next) = after.split_at(length.min(after.len()));
        if head >> 5 == 7 && !note.is_empty() {
            found.push(note);
        }
        rest = next;
    }
}

/// The parts of a block of DisplayID, each with a header of three bytes: what it is, its revision, and its length.
/// Nothing if the block is damaged. `highest` is the last purpose of a display that this version knows.
fn parts(block: &[u8; BLOCK], highest: u8) -> Option<Vec<&[u8]>> {
    let end = usize::from(block[2]) + 5;
    if end >= BLOCK - 1 || !adds_up(&block[1..=end]) || block[3] > highest {
        return None;
    }
    let (mut rest, mut found) = (&block[5..end], Vec::new());
    // Zeros fill up the rest.
    while rest.len() > 2 && rest[..3] != [0; 3] {
        let Some((part, next)) = rest.split_at_checked(3 + usize::from(rest[2])) else { break };
        found.push(part);
        rest = next;
    }
    Some(found)
}

const PANEL: u8 = 1;
const TIMINGS: u8 = 3;
const SHORT_TIMINGS: u8 = 4;

/// The parts of a block, if it is one of DisplayID 1.
fn display_id(block: &[u8; BLOCK]) -> Option<Vec<&[u8]>> {
    if block[0] != 0x70 || block[1] >> 4 != 1 {
        return None;
    }
    // This one has a fixed size, and a display that gets it wrong isn't believed at all.
    parts(block, 6).filter(|parts| parts.iter().all(|part| part[0] != PANEL || part.len() == 15))
}

fn native(parts: &[&[u8]]) -> Option<(i32, i32)> {
    let first = |kind: u8| parts.iter().find(|part| part[0] == kind);
    let panel = first(PANEL).map(|part| (word(part, 7).into(), word(part, 9).into())).filter(|size| size.0 != 0 && size.1 != 0);
    let bigger = |best: Option<(i32, i32)>, mode: (i32, i32)| if best.is_some_and(|best| best.0 >= mode.0 && best.1 >= mode.1) { best } else { Some(mode) };
    let is_preferred = |flags: u8| flags & 128 != 0;
    panel
        .or_else(|| {
            let timings = first(TIMINGS)?[3..].as_chunks::<20>().0.iter().filter(|timing| is_preferred(timing[3]));
            timings.map(|timing| (i32::from(word(timing, 4)) + 1, i32::from(word(timing, 12)) + 1)).fold(None, bigger)
        })
        .or_else(|| {
            let timings = first(SHORT_TIMINGS)?[3..].as_chunks::<11>().0.iter().filter(|timing| is_preferred(timing[3]));
            timings.map(|timing| ((i32::from(word(timing, 4) & 511) + 1) * 8, i32::from(word(timing, 7) & 4095) + 1)).fold(None, bigger)
        })
}

/// What HDR can look like. A byte at the end can be missing.
fn brightness(note: &[u8]) -> Brightness {
    // Rounded after every step, like the original.
    let candela = |at: usize| note.get(at).filter(|byte| **byte != 0).map(|byte| (f64::from(*byte) / 32.0).exp2() as f32 * 50.0);
    let brightest = candela(3);
    let darkest = brightest.zip(note.get(5)).map_or(0.0, |(most, byte)| {
        let part = f32::from(*byte) / 255.0;
        part * part * most / 100.0
    });
    Brightness { darkest: darkest.into(), brightest: brightest.map(f64::from), average: candela(4).map(f64::from) }
}

/// Who has these three letters, out of a list with a line for each manufacturer: the letters, a tab, and the name.
pub fn vendor<'a>(list: &'a [u8], code: &[u8]) -> &'a [u8] {
    let line = list.split(|byte| *byte == b'\n').find(|line| line.starts_with(code));
    line.and_then(|line| line.get(4..)).map(trimmed).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &[u8] = include_bytes!("../../../autotests/integration/data/Odyssey G5.bin");

    fn sum(bytes: &[u8]) -> u8 { bytes.iter().fold(0u8, |sum, byte| sum.wrapping_sub(*byte)) }

    /// Without any entries, notes or colors.
    fn plain(revision: u8) -> Vec<u8> {
        let mut data = [&HEADER[..], &[0; 120]].concat();
        (data[18], data[19]) = (1, revision);
        ENTRIES.iter().for_each(|at| data[at + 3] = 0x10);
        data
    }

    fn entry(data: &mut [u8], at: usize, bytes: &[u8]) { data[at..at + bytes.len()].copy_from_slice(bytes) }

    fn add(data: &mut Vec<u8>, block: &[u8]) {
        data[126] += 1;
        data.extend(block);
        data.resize(data.len().next_multiple_of(BLOCK), 0);
    }

    fn television(data: &mut Vec<u8>, notes: &[u8]) { add(data, &[&[2, 3, 4 + notes.len() as u8, 0], notes].concat()) }

    fn display_id(data: &mut Vec<u8>, version: u8, parts: &[u8]) {
        let head = [version << 4, parts.len() as u8, 0, 0];
        add(data, &[&[0x70], &head[..], parts, &[sum(&[&head[..], parts].concat())]].concat());
    }

    /// With the sum of the first block put right. The others may be wrong.
    fn facts(mut data: Vec<u8>) -> Facts {
        data[127] = 0;
        data[127] = sum(&data[..127]);
        read(&data).unwrap()
    }

    #[test]
    fn a_real_display() {
        let facts = read(REAL).unwrap();
        assert_eq!((facts.name.as_slice(), facts.serial.as_slice(), facts.maker.as_slice(), &facts.code), (&b"Odyssey G5"[..], &b"HNAX600140"[..], &b"SAM"[..], b"SAM"));
        assert_eq!(facts.identifier, b"SAM 29833 810767153 23 2024 0");
        assert_eq!((facts.size, facts.native, facts.slowest), ((698, 393), Some((2560, 1440)), Some(65)));
        assert!(facts.pq && facts.bt2020 && matches!(facts.gamut, Gamut::Real(colors) if colors[0].x == 663.0 / 1024.0));
        assert_eq!(facts.brightness, Brightness { darkest: 0.0, brightest: Some(301.832_885_742_187_5), average: Some(301.832_885_742_187_5) });
    }

    #[test]
    fn damaged() {
        assert!(read(&[]).is_none() && read(&REAL[..127]).is_none());
        for (at, byte) in [(0, 1), (18, 2), (60, REAL[60] + 1)] {
            let mut data = REAL.to_vec();
            data[at] = byte;
            assert!(read(&data).is_none());
        }
        // What is left of the second block is of no use, but the first one is.
        let facts = read(&REAL[..200]).unwrap();
        assert!(!facts.pq && facts.name == b"Odyssey G5");
    }

    #[test]
    fn nothing_known() {
        let facts = facts(plain(3));
        assert_eq!((facts.size, facts.native, facts.slowest, &facts.code), ((0, 0), None, None, b"@@@"));
        assert!(facts.name.is_empty() && facts.serial.is_empty() && !facts.pq && !facts.bt2020 && facts.brightness == Brightness::default());
        assert!(matches!((facts.default_gamut, facts.gamut), (Gamut::Unknown, Gamut::Impossible(_))));
    }

    #[test]
    fn names() {
        let mut data = plain(4);
        entry(&mut data, 72, b"\0\0\0\xfc\0\nnot this\n   ");
        entry(&mut data, 90, b"\0\0\0\xfc\0  Big one\x0b\n  x");
        entry(&mut data, 108, b"\0\0\0\xfe\0 a\nb \0\0     \0\t");
        data[12] = 7;
        let first = facts(data.clone());
        assert_eq!((first.name.as_slice(), first.serial.as_slice(), first.maker.as_slice()), (&b"Big one"[..], &b"7"[..], &b"a\nb \0\0     \0"[..]));
        // Only spaces are a name as well, but nothing is left of it. The text about the manufacturer isn't looked for in front.
        entry(&mut data, 72, b"\0\0\0\xfc\0     \n       ");
        entry(&mut data, 54, b"\0\0\0\xfe\0in front     ");
        entry(&mut data, 108, b"\0\0\0\xff\0A1\0A2\n      ");
        let second = facts(data);
        assert_eq!((second.name.as_slice(), second.serial.as_slice(), second.maker.as_slice()), (&b""[..], &b"A1"[..], &b"@@@"[..]));
    }

    #[test]
    fn dates() {
        let date = |revision, week, year| {
            let mut data = plain(revision);
            (data[16], data[17]) = (week, year);
            String::from_utf8(facts(data).identifier).unwrap()
        };
        assert_eq!([date(3, 54, 30), date(3, 55, 30), date(4, 255, 30)], ["@@@ 0 0 54 2020 0", "@@@ 0 0 0 2020 0", "@@@ 0 0 0 0 2020"]);
        assert_eq!([date(3, 1, 15), date(4, 1, 15), date(4, 1, 16)], ["@@@ 0 0 1 2005 0", "@@@ 0 0 1 0 0", "@@@ 0 0 1 2006 0"]);
    }

    #[test]
    fn sizes() {
        let timing = |mode: (u16, u16), size: (u16, u16)| {
            let high = |a: u16, b: u16| (a >> 8 << 4 | b >> 8) as u8;
            [1, 1, mode.0 as u8, 0, high(mode.0, 0), mode.1 as u8, 0, high(mode.1, 0), 0, 0, 0, 0, size.0 as u8, size.1 as u8, high(size.0, size.1), 0, 0, 0]
        };
        let mut data = plain(4);
        (data[21], data[22], data[24]) = (60, 34, 2);
        assert_eq!((facts(data.clone()).size, facts(data.clone()).native), ((600, 340), None));
        entry(&mut data, 54, &timing((1920, 1080), (16, 9)));
        entry(&mut data, 72, &timing((1920, 1080), (600, 600)));
        assert_eq!((facts(data.clone()).size, facts(data.clone()).native), ((600, 340), Some((1920, 1080))));
        entry(&mut data, 90, &timing((2560, 1440), (597, 336)));
        assert_eq!(facts(data.clone()).size, (597, 336));
        // Before 1.4 there was no way to say that a mode is native.
        data[19] = 3;
        data[22] = 0;
        entry(&mut data, 90, &timing((2560, 1440), (0, 336)));
        assert_eq!((facts(data.clone()).size, facts(data).native), ((0, 0), None));
    }

    #[test]
    fn slow_refresh() {
        let slowest = |revision, features, note: [u8; 14]| {
            let mut data = plain(revision);
            data[24] = features;
            entry(&mut data, 72, &[&[0, 0, 0, RANGES], &note[..]].concat());
            facts(data).slowest
        };
        let note = |offset, slow, fast, formula| [offset, slow, fast, 30, 90, 1, formula, 0, 0, 0, 0, 0, 0, 1];
        assert_eq!([slowest(3, 0, note(0, 48, 144, 0)), slowest(4, 0, note(0, 48, 144, 1)), slowest(4, 1, note(0, 48, 144, 0))], [Some(48); 3]);
        assert_eq!([slowest(3, 0, note(0, 48, 144, 1)), slowest(4, 0, note(0, 48, 144, 0)), slowest(4, 1, note(0, 48, 144, 3))], [None; 3]);
        assert_eq!([slowest(4, 0, note(3, 48, 144, 1)), slowest(4, 0, note(2, 48, 1, 1)), slowest(4, 0, note(1, 48, 144, 1))], [Some(303), Some(48), None]);
        assert_eq!([slowest(3, 0, note(0, 50, 48, 0)), slowest(3, 0, note(0, 0, 48, 0)), slowest(5, 0, note(0, 0, 48, 9))], [None; 3]);
        assert_eq!(slowest(5, 0, note(0, 48, 48, 9)), Some(48));
        // With the formula for all timings, the preferred shape and rate have to be right.
        let cvt = |shape: u8, rate| [0, 48, 144, 30, 90, 1, 4, 0, 0, 0, 0, shape << 5, 0, rate];
        assert_eq!([slowest(4, 1, cvt(4, 60)), slowest(4, 0, cvt(4, 60)), slowest(4, 1, cvt(5, 60)), slowest(4, 1, cvt(4, 0))], [Some(48), None, None, None]);
    }

    #[test]
    fn colors() {
        let mut data = plain(4);
        data[25..35].copy_from_slice(&REAL[25..35]);
        let real = facts(data.clone());
        assert!(matches!((real.default_gamut, real.gamut), (Gamut::Real(a), Gamut::Real(b)) if a[2].y == b[2].y && b[2].y == 64.0 / 1024.0));
        // The display says sRGB, but its own numbers make no sense.
        data[24] = 4;
        data[25..35].fill(0);
        let standard = facts(data.clone());
        assert!(matches!((standard.default_gamut, standard.gamut), (Gamut::Real(a), Gamut::Impossible(_)) if a[0].x == f64::from(0.64f32) && a[3].y == f64::from(0.329f32)));
        data[24] = 0;
        data[25..35].fill(99);
        assert!(matches!(facts(data).default_gamut, Gamut::Impossible(_)));
    }

    #[test]
    fn hdr() {
        let light = |note: &[u8]| {
            let mut data = plain(4);
            television(&mut data, note);
            let facts = facts(data);
            (facts.pq, facts.brightness)
        };
        let nothing = Brightness::default();
        assert_eq!(light(&[0xe6, 6, 4, 1, 64, 32, 255]), (true, Brightness { darkest: 2.0, brightest: Some(200.0), average: Some(100.0) }));
        assert_eq!(light(&[0xe4, 6, 3, 1, 64]), (false, Brightness { brightest: Some(200.0), ..nothing }));
        assert_eq!(light(&[0xe6, 6, 4, 1, 0, 32, 255]), (true, Brightness { average: Some(100.0), ..nothing }));
        // Too short, of another kind, and cut off, which only matters for what is missing.
        assert_eq!([light(&[0xe2, 6, 4]), light(&[0xc6, 6, 4, 1, 64, 32, 255])], [(false, nothing); 2]);
        assert_eq!(light(&[0x21, 9, 0xe6, 6, 4, 1, 64]), (true, Brightness { brightest: Some(200.0), ..nothing }));
        // Only the first of its kind counts, unless it is too short.
        assert_eq!(light(&[0xe2, 6, 1, 0xe3, 6, 4, 1, 0xe3, 6, 0, 1]), (true, nothing));
    }

    #[test]
    fn wide_colors() {
        for (bits, is_wide) in [(0x80, true), (0x40, true), (0x20, true), (0x1f, false)] {
            let mut data = plain(4);
            // A version from the future, whatever is in it.
            display_id(&mut data, 3, &[0x81, 0, 4, 0xe3, 5, 0xff, 0]);
            display_id(&mut data, 2, &[0x81, 0, 4, 0xe3, 5, bits, 0]);
            assert_eq!(facts(data).bt2020, is_wide);
        }
        // In DisplayID, a note that is cut off is not even looked at.
        let mut data = plain(4);
        display_id(&mut data, 2, &[0x81, 0, 4, 0xe4, 5, 0xff, 0]);
        assert!(!facts(data).bt2020);
    }

    #[test]
    fn native_size() {
        let panel = [PANEL, 0, 12, 0, 0, 0, 0, 0, 15, 112, 8, 0, 0, 0, 0];
        let timing = |flags, (width, height): (u16, u16)| {
            let ([a, b], [c, d]) = ((width - 1).to_le_bytes(), (height - 1).to_le_bytes());
            [0, 0, 0, flags, a, b, 0, 0, 0, 0, 0, 0, c, d, 0, 0, 0, 0, 0, 0]
        };
        let timings = [&[TIMINGS, 0, 61][..], &timing(0, (9000, 9000)), &timing(128, (1920, 1080)), &timing(128, (1280, 1440)), &[0]].concat();
        let short = [SHORT_TIMINGS, 0, 11, 0, 0, 0, 128, 255, 1, 0, 255, 0x1f, 0, 0];
        let native = |all: &[&[&[u8]]]| {
            let mut data = plain(4);
            all.iter().for_each(|parts| display_id(&mut data, 1, &parts.concat()));
            facts(data).native
        };
        assert_eq!(native(&[&[&short, &timings, &panel]]), Some((3840, 2160)));
        // Each mode that is bigger in one way takes over.
        assert_eq!([native(&[&[&short, &timings]]), native(&[&[&short]])], [Some((1280, 1440)), Some((4096, 4096))]);
        // One that is too short by a byte spoils its block, and only the first good block counts.
        let broken = [&[PANEL, 0, 11][..], &panel[3..14]].concat();
        assert_eq!([native(&[&[&timings, &broken], &[&short]]), native(&[&[&[9, 0, 0]], &[&short]])], [Some((4096, 4096)), None]);
        // Zeros end the list.
        assert_eq!(native(&[&[&[0; 3], &panel]]), None);
    }

    #[test]
    fn vendors() {
        let list = b"SAL\tSalt\nSAM\t Samsung \r\nSAM\tother\nSAN";
        assert_eq!([vendor(list, b"SAM"), vendor(list, b"SAN"), vendor(list, b"SA@"), vendor(b"", b"SAM")], [&b"Samsung"[..], b"", b"", b""]);
    }
}
