// SPDX-FileCopyrightText: 2022 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Layouts as the settings keep them: `{"layoutDirection":"horizontal","tiles":[{"width":0.25},{"width":0.75}]}`.

use super::{FLOATING, HORIZONTAL, Rect, VERTICAL, height, min, rect, width};
use facet_displays::json::{Object, Value};

/// The direction of a tile that is no layout.
pub const NONE: i32 = -1;

/// A tile. Those inside of it come right after it, so that a list is a whole tree.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Saved {
    /// Not a number if the settings don't say it.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub direction: i32,
    /// How many of the next ones are inside, also those that are inside of others there.
    pub inside: u32,
}

/// Each tile of the uppermost level, with those inside.
fn split(mut list: &[Saved]) -> impl Iterator<Item = (&Saved, &[Saved])> {
    std::iter::from_fn(move || {
        let (tile, rest) = list.split_first()?;
        let (inside, others) = rest.split_at(rest.len().min(tile.inside as usize));
        list = others;
        Some((tile, inside))
    })
}

/// The text for the settings. Names are in the order of the alphabet, as Qt writes them.
pub fn write(list: &[Saved]) -> String { split(list).next().map_or_else(String::new, |(root, inside)| text(root, inside, NONE)) }

fn text(tile: &Saved, inside: &[Saved], parent: i32) -> String {
    let number = |name, value: f64| format!("\"{name}\":{}", Value::from(value).write().trim_end());
    let mut all = Vec::new();
    if matches!(parent, VERTICAL | FLOATING) {
        all.push(number("height", tile.height));
    }
    if tile.direction != NONE {
        let direction = match tile.direction {
            HORIZONTAL => "horizontal",
            VERTICAL => "vertical",
            _ => "floating",
        };
        let tiles: Vec<_> = split(inside).map(|(child, inside)| text(child, inside, tile.direction)).collect();
        all.push(format!("\"layoutDirection\":\"{direction}\",\"tiles\":[{}]", tiles.join(",")));
    }
    if matches!(parent, HORIZONTAL | FLOATING) {
        all.push(number("width", tile.width));
    }
    if parent == FLOATING {
        all.extend([number("x", tile.x), number("y", tile.y)]);
    }
    format!("{{{}}}", all.join(","))
}

/// What everybody starts with: three columns, and the one in the middle is as wide as the others together.
pub fn start() -> Vec<Saved> {
    let tile = |width, direction, inside| Saved { x: f64::NAN, y: f64::NAN, width, height: f64::NAN, direction, inside };
    vec![tile(f64::NAN, HORIZONTAL, 3), tile(0.25, NONE, 0), tile(0.5, NONE, 0), tile(0.25, NONE, 0)]
}

/// The tiles in a text of the settings, first the one that is the whole screen. None at all if it has no layout, and
/// nothing if the text is broken.
pub fn read(text: &[u8]) -> Option<Vec<Saved>> {
    let mut list = Vec::new();
    if let Some(root) = Value::read(text)?.object() {
        add(&mut list, root);
    }
    if list.first().is_some_and(|root| root.direction == NONE) {
        list.clear();
    }
    Some(list)
}

fn add(list: &mut Vec<Saved>, tile: &Object) {
    let number = |name| tile.get(name).and_then(Value::number).unwrap_or(f64::NAN);
    let tiles = tile.get("tiles").and_then(Value::list).unwrap_or_default();
    let direction = match tile.get("layoutDirection").and_then(Value::text) {
        _ if tiles.is_empty() => NONE,
        Some(text) if text == "horizontal" => HORIZONTAL,
        Some(text) if text == "vertical" => VERTICAL,
        _ => FLOATING,
    };
    let at = list.len();
    list.push(Saved { x: number("x"), y: number("y"), width: number("width"), height: number("height"), direction, inside: 0 });
    for tile in tiles.iter().filter_map(Value::object) {
        add(list, tile);
    }
    list[at].inside = (list.len() - at - 1) as u32;
}

impl Saved {
    /// Where the tile goes in a layout, of which `free` is left. Tiles without a size get all of it, and some have no place.
    pub fn place(&self, direction: i32, free: Rect) -> Option<Rect> {
        let known = |value: f64| if value.is_nan() { 0.0 } else { value };
        let place = match direction {
            HORIZONTAL if !self.width.is_nan() => Rect { right: free.left + min(self.width, width(free)), ..free },
            VERTICAL if !self.height.is_nan() => Rect { bottom: free.top + min(self.height, height(free)), ..free },
            FLOATING => rect(known(self.x), known(self.y), known(self.width), known(self.height)),
            _ => free,
        };
        (!free.is_empty() && !place.is_empty()).then_some(place)
    }
}

/// What a new tile leaves for the next ones.
pub fn left_over(free: Rect, direction: i32, tile: Rect) -> Rect {
    match direction {
        HORIZONTAL => Rect { left: tile.right, ..free },
        VERTICAL => Rect { top: tile.bottom, ..free },
        _ => free,
    }
}

/// The last tile of a layout that isn't free, however wide or high the settings want it. It gets what is left.
pub fn last(tile: Rect, direction: i32, layout: Rect) -> Rect {
    match direction {
        VERTICAL => Rect { bottom: layout.bottom, ..tile },
        _ => Rect { right: layout.right, ..tile },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SCREEN;

    fn back(text: &str) -> String { write(&read(text.as_bytes()).unwrap()) }

    #[test]
    fn there_and_back() {
        for text in [
            r#"{"layoutDirection":"horizontal","tiles":[{"width":0.25},{"layoutDirection":"vertical","tiles":[{"height":0.5},{"height":0.5}],"width":0.5},{"width":0.25}]}"#,
            r#"{"layoutDirection":"floating","tiles":[{"height":0.3,"width":1,"x":0,"y":0.1}]}"#,
            r#"{"layoutDirection":"vertical","tiles":[{"height":1e-05}]}"#,
        ] {
            assert_eq!(back(text), text);
        }
        // An empty layout can be written, but it isn't one when it's read again.
        let root = Saved { x: 0.0, y: 0.0, width: 1.0, height: 1.0, direction: FLOATING, inside: 0 };
        assert_eq!(write(&[root]), r#"{"layoutDirection":"floating","tiles":[]}"#);
        assert!(read(write(&[root]).as_bytes()).unwrap().is_empty());
    }

    #[test]
    fn everybody_starts_with_three_columns() {
        assert_eq!(write(&start()), r#"{"layoutDirection":"horizontal","tiles":[{"width":0.25},{"width":0.5},{"width":0.25}]}"#);
    }

    #[test]
    fn odd_files() {
        for broken in ["", "{", "5", "{\"tiles\":[}"] {
            assert!(read(broken.as_bytes()).is_none(), "{broken}");
        }
        for nothing in ["{}", "[]", "[{\"tiles\":[{}]}]", "{\"tiles\":{}}", "{\"layoutDirection\":\"vertical\"}"] {
            assert!(read(nothing.as_bytes()).unwrap().is_empty(), "{nothing}");
        }
        // Only objects are tiles, and a direction nobody knows is a free one.
        let list = read(br#"{"tiles":[1,[{}],{"tiles":[null],"layoutDirection":7},{"width":"1"}]}"#).unwrap();
        assert_eq!(list.iter().map(|t| (t.direction, t.inside)).collect::<Vec<_>>(), [(FLOATING, 2), (FLOATING, 0), (NONE, 0)]);
        assert!(list[2].width.is_nan());
    }

    #[test]
    fn places() {
        let tile = Saved { x: 0.1, y: f64::NAN, width: 0.6, height: f64::NAN, direction: NONE, inside: 0 };
        let free = rect(0.5, 0.0, 0.5, 1.0);
        assert_eq!(tile.place(HORIZONTAL, free), Some(free));
        assert_eq!(tile.place(HORIZONTAL, SCREEN), Some(rect(0.0, 0.0, 0.6, 1.0)));
        assert_eq!(tile.place(VERTICAL, free), Some(free));
        assert_eq!(tile.place(FLOATING, free), None);
        let flat = Saved { width: 0.0, height: 0.2, ..tile };
        assert_eq!(flat.place(HORIZONTAL, free), None);
        assert_eq!(flat.place(VERTICAL, Rect { top: 1.0, ..free }), None);
        assert_eq!(Saved { width: 0.5, ..flat }.place(FLOATING, free), Some(rect(0.1, 0.0, 0.5, 0.2)));
        assert_eq!(left_over(SCREEN, HORIZONTAL, rect(0.0, 0.0, 0.6, 1.0)).left, 0.6);
        assert_eq!(left_over(SCREEN, VERTICAL, rect(0.0, 0.0, 0.6, 0.5)).top, 0.5);
        assert_eq!(left_over(SCREEN, FLOATING, free), SCREEN);
        assert_eq!(last(rect(0.5, 0.0, 0.1, 0.9), HORIZONTAL, SCREEN), rect(0.5, 0.0, 0.5, 0.9));
        assert_eq!(last(rect(0.5, 0.0, 0.1, 0.9), VERTICAL, SCREEN), rect(0.5, 0.0, 0.1, 1.0));
    }
}
