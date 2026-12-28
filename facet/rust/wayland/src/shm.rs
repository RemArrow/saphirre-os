// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Pictures in memory that a program shares with us. It says where they are, and it may say anything.

const fn code(name: &[u8; 4]) -> u32 { u32::from_le_bytes(*name) }

/// How the colors may be stored, in the order in which programs are told, with the bytes of a pixel. The numbers are those of
/// the graphics cards, only the first two are 0 and 1 for programs.
const FORMATS: [(u32, i32); 13] = [
    (code(b"AR24"), 4),
    (code(b"XR24"), 4),
    (code(b"XYUV"), 4),
    (code(b"AR30"), 4),
    (code(b"XR30"), 4),
    (code(b"AB30"), 4),
    (code(b"XB30"), 4),
    (code(b"AB48"), 8),
    (code(b"XB48"), 8),
    (code(b"AB4H"), 8),
    (code(b"XB4H"), 8),
    (code(b"BG24"), 3),
    (code(b"RG24"), 3),
];

/// The numbers of the formats for programs.
pub static NUMBERS: [u32; 13] = {
    let mut all = [0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let mut i = 2;
    while i < all.len() {
        all[i] = FORMATS[i].0;
        i += 1;
    }
    all
};

/// A picture in the shared memory, as the program describes it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub offset: i32,
    pub width: i32,
    pub height: i32,
    /// From one line to the next, in bytes
    pub stride: i32,
    pub format: u32,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    None,
    Format,
    /// It's nowhere, or not all of it is in the memory.
    Size,
    /// A line ends in the middle of a pixel.
    Stride,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Answer {
    pub fault: Fault,
    /// As the graphics cards number it
    pub card: u32,
    pub pixel: i32,
}

/// `size` is that of the shared memory.
pub fn check(place: &Place, size: i32) -> Answer {
    let &Place { offset, width, height, stride, .. } = place;
    let Some(index) = NUMBERS.iter().position(|&number| number == place.format) else {
        return Answer { fault: Fault::Format, card: 0, pixel: 0 };
    };
    let (card, pixel) = FORMATS[index];
    let end = i64::from(offset) + i64::from(stride) * i64::from(height);
    // A line has to have room for its pixels: nobody can look at the picture otherwise, and KWin then forgot to say that it
    // no longer does.
    let fault = if offset < 0 || width <= 0 || height <= 0 || i64::from(stride) < i64::from(width) * i64::from(pixel) || end > size.into() {
        Fault::Size
    // KWin doesn't know the formats of 3 bytes and lets those lines end anywhere.
    } else if stride % pixel != 0 && pixel != 3 {
        Fault::Stride
    } else {
        Fault::None
    };
    Answer { fault, card, pixel }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Place = Place { offset: 0, width: 10, height: 5, stride: 40, format: 1 };
    fn fault(place: Place, size: i32) -> Fault { check(&place, size).fault }

    #[test]
    fn formats_are_known() {
        assert_eq!([0, 1, 2, 12].map(|i| NUMBERS[i]), [0, 1, 0x56555958, 0x34324752]);
        assert_eq!(check(&PLACE, 200), Answer { fault: Fault::None, card: 0x34325258, pixel: 4 });
        assert_eq!(check(&Place { format: 0x34324742, stride: 30, ..PLACE }, 150), Answer { fault: Fault::None, card: 0x34324742, pixel: 3 });
        assert_eq!(fault(Place { format: 2, ..PLACE }, 200), Fault::Format);
        // The numbers of the cards for the first two aren't for programs.
        assert_eq!(fault(Place { format: 0x34325258, ..PLACE }, 200), Fault::Format);
    }

    #[test]
    fn all_of_it_is_there() {
        assert_eq!(fault(PLACE, 199), Fault::Size);
        assert_eq!(fault(Place { offset: 1, ..PLACE }, 200), Fault::Size);
        assert_eq!(fault(Place { offset: 1, ..PLACE }, 201), Fault::None);
        for wrong in [Place { offset: -1, ..PLACE }, Place { width: 0, ..PLACE }, Place { height: 0, ..PLACE }, Place { stride: -40, ..PLACE }] {
            assert_eq!(fault(wrong, i32::MAX), Fault::Size);
        }
        let most = i32::MAX;
        assert_eq!(fault(Place { offset: most, width: most, height: most, stride: most, format: 1 }, most), Fault::Size);
    }

    #[test]
    fn lines_have_room() {
        assert_eq!(fault(Place { stride: 39, ..PLACE }, 4000), Fault::Size);
        assert_eq!(fault(Place { stride: 41, ..PLACE }, 4000), Fault::Stride);
        assert_eq!(fault(Place { stride: 44, ..PLACE }, 4000), Fault::None);
        assert_eq!([29, 31].map(|stride| fault(Place { format: 0x34324742, stride, ..PLACE }, 4000)), [Fault::Size, Fault::None]);
        assert_eq!(fault(Place { width: 0x4000_0001, height: 1, stride: 4, ..PLACE }, i32::MAX), Fault::Size);
    }
}
