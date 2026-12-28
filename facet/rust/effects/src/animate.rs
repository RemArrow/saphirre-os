// SPDX-FileCopyrightText: 2011 Thomas Lübking <thomas.luebking@web.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What animated windows look like in between, and which part of the screen has to be drawn again for it.
use facet_geometry::{Point, Rect};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attribute {
    Opacity,
    Brightness,
    Saturation,
    Scale,
    Rotation,
    Position,
    Size,
    Translation,
    Clip,
    /// An effect draws it in its own way.
    Generic,
    CrossFade,
    Shader,
    ShaderUniform,
}

/// What people who look for a mistake get to see. Only those have a name that are as old as the first of them.
pub fn name(attribute: u32) -> &'static str {
    const NAMES: [&str; 9] = ["Opacity", "Brightness", "Saturation", "Scale", "Rotation", "Position", "Size", "Translation", "Clip"];
    NAMES.get(attribute as usize).unwrap_or(&" ")
}

/// A value for each direction, as `KWin::FPx2`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub at: [f32; 2],
    pub given: bool,
}

/// Which side of a window an animation refers to, and which values are relative to something. As in `AnimationEffect`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meta(pub u32);

const RIGHT: u32 = 4;
const BOTTOM: u32 = 8;
/// Where the anchor for the start and the one for the end begin.
const ANCHORS: [u32; 2] = [5, 0];
const RELATIVE: u32 = 10;

impl Meta {
    fn anchor(self, end: usize) -> u32 { self.0 >> ANCHORS[end] & 0x1f }
    fn set_anchor(&mut self, end: usize, anchor: u32) { self.0 = self.0 & !(0x1f << ANCHORS[end]) | anchor << ANCHORS[end]; }

    /// Where the number for one of `AnimationEffect::MetaType` is, and how large it can be.
    fn place(kind: u32) -> Option<(u32, u32)> {
        match kind {
            0 | 1 => Some((ANCHORS[kind as usize], 0x1f)),
            2..=5 => Some((RELATIVE + kind - 2, 1)),
            6 => Some((RELATIVE, 3)),
            _ => None,
        }
    }

    pub fn get(self, kind: u32) -> u32 { Self::place(kind).map_or(0, |(shift, most)| self.0 >> shift & most) }

    pub fn set(&mut self, kind: u32, value: u32) {
        if let Some((shift, most)) = Self::place(kind) {
            // Some are just yes or no, and take any number for yes.
            let value = if most == 1 { u32::from(value != 0) } else { value & most };
            self.0 = self.0 & !(most << shift) | value << shift;
        }
    }

    fn is_relative(self, end: usize, axis: usize) -> bool { self.0 >> (RELATIVE as usize + 2 * end + axis) & 1 == 1 }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub attribute: Attribute,
    pub meta: Meta,
    pub from: Pair,
    pub to: Pair,
}

/// Left and right, or top and bottom.
fn along(rect: &Rect<f64>, axis: usize) -> (f64, f64) { if axis == 0 { (rect.left, rect.right) } else { (rect.top, rect.bottom) } }

fn length(rect: &Rect<f64>, axis: usize) -> f64 {
    let (start, end) = along(rect, axis);
    end - start
}

/// The place that an anchor names: one of the sides, or the middle.
fn anchor(rect: &Rect<f64>, axis: usize, anchor: u32) -> f64 {
    let (start, end) = along(rect, axis);
    match anchor >> axis {
        sides if sides & 1 != 0 => start,
        sides if sides & RIGHT != 0 => end,
        _ => start + (end - start) / 2.0,
    }
}

/// How much of a window's size it has to move for the anchor to stay where it is while it is scaled.
fn compensation(meta: Meta, axis: usize, scale: f32) -> f32 {
    let missing = 1.0 - f64::from(scale);
    match meta.0 >> axis {
        sides if sides & 1 != 0 => 0.0,
        sides if sides & RIGHT != 0 => missing as f32,
        _ => (0.5 * missing) as f32,
    }
}

impl Attribute {
    /// Completes the values of an animation that begins: relative ones become real, and missing ones get what the window
    /// has anyway. `ends` are the start and the target, and either may be left out.
    pub fn complete(self, meta: &mut Meta, ends: [Option<&mut Pair>; 2], screen: &Rect<f64>, window: &Rect<f64>) {
        use Attribute::*;
        for (end, pair) in ends.into_iter().enumerate() {
            let Some(pair) = pair else { continue };
            if pair.given {
                for (axis, given) in pair.at.iter_mut().enumerate() {
                    if meta.is_relative(end, axis) {
                        let value = f64::from(*given);
                        *given = match self {
                            Scale => value * length(screen, axis) / length(window, axis),
                            Position => along(screen, axis).0 + value * length(screen, axis),
                            Size => value * length(screen, axis),
                            Translation => value * length(window, axis),
                            _ => continue,
                        } as f32;
                    }
                }
                continue;
            }
            pair.at = match self {
                Opacity | Brightness | Saturation | Scale | Clip => [1.0, 1.0],
                Rotation | Translation => [0.0, 0.0],
                Position => [window.right as f32, window.bottom as f32],
                Size => [length(window, 0) as f32, length(window, 1) as f32],
                CrossFade => [end as f32, pair.at[1]],
                Generic | Shader | ShaderUniform => continue,
            };
            pair.given = true;
            match self {
                Rotation | Clip => meta.set_anchor(end, meta.anchor(1 - end)),
                Position => meta.set_anchor(end, RIGHT | BOTTOM),
                _ => {}
            }
        }
    }
}

/// How a window is moved and scaled.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub by: Point,
    pub scale: Point,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub angle: f64,
    pub around: Point,
}

impl Change {
    fn between(&self, axis: usize, progress: f64) -> f32 { (f64::from(self.from.at[axis]) + progress * f64::from(self.to.at[axis] - self.from.at[axis])) as f32 }
    fn ratio(&self, axis: usize, progress: f32) -> f32 { self.from.at[axis] + progress * (self.to.at[axis] - self.from.at[axis]) }

    /// For animations that move or scale. `value` is what the curve says, and `progress` the same, but 0 before the start.
    pub fn motion(&self, value: f64, progress: f32, window: &Rect<f64>) -> Motion {
        let (mut by, mut scale) = ([0.0; 2], [1.0; 2]);
        for axis in 0..2 {
            let size = length(window, axis);
            if self.attribute == Attribute::Translation {
                by[axis] = self.between(axis, value).into();
                continue;
            }
            // Less than 0 leaves this direction alone.
            if !(self.from.at[axis] >= 0.0 && self.to.at[axis] >= 0.0) {
                continue;
            }
            if self.attribute == Attribute::Position {
                let [from, to] = [0, 1].map(|end| anchor(window, axis, self.meta.anchor(end)));
                by[axis] = f64::from(self.between(axis, value)) - (from + f64::from(progress) * (to - from));
                continue;
            }
            let factor = if self.attribute == Attribute::Size { (f64::from(self.ratio(axis, progress)) / size) as f32 } else { self.between(axis, value) };
            by[axis] = f64::from(compensation(self.meta, axis, factor)) * size;
            scale[axis] = factor.into();
        }
        Motion { by: Point { x: by[0], y: by[1] }, scale: Point { x: scale[0], y: scale[1] } }
    }

    /// The place to turn around counts from the window's corner.
    pub fn turn(&self, progress: f32, window: &Rect<f64>) -> Turn {
        let own = Rect::new(0.0, 0.0, length(window, 0), length(window, 1));
        let around = [0, 1].map(|axis| {
            let [from, to] = [0, 1].map(|end| anchor(&own, axis, self.meta.anchor(end)));
            from + f64::from(progress) * (to - from)
        });
        Turn { angle: self.ratio(0, progress).into(), around: Point { x: around[0], y: around[1] } }
    }

    /// The part of a window that can be seen.
    pub fn clip(&self, window: &Rect<i32>, progress: f32) -> Rect<i32> {
        let mut clip = [0; 4];
        for axis in 0..2 {
            let (start, end) = if axis == 0 { (window.left, window.right) } else { (window.top, window.bottom) };
            let ratio = self.ratio(axis, progress);
            let shrinks = self.from.at[axis] < 1.0 || self.to.at[axis] < 1.0;
            let size = if shrinks { ((end - start) as f32 * ratio) as i32 } else { end - start };
            // The middle of the visible part goes from one anchor to the other, as far inside as it is large.
            let inside = Rect::new(f64::from(start + size / 2), 0.0, f64::from(end + -(size + 1) / 2), 0.0);
            let [from, to] = [0, 1].map(|end| anchor(&inside, 0, self.meta.anchor(end) >> axis));
            let first = (from + f64::from(ratio) * (to - from)) as i32 - size / 2;
            (clip[axis], clip[axis + 2]) = (first, first + size);
        }
        Rect::new(clip[0], clip[1], clip[2], clip[3])
    }
}

/// An animation that has started.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Running {
    pub change: Change,
    /// The lowest and highest progress on its curve. Some go beyond the start or the target for a moment.
    pub reaches: [f64; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extent {
    Nothing,
    /// The rectangle that comes with it.
    Window,
    AllScreens,
    /// Also what other windows do may change.
    Scene,
}

/// Where the animations of a window can be seen, until they end. `frame` is the window, `expanded` also has its shadow.
pub fn extent(running: &[Running], frame: &Rect<f64>, expanded: &Rect<f64>) -> (Extent, Rect<f64>) {
    let nowhere = Rect::default();
    let has = |attribute| running.iter().any(|animation| animation.change.attribute == attribute);
    if running.is_empty() {
        return (Extent::Nothing, nowhere);
    } else if has(Attribute::Generic) {
        return (Extent::Scene, nowhere);
    } else if has(Attribute::Rotation) {
        return (Extent::AllScreens, nowhere);
    }
    // Everything moves and scales evenly with its own progress, so the window is furthest out when each animation is at one
    // of its ends. These are all the ways to combine them.
    let mut states = vec![([0.0; 2], [1.0; 2])];
    for Running { change, reaches } in running {
        if !matches!(change.attribute, Attribute::Translation | Attribute::Position | Attribute::Scale | Attribute::Size) {
            continue;
        }
        if states.len() == 64 {
            return (Extent::AllScreens, nowhere); // Nobody does that.
        }
        let ends = reaches.map(|progress| change.motion(progress, progress as f32, frame));
        states = states.iter().flat_map(|(by, scale)| ends.map(|end| ([by[0] + end.by.x, by[1] + end.by.y], [scale[0] * end.scale.x, scale[1] * end.scale.y]))).collect();
    }
    if states.len() == 1 {
        return (Extent::Window, *expanded);
    }
    let [(left, right), (top, bottom)] = [0, 1].map(|axis| {
        let (corner, (start, end)) = (along(frame, axis).0, along(expanded, axis));
        let edges = states.iter().flat_map(|(by, scale)| [start, end].map(|edge| corner + by[axis] + (edge - corner) * scale[axis]));
        edges.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), edge| (low.min(edge), high.max(edge)))
    });
    if ![left, top, right, bottom].iter().all(|edge| edge.is_finite()) {
        return (Extent::AllScreens, nowhere); // Something has no size yet.
    }
    // One pixel for soft edges and rounding.
    let all = Rect::new(left - 1.0, top - 1.0, right + 1.0, bottom + 1.0);
    (Extent::Window, all)
}
