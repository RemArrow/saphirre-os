// SPDX-FileCopyrightText: 2020, 2024 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A folder with cursors: which file belongs to which name, and how large to draw the pictures that are drawings.
use facet_displays::json::{Text, Value};
use std::collections::HashMap;

/// Something in the folder of a theme.
#[derive(Clone, Copy, Debug)]
pub struct Found<'a> {
    pub name: &'a [u8],
    pub is_link: bool,
    /// What the link points to, if that is in the same folder. Most names of a cursor are such links.
    pub target: Option<&'a [u8]>,
}

/// The cursors of a theme and of those it builds on. Several names can stand for one file.
#[derive(Default)]
pub struct Theme {
    files: HashMap<Vec<u8>, usize>,
    count: usize,
}

impl Theme {
    pub fn find(&self, name: &[u8]) -> Option<usize> { self.files.get(name).copied() }

    pub fn is_empty(&self) -> bool { self.files.is_empty() }

    /// Adds what is in a folder, unless a folder before it had something of that name. Calls `new` for everything that isn't
    /// just another name: those get the numbers that come next.
    pub fn add(&mut self, folder: &[Found], mut new: impl FnMut(usize)) {
        for i in links_last(folder) {
            let found = &folder[i];
            if self.files.contains_key(found.name) {
                continue;
            }
            let known = found.target.filter(|_| found.is_link).and_then(|target| self.find(target));
            let file = known.unwrap_or_else(|| {
                new(i);
                self.count += 1;
                self.count - 1
            });
            self.files.insert(found.name.to_vec(), file);
        }
    }
}

/// The order in which to look at a folder. A link to a link can get the cursor of another theme if its target comes first, so it
/// counts how the links are ordered: just as the C++ library leaves them when it moves them to the end.
fn links_last(folder: &[Found]) -> Vec<usize> {
    let mut order: Vec<_> = (0..folder.len()).collect();
    let (mut start, mut end) = (0, order.len());
    loop {
        while start < end && !folder[order[start]].is_link {
            start += 1;
        }
        while start < end && folder[order[end - 1]].is_link {
            end -= 1;
        }
        if start >= end {
            return order;
        }
        order.swap(start, end - 1);
        (start, end) = (start + 1, end - 1);
    }
}

/// One picture of a cursor that is drawn, as its `metadata.json` describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub file: Text,
    /// The size of the cursor that the numbers in the file are for.
    pub nominal_size: f64,
    pub hotspot: (f64, f64),
    /// Milliseconds until the next picture.
    pub delay: i32,
}

/// None if anything is missing, or if there is no picture at all.
pub fn drawings(file: &[u8]) -> Option<Vec<Drawing>> {
    let drawing = |one: &Value| {
        let one = one.object()?;
        let number = |name| one.get(name)?.number();
        Some(Drawing {
            file: one.get("filename")?.text()?.clone(),
            nominal_size: number("nominal_size")?,
            hotspot: (number("hotspot_x")?, number("hotspot_y")?),
            delay: one.int("delay"),
        })
    };
    let all: Vec<_> = Value::read(file)?.list()?.iter().map(drawing).collect::<Option<_>>()?;
    (!all.is_empty()).then_some(all)
}

/// How many pixels all pictures of a cursor may have together: 256 MiB. A long animation in a huge size stays far below that, but
/// a file of a few bytes could ask for more than there is.
const MOST_PIXELS: u64 = 1 << 26;

/// As Qt rounds a side, which is not quite as others do it: just below a half it goes up already.
fn round(side: f64) -> i32 { (side + 0.5f64.copysign(side)) as i32 }

/// How large to draw a picture that has this size when the cursor has its nominal one: the scale without the screen's, and the size
/// in pixels. `used` is how many pixels the ones before it have. None if that is too much, or if nothing of it is left: a picture
/// without pixels would count as a cursor, and nobody would look for another one.
pub fn drawn(size: (i32, i32), nominal_size: f64, wanted_size: i32, ratio: f64, used: &mut u64) -> Option<(f64, (i32, i32))> {
    let scale = f64::from(wanted_size) / nominal_size;
    let side = |side: i32| round(f64::from(round(f64::from(side) * scale)) * ratio);
    let (width, height) = (side(size.0), side(size.1));
    if width < 1 || height < 1 {
        return None;
    }
    *used = used.saturating_add(u64::from(width.unsigned_abs()) * u64::from(height.unsigned_abs()));
    (*used <= MOST_PIXELS).then_some((scale, (width, height)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Found<'_> { Found { name: name.as_bytes(), is_link: false, target: None } }
    fn link<'a>(name: &'a str, target: &'a str) -> Found<'a> { Found { name: name.as_bytes(), is_link: true, target: Some(target.as_bytes()) } }

    fn add(theme: &mut Theme, folder: &[Found]) -> Vec<String> {
        let mut new = Vec::new();
        theme.add(folder, |i| new.push(String::from_utf8(folder[i].name.to_vec()).unwrap()));
        new
    }

    #[test]
    fn names_for_one_file() {
        let mut theme = Theme::default();
        assert!(theme.is_empty());
        assert_eq!(add(&mut theme, &[link("arrow", "default"), file("default"), file("text"), link("far", "missing")]), ["text", "default", "far"]);
        assert_eq!([b"arrow".as_slice(), b"default", b"text", b"far", b"none"].map(|name| theme.find(name)), [Some(1), Some(1), Some(0), Some(2), None]);
        // A link that leads out of the folder is a file of its own.
        assert_eq!(add(&mut theme, &[Found { target: None, ..link("out", "") }]), ["out"]);
    }

    #[test]
    fn the_first_theme_wins() {
        let mut theme = Theme::default();
        add(&mut theme, &[file("default"), file("text")]);
        assert_eq!(add(&mut theme, &[file("text"), file("wait"), link("xterm", "text")]), ["wait"]);
        assert_eq!([theme.find(b"text"), theme.find(b"wait"), theme.find(b"xterm")], [Some(1), Some(2), Some(1)]);
        assert!(!theme.is_empty());
    }

    #[test]
    fn the_order_of_links() {
        let names = |folder: &[Found]| links_last(folder).into_iter().map(|i| folder[i].name[0] as char).collect::<String>();
        assert_eq!(names(&[]), "");
        assert_eq!(names(&[file("a"), file("b")]), "ab");
        assert_eq!(names(&[link("a", ""), link("b", "")]), "ab");
        assert_eq!(names(&[link("a", ""), link("b", ""), file("c"), link("d", ""), file("e")]), "ecbda");
    }

    #[test]
    fn descriptions() {
        let text = br#"[{"filename": "a.svg", "nominal_size": 24, "hotspot_x": 1.5, "hotspot_y": 2, "delay": 30}, {"filename": "", "nominal_size": 0, "hotspot_x": 0, "hotspot_y": 0}]"#;
        let all = drawings(text).unwrap();
        assert_eq!(all[0], Drawing { file: "a.svg".into(), nominal_size: 24.0, hotspot: (1.5, 2.0), delay: 30 });
        assert_eq!((all.len(), all[1].delay), (2, 0));
        let one = |change: &str, to: &str| drawings(str::from_utf8(text).unwrap().replacen(change, to, 1).as_bytes());
        assert_eq!(one("30", "30.5").unwrap()[0].delay, 0, "half a millisecond");
        assert_eq!(one("30", "99999999999").unwrap()[0].delay, 0);
        for (change, to) in [("filename", "name"), ("\"a.svg\"", "1"), ("24", "\"24\""), ("hotspot_x", "x"), ("hotspot_y", "y"), ("[{", "[1,{"), ("]", ""), ("}]", "}, 3]")] {
            assert_eq!(one(change, to), None, "{change} {to}");
        }
        assert_eq!([drawings(b"[]"), drawings(b"{}"), drawings(b"")], [None, None, None]);
    }

    #[test]
    fn sizes() {
        assert_eq!(drawn((32, 32), 24.0, 24, 1.0, &mut 0), Some((1.0, (32, 32))));
        assert_eq!(drawn((32, 16), 24.0, 36, 1.5, &mut 0), Some((1.5, (72, 36))));
        // Each step rounds.
        assert_eq!(drawn((5, 5), 24.0, 36, 1.5, &mut 0).unwrap().1, (12, 12));
    }

    #[test]
    fn nothing_to_see() {
        for size in [(-32, 32), (32, -32), (0, 32), (32, 0), (0, 0)] {
            assert_eq!(drawn(size, 24.0, 24, 1.0, &mut 0), None, "{size:?}");
        }
        for nominal_size in [-24.0, 10_000.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            assert_eq!(drawn((32, 32), nominal_size, 24, 1.0, &mut 0), None, "{nominal_size}");
        }
        assert_eq!([0, -24].map(|wanted_size| drawn((32, 32), 24.0, wanted_size, 1.0, &mut 0)), [None, None]);
        assert_eq!(drawn((1, 1), 24.0, 24, 1.0, &mut 0).unwrap().1, (1, 1));
    }

    #[test]
    fn too_large() {
        assert_eq!(drawn((32, 32), 0.0, 24, 1.0, &mut 0), None);
        assert_eq!(drawn((32, 32), 1e-300, 24, 1.0, &mut 0), None);
        assert_eq!(drawn((i32::MAX, i32::MAX), 24.0, 24, 3.0, &mut 0), None);
        // Nothing times infinity
        assert_eq!(drawn((0, 0), 0.0, 24, 1.0, &mut 0), None);
        // Many of a size that is fine by itself
        let mut used = 0;
        assert_eq!((0..100).take_while(|_| drawn((2048, 2048), 24.0, 24, 1.0, &mut used).is_some()).count(), 16);
        used = u64::MAX;
        assert_eq!(drawn((1, 1), 24.0, 24, 1.0, &mut used), None);
    }
}
