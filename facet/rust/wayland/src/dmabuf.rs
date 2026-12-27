// SPDX-FileCopyrightText: 2018 Fredrik Höglund <fredrik@kde.org>
// SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2021-2026 Xaver Hugl <xaver.hugl@kde.org>
// SPDX-FileCopyrightText: 2014, 2015 Collabora, Ltd.
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Pictures that programs draw on the graphics card: whether what they say about the memory can be true.

/// A picture has up to four parts, each in its own memory or in a place of the same one.
pub const PLANES: usize = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Plane {
    pub set: bool,
    pub offset: u32,
    /// Bytes from one line to the next
    pub stride: u32,
    /// How big its memory is, or -1 if the kernel can't tell
    pub size: i64,
    pub modifier: u64,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum AddFault {
    #[default]
    None,
    Index,
    Taken,
}

/// Whether a plane can be the one with this number.
pub fn add(planes: &[Plane; PLANES], index: u32) -> AddFault {
    match planes.get(index as usize) {
        None => AddFault::Index,
        Some(plane) if plane.set => AddFault::Taken,
        Some(_) => AddFault::None,
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Fault {
    #[default]
    None,
    NoPlanes,
    /// There is a later one, but not this one.
    Missing,
    /// Nothing to see
    Empty,
    /// The numbers don't fit in 32 bits.
    Overflow,
    /// It begins or ends behind the end of the memory.
    Offset,
    Stride,
    Height,
    /// All planes have to be laid out in the same way.
    Modifiers,
}

/// The first fault, and the plane it's about. `modifier`: the one that was named last.
pub fn check(planes: &[Plane; PLANES], modifier: u64, width: u32, height: u32) -> (Fault, usize) {
    let count = planes.iter().filter(|plane| plane.set).count();
    if count == 0 {
        return (Fault::NoPlanes, 0);
    }
    if let Some(hole) = planes[..count].iter().position(|plane| !plane.set) {
        return (Fault::Missing, hole);
    }
    if width == 0 || height == 0 {
        return (Fault::Empty, 0);
    }
    let fault = |(i, plane): (usize, &Plane)| {
        let (offset, stride) = (u64::from(plane.offset), u64::from(plane.stride));
        // Others than the first may have fewer lines, depending on the format.
        let end = if i == 0 { offset + stride * u64::from(height) } else { 0 };
        if offset + stride > u64::from(u32::MAX) || end > u64::from(u32::MAX) {
            return Some((Fault::Overflow, i));
        }
        // Not every kernel can tell the size, which is no mistake of the program.
        let size = u64::try_from(plane.size).ok()?;
        let fault = if offset >= size {
            Fault::Offset
        } else if offset + stride > size {
            Fault::Stride
        } else if end > size {
            Fault::Height
        } else if plane.modifier != modifier {
            Fault::Modifiers
        } else {
            return None;
        };
        Some((fault, i))
    };
    planes[..count].iter().enumerate().find_map(fault).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(offset: u32, stride: u32, size: i64) -> Plane { Plane { set: true, offset, stride, size, modifier: 7 } }
    fn planes(first: &[Plane]) -> [Plane; PLANES] { std::array::from_fn(|i| first.get(i).copied().unwrap_or_default()) }
    fn one(offset: u32, stride: u32, size: i64, height: u32) -> Fault { check(&planes(&[plane(offset, stride, size)]), 7, 10, height).0 }

    #[test]
    fn adding() {
        let some = planes(&[plane(0, 40, 400)]);
        assert_eq!([0, 1, 3, 4, u32::MAX].map(|index| add(&some, index)), [AddFault::Taken, AddFault::None, AddFault::None, AddFault::Index, AddFault::Index]);
    }

    #[test]
    fn missing() {
        let fine = plane(0, 40, 400);
        assert_eq!(check(&planes(&[]), 7, 10, 10), (Fault::NoPlanes, 0));
        assert_eq!(check(&planes(&[Plane::default(), fine]), 7, 10, 10), (Fault::Missing, 0));
        assert_eq!(check(&planes(&[fine, Plane::default(), Plane::default(), fine]), 7, 0, 10), (Fault::Missing, 1));
        assert_eq!(check(&planes(&[fine]), 7, 0, 10), (Fault::Empty, 0));
        assert_eq!(check(&planes(&[fine]), 7, 10, 0), (Fault::Empty, 0));
        assert_eq!(check(&planes(&[fine, fine]), 7, 10, 10), (Fault::None, 0));
    }

    #[test]
    fn memory() {
        assert_eq!(one(0, 40, 400, 10), Fault::None);
        assert_eq!(one(0, 40, 399, 10), Fault::Height);
        assert_eq!(one(400, 40, 400, 10), Fault::Offset);
        assert_eq!(one(380, 40, 400, 10), Fault::Stride);
        assert_eq!(one(0, 40, 0, 10), Fault::Offset);
        assert_eq!(one(0, 40, -1, 10), Fault::None);
    }

    #[test]
    fn too_large_for_32_bits() {
        assert_eq!(one(u32::MAX, 1, i64::MAX, 1), Fault::Overflow);
        assert_eq!(one(0, 1 << 16, i64::MAX, 1 << 16), Fault::Overflow);
        assert_eq!(one(0, u32::MAX, -1, u32::MAX), Fault::Overflow);
        // The height only counts for the first.
        assert_eq!(check(&planes(&[plane(0, 1, 1 << 16), plane(0, 1 << 16, 1 << 16)]), 7, 1, 1 << 16), (Fault::None, 0));
    }

    #[test]
    fn other_layout() {
        let other = Plane { modifier: 8, ..plane(0, 40, 400) };
        assert_eq!(check(&planes(&[plane(0, 40, 400), other]), 7, 10, 10), (Fault::Modifiers, 1));
        assert_eq!(check(&planes(&[plane(0, 40, 400), other]), 8, 10, 10), (Fault::Modifiers, 0));
        // Without a size, nobody looks.
        assert_eq!(check(&planes(&[plane(0, 40, 400), Plane { size: -1, ..other }]), 7, 10, 10), (Fault::None, 0));
    }
}
