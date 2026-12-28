// SPDX-FileCopyrightText: 2013, 2016 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who decides how the pointer looks, and its shapes while something is dragged or scrolls on its own.

/// What is going on. The first thing that is true decides.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    pub locked: bool,
    pub dragging: bool,
    pub selecting: bool,
    pub effects: bool,
    pub pulling: bool,
    pub frame: bool,
    pub scrolling: bool,
    /// There is a program under the pointer.
    pub program: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Program,
    Drag,
    Selection,
    Effects,
    Pull,
    Frame,
    Scroll,
    Arrow,
}

impl Scene {
    pub fn source(self) -> Source {
        match self {
            // The lock screen is a program, too.
            Scene { locked: true, .. } => Source::Program,
            Scene { dragging: true, .. } => Source::Drag,
            Scene { selecting: true, .. } => Source::Selection,
            Scene { effects: true, .. } => Source::Effects,
            Scene { pulling: true, .. } => Source::Pull,
            Scene { frame: true, .. } => Source::Frame,
            Scene { scrolling: true, .. } => Source::Scroll,
            Scene { program: true, .. } => Source::Program,
            _ => Source::Arrow,
        }
    }
}

/// The numbers of `Qt::CursorShape`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Vertical = 5,
    Horizontal = 6,
    AllAround = 9,
    Forbidden = 14,
    ClosedHand = 18,
    Copy = 19,
    Move = 20,
}

/// While something is dragged. `action` is a `DnDAction`; for the one that asks later, no theme has a picture.
pub fn drag(accepted: bool, action: u32) -> Shape {
    match action {
        _ if !accepted => Shape::Forbidden,
        1 => Shape::Copy,
        2 => Shape::Move,
        _ => Shape::ClosedHand,
    }
}

/// How fast it scrolls on its own, in both directions.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    pub horizontal: f64,
    pub vertical: f64,
}

impl Scroll {
    /// Something that stops in one direction has stopped altogether.
    pub fn turn(&mut self, sideways: bool, delta: f64) -> Shape {
        if delta == 0.0 {
            *self = Scroll::default();
            return Shape::AllAround;
        }
        let (this, other, shape) =
            if sideways { (&mut self.horizontal, self.vertical, Shape::Horizontal) } else { (&mut self.vertical, self.horizontal, Shape::Vertical) };
        *this = delta;
        if other != 0.0 { Shape::AllAround } else { shape }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_decides() {
        let nothing = Scene::default();
        assert_eq!(nothing.source(), Source::Arrow);
        assert_eq!(Scene { program: true, ..nothing }.source(), Source::Program);
        assert_eq!(Scene { program: true, scrolling: true, ..nothing }.source(), Source::Scroll);
        assert_eq!(Scene { frame: true, pulling: true, ..nothing }.source(), Source::Pull);
        assert_eq!(Scene { selecting: true, effects: true, dragging: true, ..nothing }.source(), Source::Drag);
        assert_eq!(Scene { locked: true, dragging: true, ..nothing }.source(), Source::Program);
    }

    #[test]
    fn shapes() {
        assert_eq!([0, 1, 2, 4].map(|action| drag(true, action)), [Shape::ClosedHand, Shape::Copy, Shape::Move, Shape::ClosedHand]);
        assert_eq!(drag(false, 1), Shape::Forbidden);
        let mut scroll = Scroll::default();
        assert_eq!(scroll.turn(true, 2.0), Shape::Horizontal);
        assert_eq!(scroll.turn(false, -1.0), Shape::AllAround);
        assert_eq!(scroll, Scroll { horizontal: 2.0, vertical: -1.0 });
        assert_eq!(scroll.turn(true, 0.0), Shape::AllAround);
        assert_eq!(scroll.turn(false, 1.0), Shape::Vertical);
    }
}
