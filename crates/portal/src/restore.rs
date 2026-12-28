// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What somebody has let a program record, for the next time. The front half keeps it, and gives it back when the same
//! program shows a token for it. It's the format of KDE's portal, so that nobody is asked again after changing from one to
//! the other. What only ours writes is about who and what exactly: KDE's doesn't look at it.
use saphirre_kde::qt::{Reader, write_text};

pub const WHOSE: &str = "KDE";
pub const VERSION: u32 = 1;

pub const WORKSPACE: &str = "Workspace";
pub const REGION: &str = "Region";
pub const VIRTUAL: &str = "Virtual";

/// Nobody records more at once, and nothing longer is read.
const MOST: usize = 256;
const LONGEST: usize = 256 * 1024;

// The numbers that Qt has for kinds of values
const LIST: u32 = 9;
const TEXT: u32 = 10;
const TEXTS: u32 = 11;
const AREA: u32 = 19;
const SIZE: u32 = 21;
const OTHER: u32 = 65536;
/// The name of KDE's own kind, with the zero that ends it
const WINDOWS: &[u8] = b"QList<WindowRestoreInfo>\0";

/// Where something is, and how large
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    pub fn is_empty(&self) -> bool { self.width <= 0 || self.height <= 0 }

    fn end(&self) -> [i64; 2] { [i64::from(self.x) + i64::from(self.width), i64::from(self.y) + i64::from(self.height)] }

    pub fn has(&self, other: &Self) -> bool { self.x <= other.x && self.y <= other.y && self.end()[0] >= other.end()[0] && self.end()[1] >= other.end()[1] }

    pub fn touches(&self, other: &Self) -> bool {
        !self.is_empty() && !other.is_empty() && i64::from(self.x) < other.end()[0] && i64::from(other.x) < self.end()[0] && i64::from(self.y) < other.end()[1] && i64::from(other.y) < self.end()[1]
    }

    /// The smallest one that has both in it
    pub fn with(self, other: Self) -> Self {
        if self.is_empty() || other.is_empty() {
            return if self.is_empty() { other } else { self };
        }
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let far = |i: usize, start: i32| (self.end()[i].max(other.end()[i]) - i64::from(start)).try_into().unwrap_or(i32::MAX);
        Self { x, y, width: far(0, x), height: far(1, y) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    /// Where a screen is, like "0x0", or one of the names above
    pub outputs: Vec<String>,
    pub region: Option<Area>,
    pub size: Option<(i32, i32)>,
    /// Programs and titles
    pub windows: Vec<(String, String)>,
    /// Who has agreed to be recorded is one thing, by whom is another.
    pub program: Option<String>,
    /// Which screens these were. Another one can stand in the same place.
    pub screens: Option<Vec<String>>,
}

fn begin(to: &mut Vec<u8>, name: &str, kind: u32) {
    write_text(to, Some(name));
    to.extend(kind.to_be_bytes());
    // It isn't "nothing".
    to.push(0);
}

fn numbers(to: &mut Vec<u8>, all: &[i32]) { all.iter().for_each(|n| to.extend(n.to_be_bytes())); }

fn count(to: &mut Vec<u8>, count: usize) { to.extend((count as u32).to_be_bytes()); }

impl Kept {
    pub fn write(&self) -> Vec<u8> {
        let mut to = Vec::new();
        count(&mut to, 3 + [self.size.is_some(), self.program.is_some(), self.screens.is_some()].iter().filter(|is_there| **is_there).count());
        begin(&mut to, "outputs", LIST);
        count(&mut to, self.outputs.len());
        for output in &self.outputs {
            to.extend(TEXT.to_be_bytes());
            to.push(0);
            write_text(&mut to, Some(output));
        }
        if let Some(program) = &self.program {
            begin(&mut to, "program", TEXT);
            write_text(&mut to, Some(program));
        }
        begin(&mut to, "region", AREA);
        // Qt has the last pixel instead of the size.
        let area = self.region.unwrap_or_default();
        numbers(&mut to, &[area.x, area.y, area.x + area.width - 1, area.y + area.height - 1]);
        if let Some(screens) = &self.screens {
            begin(&mut to, "screens", TEXTS);
            count(&mut to, screens.len());
            screens.iter().for_each(|s| write_text(&mut to, Some(s)));
        }
        if let Some((width, height)) = self.size {
            begin(&mut to, "virtualSize", SIZE);
            numbers(&mut to, &[width, height]);
        }
        begin(&mut to, "windows", OTHER);
        count(&mut to, WINDOWS.len());
        to.extend(WINDOWS);
        count(&mut to, self.windows.len());
        for (program, title) in &self.windows {
            write_text(&mut to, Some(program));
            write_text(&mut to, Some(title));
        }
        to
    }

    /// Nothing if anything about it is odd. Then somebody is asked again.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > LONGEST {
            return None;
        }
        let mut from = Reader(bytes);
        let mut all = Self::default();
        let mut seen = Vec::new();
        for _ in 0..few(&mut from)? {
            let (name, kind) = (from.text()?, from.number()?);
            let is_nothing = from.take(1)? != [0];
            let mut number = || Some(from.number()?.cast_signed());
            match (&*name, kind) {
                ("region", AREA) => {
                    let [x, y, right, bottom] = [number()?, number()?, number()?, number()?];
                    let area = Area { x, y, width: right.checked_sub(x)?.checked_add(1)?, height: bottom.checked_sub(y)?.checked_add(1)? };
                    all.region = Some(area).filter(|a| !a.is_empty());
                }
                ("virtualSize", SIZE) => all.size = Some((number()?, number()?)),
                ("outputs", LIST) => {
                    for _ in 0..few(&mut from)? {
                        if from.number()? != TEXT || from.take(1)? != [0] {
                            return None;
                        }
                        all.outputs.push(from.text()?);
                    }
                }
                ("program", TEXT) => all.program = Some(from.text()?),
                ("screens", TEXTS) => {
                    let mut screens = Vec::new();
                    for _ in 0..few(&mut from)? {
                        screens.push(from.text()?);
                    }
                    all.screens = Some(screens);
                }
                ("windows", OTHER) => {
                    if from.bytes()? != WINDOWS {
                        return None;
                    }
                    for _ in 0..few(&mut from)? {
                        all.windows.push((from.text()?, from.text()?));
                    }
                }
                _ => return None,
            }
            if is_nothing || seen.contains(&name) {
                return None;
            }
            seen.push(name);
        }
        from.0.is_empty().then_some(all)
    }
}

fn few(from: &mut Reader) -> Option<usize> { usize::try_from(from.number()?).ok().filter(|n| *n <= MOST) }

#[cfg(test)]
mod tests {
    use super::*;

    fn kept() -> Kept {
        Kept {
            outputs: vec!["0x0".into(), "-1920x0".into(), REGION.into()],
            region: Some(Area { x: -5, y: 7, width: 300, height: 1 }),
            size: Some((1920, 1080)),
            windows: vec![("org.a.B".into(), "Größe 🔋".into()), (String::new(), String::new())],
            program: Some("org.b.C".into()),
            screens: Some(vec!["Dell\nU27".into()]),
        }
    }

    #[test]
    fn there_and_back() {
        for all in [kept(), Kept { size: None, screens: None, ..kept() }, Kept { region: None, windows: Vec::new(), program: None, ..kept() }, Kept::default()] {
            let bytes = all.write();
            assert_eq!(Kept::read(&bytes), Some(all));
            // Never more or less than it says, and nothing that isn't there.
            for end in 0..bytes.len() {
                assert_eq!(Kept::read(&bytes[..end]), None);
            }
            assert_eq!(Kept::read(&[&*bytes, &[0]].concat()), None);
        }
    }

    #[test]
    fn odd_bytes() {
        // Any single byte that is different gives other content or nothing, but never takes long, or more than there is.
        let bytes = kept().write();
        for (at, new) in (0..bytes.len()).flat_map(|at| [0, 1, 0x7f, 0xff].map(|new| (at, new))) {
            let mut other = bytes.clone();
            other[at] = new;
            let read = Kept::read(&other);
            assert!(read != Some(kept()) || other == bytes, "{at} {new}");
        }
        assert_eq!(Kept::read(&vec![0; LONGEST + 1]), None);
        // The same thing twice
        let one = Kept::default().write();
        let twice = [&6u32.to_be_bytes(), &one[4..], &one[4..]].concat();
        assert_eq!(Kept::read(&twice), None);
        // An area that is larger than numbers are
        let mut far = kept().write();
        let place = far.windows(4).rposition(|w| w == 294i32.to_be_bytes()).unwrap();
        far[place..place + 4].copy_from_slice(&i32::MAX.to_be_bytes());
        assert_eq!(Kept::read(&far), None);
    }

    /// Written by a program with Qt 6: {"outputs": ["0x0"], "region": QRect(), "windows": [("a", "b")]}
    #[test]
    fn as_kde_writes_it() {
        let text = |t: &str| [&(t.len() as u32 * 2).to_be_bytes()[..], &t.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<_>>()].concat();
        let bytes = [
            &3u32.to_be_bytes()[..], &text("outputs"), &[0, 0, 0, 9, 0, 0, 0, 0, 1, 0, 0, 0, 10, 0], &text("0x0"),
            &text("region"), &[0, 0, 0, 19, 0], &[0; 8], &[0xff; 8],
            &text("windows"), &[0, 1, 0, 0, 0, 0, 0, 0, 25], b"QList<WindowRestoreInfo>\0", &[0, 0, 0, 1], &text("a"), &text("b"),
        ].concat();
        let all = Kept { outputs: vec!["0x0".into()], windows: vec![("a".into(), "b".into())], ..Kept::default() };
        assert_eq!(Kept::read(&bytes), Some(all.clone()));
        assert_eq!(all.write(), bytes);
    }

    #[test]
    fn areas() {
        let area = |x, y, width, height| Area { x, y, width, height };
        let (left, right) = (area(0, 0, 100, 100), area(100, 20, 50, 100));
        assert_eq!((left.with(right), left.with(Area::default()), Area::default().with(right)), (area(0, 0, 150, 120), left, right));
        assert!(left.has(&area(0, 0, 100, 100)) && left.has(&area(50, 50, 50, 50)) && !left.has(&area(50, 50, 51, 50)) && !left.has(&area(-1, 0, 5, 5)));
        assert!(!left.touches(&right) && left.touches(&area(99, 99, 5, 5)) && !left.touches(&area(5, 5, 0, 5)));
        // Numbers that nobody can add
        let huge = area(i32::MAX, i32::MAX, i32::MAX, i32::MAX);
        assert!(!left.has(&huge) && !left.touches(&huge) && left.with(huge).width == i32::MAX);
    }
}
