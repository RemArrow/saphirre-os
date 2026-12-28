// SPDX-FileCopyrightText: 2011 Arthur Arlt <a.arlt@stud.uni-heidelberg.de>
// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the screen ends, and what happens when the pointer gets there.
#![forbid(unsafe_code)]
mod attempt;
mod layout;
mod ready;
#[cfg(test)]
mod tests;

pub use attempt::{Attempt, Contact, Patience};
pub use layout::{Part, Parts, Screen};
pub use ready::{Settings, Use, Uses, action, purpose};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pixel {
    pub x: i32,
    pub y: i32,
}

/// ElectricBorder, clockwise from the top. Any other value is no edge.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Border(pub i32);
pub const TOP: Border = Border(0);
pub const TOP_RIGHT: Border = Border(1);
pub const RIGHT: Border = Border(2);
pub const BOTTOM_RIGHT: Border = Border(3);
pub const BOTTOM: Border = Border(4);
pub const BOTTOM_LEFT: Border = Border(5);
pub const LEFT: Border = Border(6);
pub const TOP_LEFT: Border = Border(7);

impl Border {
    fn left(self) -> bool { matches!(self, LEFT | TOP_LEFT | BOTTOM_LEFT) }
    fn right(self) -> bool { matches!(self, RIGHT | TOP_RIGHT | BOTTOM_RIGHT) }
    fn top(self) -> bool { matches!(self, TOP | TOP_LEFT | TOP_RIGHT) }
    fn bottom(self) -> bool { matches!(self, BOTTOM | BOTTOM_LEFT | BOTTOM_RIGHT) }
}
