// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a surface is like after a commit: its size, the part of the buffer that it shows, which pixels are new, where it
//! takes input, and the order of the surfaces that belong to it.
use facet_geometry::{Answer, Number, Rect, Transform, View, from_unsorted_rects, intersected, scale, united};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// What the program said about its buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The part to show, in the buffer as it is after turning and scaling. Empty for all of it.
    pub source: Rect<f64>,
    /// How big to show it. Negative if the program leaves that open.
    pub destination: Size,
    pub width: i32,
    pub height: i32,
    /// How many pixels in a row make one of the surface.
    pub scale: i32,
    pub turn: Transform,
    /// Programs that scale themselves count in smaller steps than everybody else.
    pub program_scale: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    /// The pixels of the buffer that are shown.
    pub source: Rect<f64>,
    pub size: Size,
}

/// qRound
fn round(value: f64) -> i32 { (value + 0.5_f64.copysign(value)) as i32 }

fn one<T: Number>(bounds: Rect<T>) -> View<'static, T> { View { bounds, rects: &[] } }

/// The region that an answer stands for.
fn region<'a, T: Number>(answer: Answer<T>, left: View<'a, T>, right: View<'a, T>, out: &'a [Rect<T>]) -> View<'a, T> {
    match answer {
        Answer::Empty => one(Rect::default()),
        Answer::Left => left,
        Answer::Right => right,
        Answer::One(bounds) => one(bounds),
        Answer::Many(bounds) => View { bounds, rects: out },
    }
}

/// The part of a region inside of a rectangle, for regions that nobody else has.
fn cut<T: Number>(all: &View<T>, inside: Rect<T>, out: &mut Vec<Rect<T>>) -> Answer<T> {
    match intersected(all, &one(inside), out) {
        Answer::Left => {
            out.clear();
            out.extend_from_slice(all.rects);
            Answer::Many(all.bounds)
        }
        Answer::Right => Answer::One(inside),
        answer => answer,
    }
}

impl Look {
    pub fn shape(&self) -> Shape {
        let cropped = !self.source.is_empty();
        let source = if cropped {
            let (scale, r) = (f64::from(self.scale), self.source);
            let (left, top) = (r.left * scale, r.top * scale);
            let part = Rect::new(left, top, left + (r.right - r.left) * scale, top + (r.bottom - r.top) * scale);
            let (width, height) = self.turn.size((self.width, self.height));
            self.turn.rect(&part, (width.into(), height.into()))
        } else {
            self.buffer().into()
        };
        let (width, height) = if self.destination.width >= 0.0 && self.destination.height >= 0.0 {
            (self.destination.width, self.destination.height)
        } else if cropped {
            (self.source.right - self.source.left, self.source.bottom - self.source.top)
        } else {
            let part = |length: i32| f64::from(round(f64::from(length) / f64::from(self.scale)));
            self.turn.size((part(self.width), part(self.height)))
        };
        Shape { source, size: Size { width: width / self.program_scale, height: height / self.program_scale } }
    }

    fn buffer(&self) -> Rect<i32> { Rect::new(0, 0, self.width, self.height) }

    /// Which pixels of the buffer are new. The program may name them in the buffer, on the surface, or both.
    pub fn damage(&self, shape: &Shape, pixels: &View<i32>, surface: &View<f64>, out: &mut Vec<Rect<i32>>) -> Answer<i32> {
        let mut rects = Vec::new();
        let answer = clip(surface, self.program_scale, shape.size, &mut rects);
        let changed = region(answer, *surface, one(shape.size.rect()), &rects);
        let shown = self.turn.inverted().rect(&shape.source, (self.width.into(), self.height.into()));
        let (width, height) = (shown.right - shown.left, shown.bottom - shown.top);
        let (x, y) = (width / shape.size.width, height / shape.size.height);
        let place = |r: &Rect<f64>| self.turn.rect(&r.scaled(x, y), (width, height)).translated(shape.source.left, shape.source.top);
        let more: Vec<_> = changed.rects().iter().map(|r| place(r).rounded_out()).filter(|r| !r.is_empty()).collect();
        let (mut rects, mut all) = (Vec::new(), Vec::new());
        let more = region(from_unsorted_rects(&more, &mut rects), *pixels, *pixels, &rects);
        let all = region(united(pixels, &more, &mut all), *pixels, more, &all);
        cut(&all, self.buffer(), out)
    }
}

impl Size {
    fn rect(self) -> Rect<f64> { Rect::new(0.0, 0.0, self.width, self.height) }
}

/// Where a surface of this size takes input, or hides what is behind it. The answer's right side is the whole surface.
pub fn clip(area: &View<f64>, program_scale: f64, size: Size, out: &mut Vec<Rect<f64>>) -> Answer<f64> {
    let factor = 1.0 / program_scale;
    if factor == 1.0 {
        return intersected(area, &one(size.rect()), out);
    }
    let (mut bounds, mut rects) = (area.bounds, area.rects.to_vec());
    scale(&mut bounds, &mut rects, factor, factor);
    cut(&View { bounds, rects: &rects }, size.rect(), out)
}

/// What the colors of a buffer mean if its program doesn't say.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// How to get to red, green and blue, as in `YUVMatrixCoefficients`.
    pub matrix: i32,
    /// Black and white are not the lowest and highest number.
    pub limited: bool,
    /// It's in high dynamic range, not in sRGB.
    pub bright: bool,
}

/// `format`: how the pixels are stored, as in `drm_fourcc.h`, or 0. Videos have their own kinds.
pub fn colors(format: u32) -> Colors {
    match &format.to_le_bytes() {
        b"NV12" | b"XYUV" => Colors { matrix: 2, limited: true, bright: false },
        b"P010" => Colors { matrix: 3, limited: true, bright: true },
        _ => Colors { matrix: 0, limited: false, bright: false },
    }
}

/// Where a surface goes among those that belong to the same one.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// In front of the surface that they belong to, or behind it.
    pub above: bool,
    pub index: usize,
}

/// `below` and `above` go from the back to the front, without the surface that moves. `anchor` is the one next to its new
/// place, or nothing for the one in the middle that they all belong to.
pub fn place(below: &[usize], above: &[usize], anchor: Option<usize>, in_front: bool) -> Option<Place> {
    let middle = below.len();
    let at = match anchor {
        None => middle,
        Some(anchor) => above.iter().position(|&s| s == anchor).map(|i| middle + 1 + i).or_else(|| below.iter().position(|&s| s == anchor))?,
    };
    let at = at + usize::from(in_front);
    Some(if at > middle { Place { above: true, index: at - middle - 1 } } else { Place { above: false, index: at } })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: Size = Size { width: -1.0, height: -1.0 };
    const PLAIN: Look =
        Look { source: Rect { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 }, destination: OPEN, width: 300, height: 200, scale: 1, turn: Transform::Normal, program_scale: 1.0 };
    fn size(width: f64, height: f64) -> Size { Size { width, height } }

    #[test]
    fn shapes() {
        let whole = Rect::new(0.0, 0.0, 300.0, 200.0);
        assert_eq!(PLAIN.shape(), Shape { source: whole, size: size(300.0, 200.0) });
        assert_eq!(Look { scale: 2, ..PLAIN }.shape(), Shape { source: whole, size: size(150.0, 100.0) });
        assert_eq!(Look { turn: Transform::Rotate90, ..PLAIN }.shape(), Shape { source: whole, size: size(200.0, 300.0) });
        assert_eq!(Look { destination: size(30.0, 0.0), program_scale: 2.0, ..PLAIN }.shape().size, size(15.0, 0.0));
        // A buffer that doesn't fit the scale is rounded, and may come to nothing
        assert_eq!(Look { scale: 7, ..PLAIN }.shape().size, size(43.0, 29.0));
        assert_eq!(Look { width: 1, scale: 3, ..PLAIN }.shape().size, size(0.0, 67.0));
    }

    #[test]
    fn cropping() {
        let look = Look { source: Rect::new(10.0, 20.0, 60.0, 50.0), scale: 2, ..PLAIN };
        assert_eq!(look.shape(), Shape { source: Rect::new(20.0, 40.0, 120.0, 100.0), size: size(50.0, 30.0) });
        assert_eq!(Look { destination: size(500.0, 300.0), ..look }.shape().size, size(500.0, 300.0));
        let turned = Look { turn: Transform::Rotate90, scale: 1, ..look }.shape();
        assert_eq!(turned.source, Rect::new(20.0, 140.0, 50.0, 190.0));
        assert_eq!(turned.size, size(50.0, 30.0));
    }

    fn damage(look: Look, pixels: &[Rect<i32>], surface: &[Rect<f64>]) -> Vec<Rect<i32>> {
        let (mut a, mut b, mut out) = (Vec::new(), Vec::new(), Vec::new());
        let nothing = one(Rect::default());
        let pixels = region(from_unsorted_rects(pixels, &mut a), nothing, nothing, &a);
        let surface = region(from_unsorted_rects(surface, &mut b), one(Rect::default()), one(Rect::default()), &b);
        let answer = look.damage(&look.shape(), &pixels, &surface, &mut out);
        assert!(!matches!(answer, Answer::Left | Answer::Right));
        region(answer, nothing, nothing, &out).rects().to_vec()
    }

    #[test]
    fn new_pixels() {
        let (pixel, spot) = (Rect::new(5, 5, 20, 20), Rect::new(10.0, 10.0, 20.0, 20.0));
        assert_eq!(damage(PLAIN, &[], &[]), []);
        assert_eq!(damage(PLAIN, &[pixel], &[]), [pixel]);
        assert_eq!(damage(PLAIN, &[], &[spot]), [Rect::new(10, 10, 20, 20)]);
        assert_eq!(damage(Look { scale: 2, ..PLAIN }, &[], &[spot]), [Rect::new(20, 20, 40, 40)]);
        // Programs often say that everything is new, with a number that is too big
        assert_eq!(damage(PLAIN, &[Rect::new(0, 0, i32::MAX, i32::MAX)], &[]), [Rect::new(0, 0, 300, 200)]);
        assert_eq!(damage(PLAIN, &[], &[Rect::new(0.0, 0.0, 1e9, 1e9)]), [Rect::new(0, 0, 300, 200)]);
        // Turned, the top of the surface is a side of the buffer
        assert_eq!(damage(Look { turn: Transform::Rotate90, ..PLAIN }, &[], &[Rect::new(0.0, 0.0, 200.0, 10.0)]), [Rect::new(0, 0, 10, 200)]);
        // Half a pixel is a whole one
        assert_eq!(damage(Look { destination: size(200.0, 200.0), ..PLAIN }, &[], &[Rect::new(1.0, 0.0, 2.0, 1.0)]), [Rect::new(1, 0, 3, 1)]);
        assert_eq!(damage(PLAIN, &[pixel, Rect::new(50, 5, 60, 20)], &[Rect::new(20.0, 5.0, 50.0, 20.0)]), [Rect::new(5, 5, 60, 20)]);
        assert_eq!(damage(Look { width: 1, scale: 3, ..PLAIN }, &[Rect::new(0, 0, 1, 1)], &[spot]), [Rect::new(0, 0, 1, 1)]);
    }

    #[test]
    fn clipping() {
        let clipped = |area: View<f64>, scale: f64| {
            let mut out = Vec::new();
            let answer = clip(&area, scale, size(100.0, 50.0), &mut out);
            region(answer, area, one(size(100.0, 50.0).rect()), &out).rects().to_vec()
        };
        let whole = [Rect::new(0.0, 0.0, 100.0, 50.0)];
        assert_eq!(clipped(one(Rect::infinite()), 1.0), whole);
        assert_eq!(clipped(one(Rect::infinite()), 1.5), whole);
        assert_eq!(clipped(one(Rect::default()), 2.0), []);
        assert_eq!(clipped(one(Rect::new(10.0, 10.0, 30.0, 200.0)), 2.0), [Rect::new(5.0, 5.0, 15.0, 50.0)]);
        // Several rectangles that all fit stay as they are
        let two = [Rect::new(0.0, 0.0, 10.0, 10.0), Rect::new(20.0, 0.0, 30.0, 10.0)];
        let view = View { bounds: Rect::new(0.0, 0.0, 30.0, 10.0), rects: &two };
        assert_eq!(clipped(view, 1.0), two);
        assert_eq!(clipped(view, 2.0), two.map(|r| r.scaled(0.5, 0.5)));
    }

    #[test]
    fn meanings_of_colors() {
        assert_eq!(colors(0), Colors { matrix: 0, limited: false, bright: false });
        assert_eq!(colors(0x3231564e), Colors { matrix: 2, limited: true, bright: false });
        assert_eq!(colors(0x30313050), Colors { matrix: 3, limited: true, bright: true });
    }

    #[test]
    fn order() {
        let at = |above, index| Some(Place { above, index });
        let (below, above) = ([1, 2], [3, 4]);
        assert_eq!(place(&below, &above, None, true), at(true, 0));
        assert_eq!(place(&below, &above, None, false), at(false, 2));
        assert_eq!(place(&below, &above, Some(1), false), at(false, 0));
        assert_eq!(place(&below, &above, Some(2), true), at(false, 2));
        assert_eq!(place(&below, &above, Some(3), false), at(true, 0));
        assert_eq!(place(&below, &above, Some(4), true), at(true, 2));
        assert_eq!(place(&below, &above, Some(9), true), None);
        assert_eq!(place(&[], &[], None, false), at(false, 0));
    }
}
