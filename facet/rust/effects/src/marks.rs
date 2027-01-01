// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2007 Christian Nitschkowski <christian.nitschkowski@kdemail.net>
// SPDX-FileCopyrightText: 2023 Andrew Shark <ashark at linuxcomp.ru>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing on the screen with the mouse or with fingers, while some keys are held.
use crate::pointer::{self, Vertex};
use crate::slideback::same;
use facet_geometry::{Point, Rect};
use std::collections::{BTreeMap, BTreeSet};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pen {
    #[default]
    None,
    Free,
    Arrow,
}

/// Which one the keys that are held choose, each of them a bit. One without keys is never chosen.
pub fn pen(held: u32, free: u32, arrow: u32) -> Pen {
    match held {
        0 => Pen::None,
        keys if keys == free => Pen::Free,
        keys if keys == arrow => Pen::Arrow,
        _ => Pen::None,
    }
}

/// What has to be drawn again
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum New { Nothing, Area, All }

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    pub new: New,
    pub area: Rect<i32>,
    /// The finger belongs to this, so nobody else gets to see it.
    pub is_taken: bool,
    /// It came down although it was already there.
    pub was_there: bool,
}

impl Drawn {
    fn none(is_taken: bool) -> Drawn { Drawn { new: New::Nothing, area: Rect::new(0, 0, 0, 0), is_taken, was_there: false } }
    fn all(is_taken: bool) -> Drawn { Drawn { new: New::All, ..Drawn::none(is_taken) } }
}

type Line = Vec<Point>;

const MOUSE: i32 = 0;

#[derive(Default)]
pub struct Marks {
    pen: Pen,
    done: Vec<Line>,
    /// What is being drawn, by the mouse or by a finger, whose number is one higher here
    now: BTreeMap<i32, Line>,
    /// Those that belong to this until they leave, even if the keys have been let go of
    fingers: BTreeSet<i32>,
}

fn is_line(line: &Line) -> bool { line.len() >= 2 }

impl Marks {
    /// The mouse moved, or keys changed.
    pub fn mouse(&mut self, pen: Pen, at: Point, width: i32) -> Drawn {
        let ends = self.choose(pen);
        let drawn = self.draw(MOUSE, at, width);
        if ends { Drawn::all(false) } else { drawn }
    }

    /// Returns whether everything ended.
    fn choose(&mut self, pen: Pen) -> bool {
        if pen == std::mem::replace(&mut self.pen, pen) {
            return false;
        }
        if pen == Pen::None {
            self.done.extend(std::mem::take(&mut self.now).into_values().filter(is_line));
            return true;
        }
        // The other one goes on from there.
        for line in self.now.values_mut().filter(|line| is_line(line)) {
            let end = line[line.len() - 1];
            self.done.push(std::mem::replace(line, vec![end]));
        }
        false
    }

    fn draw(&mut self, who: i32, at: Point, width: i32) -> Drawn {
        if self.pen == Pen::None {
            return Drawn::none(true);
        }
        let line = self.now.entry(who).or_default();
        let last = line.last().copied().unwrap_or(at);
        if line.is_empty() {
            line.push(at);
        }
        if same(last, at) {
            return Drawn::none(true);
        }
        if self.pen == Pen::Arrow {
            *line = pointer::arrow(at, line[0]).to_vec();
            return Drawn::all(true);
        }
        line.push(at);
        Drawn { new: New::Area, area: pointer::mark_area(at, last, width), ..Drawn::none(true) }
    }

    pub fn down(&mut self, finger: i32, at: Point, width: i32) -> Drawn {
        if self.pen == Pen::None {
            return Drawn::none(false);
        }
        if !self.fingers.insert(finger) {
            return Drawn { was_there: true, ..Drawn::none(true) };
        }
        self.draw(finger.wrapping_add(1), at, width)
    }

    pub fn motion(&mut self, finger: i32, at: Point, width: i32) -> Drawn {
        if self.pen == Pen::None {
            return Drawn::none(self.fingers.contains(&finger));
        }
        self.draw(finger.wrapping_add(1), at, width)
    }

    pub fn up(&mut self, finger: i32) -> Drawn {
        let line = if self.pen == Pen::None { None } else { self.now.remove(&finger.wrapping_add(1)).filter(is_line) };
        let is_taken = self.fingers.remove(&finger);
        let drawn = if line.is_some() { Drawn::all(is_taken) } else { Drawn::none(is_taken) };
        self.done.extend(line);
        drawn
    }

    /// No finger will be heard of again, and what they were drawing wasn't meant. The mouse goes on.
    pub fn cancel(&mut self) -> Drawn {
        let before = self.now.len();
        self.now.retain(|&who, _| who == MOUSE);
        self.fingers.clear();
        if self.now.len() < before { Drawn::all(false) } else { Drawn::none(false) }
    }

    pub fn clear(&mut self) {
        self.done.clear();
        self.now.clear();
    }

    /// What is being drawn goes first. Returns whether there was anything.
    pub fn clear_last(&mut self) -> bool {
        if self.now.is_empty() {
            return self.done.pop().is_some();
        }
        self.now.clear();
        true
    }

    pub fn is_empty(&self) -> bool { self.done.is_empty() && self.now.is_empty() }

    /// Whether there is more than a point where something has just begun
    pub fn is_visible(&self) -> bool { !self.done.is_empty() || self.now.values().any(is_line) }

    /// Hands out every line, in pixels.
    pub fn lines(&self, scale: f64, mut take: impl FnMut(&[Vertex])) {
        let mut pixels = Vec::new();
        for line in self.done.iter().chain(self.now.values()) {
            pixels.clear();
            pixels.extend(line.iter().map(|point| Vertex((point.x * scale) as f32, (point.y * scale) as f32)));
            take(&pixels);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(x: f64, y: f64) -> Point { Point { x, y } }

    fn lines(marks: &Marks) -> Vec<Vec<(f32, f32)>> {
        let mut all = Vec::new();
        marks.lines(2.0, |line| all.push(line.iter().map(|&Vertex(x, y)| (x, y)).collect()));
        all
    }

    #[test]
    fn keys_choose_the_pen() {
        assert_eq!([(3, 3, 4), (4, 3, 4), (7, 3, 4), (0, 0, 4), (4, 4, 4)].map(|(held, free, arrow)| pen(held, free, arrow)),
            [Pen::Free, Pen::Arrow, Pen::None, Pen::None, Pen::Free]);
    }

    #[test]
    fn a_line_and_an_arrow_from_its_end() {
        let mut marks = Marks::default();
        assert_eq!(marks.mouse(Pen::Free, at(1.0, 1.0), 3).new, New::Nothing);
        assert!(!marks.is_visible() && !marks.is_empty());
        assert_eq!(marks.mouse(Pen::Free, at(1.0, 1.0), 3).new, New::Nothing);
        let drawn = marks.mouse(Pen::Free, at(5.0, 2.0), 3);
        assert_eq!((drawn.new, drawn.area), (New::Area, Rect::new(-2, -2, 8, 5)));
        assert_eq!(marks.mouse(Pen::Arrow, at(5.0, 9.0), 3).new, New::All);
        assert_eq!((lines(&marks)[0].clone(), lines(&marks)[1].len()), (vec![(2.0, 2.0), (10.0, 4.0)], 6));
        assert_eq!(lines(&marks)[1][..2], [(10.0, 4.0), (10.0, 18.0)]);
        assert_eq!(marks.mouse(Pen::None, at(0.0, 0.0), 3).new, New::All);
        assert_eq!(marks.mouse(Pen::None, at(0.0, 0.0), 3).new, New::Nothing);
        assert!(marks.clear_last() && marks.is_visible() && marks.clear_last() && !marks.clear_last() && marks.is_empty());
    }

    #[test]
    fn fingers_belong_here_until_they_leave() {
        let mut marks = Marks::default();
        assert!(!marks.down(1, at(0.0, 0.0), 1).is_taken && !marks.motion(1, at(0.0, 0.0), 1).is_taken);
        marks.mouse(Pen::Free, at(0.0, 0.0), 1);
        // One that was there before isn't taken when it leaves, although it draws.
        assert!(marks.motion(1, at(0.0, 0.0), 1).is_taken && marks.motion(1, at(9.0, 0.0), 1).is_taken);
        assert_eq!(marks.up(1), Drawn::all(false));
        assert!(!marks.down(i32::MAX, at(3.0, 3.0), 1).was_there && marks.down(i32::MAX, at(4.0, 4.0), 1).was_there);
        marks.mouse(Pen::None, at(0.0, 0.0), 1);
        assert!(marks.motion(i32::MAX, at(0.0, 0.0), 1).is_taken && marks.up(i32::MAX).is_taken && !marks.up(i32::MAX).is_taken);
        assert_eq!(lines(&marks), [[(0.0, 0.0), (18.0, 0.0)]]);
        marks.clear();
        assert!(marks.is_empty());
    }

    #[test]
    fn cancelled_fingers_leave_nothing() {
        let mut marks = Marks::default();
        marks.mouse(Pen::Free, at(0.0, 0.0), 1);
        marks.mouse(Pen::Free, at(1.0, 0.0), 1);
        marks.down(1, at(5.0, 5.0), 1);
        marks.motion(1, at(9.0, 5.0), 1);
        assert_eq!(marks.cancel(), Drawn::all(false));
        assert_eq!(marks.cancel(), Drawn::none(false));
        // The same finger begins anew, and what the mouse draws is still there.
        assert!(!marks.down(1, at(20.0, 20.0), 1).was_there);
        marks.motion(1, at(21.0, 20.0), 1);
        marks.up(1);
        assert_eq!(lines(&marks), [vec![(40.0, 40.0), (42.0, 40.0)], vec![(0.0, 0.0), (2.0, 0.0)]]);
    }
}
