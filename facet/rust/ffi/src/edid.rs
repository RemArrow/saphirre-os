// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, slice};
use facet_displays::edid::{self, Colors, Gamut};

/// The rest of the bytes means nothing.
#[repr(C)]
pub struct Short<const ROOM: usize> {
    len: usize,
    bytes: [u8; ROOM],
}

impl<const ROOM: usize> Short<ROOM> {
    fn of(text: &[u8]) -> Self {
        let mut bytes = [0; ROOM];
        let len = text.len().min(ROOM);
        bytes[..len].copy_from_slice(&text[..len]);
        Self { len, bytes }
    }
}

#[repr(C)]
pub struct Claim {
    colors: Colors,
    /// 0 is not there, 1 is real, and 2 is impossible.
    kind: u32,
}

impl From<Gamut> for Claim {
    fn from(gamut: Gamut) -> Self {
        let nothing = facet_color::Xy { x: 0.0, y: 0.0 };
        match gamut {
            Gamut::Unknown => Self { colors: [nothing; 4], kind: 0 },
            Gamut::Real(colors) => Self { colors, kind: 1 },
            Gamut::Impossible(colors) => Self { colors, kind: 2 },
        }
    }
}

#[repr(C)]
pub struct Facts {
    default_gamut: Claim,
    gamut: Claim,
    darkest: f64,
    /// These are 0 if the display doesn't say.
    brightest: f64,
    average: f64,
    code: Short<3>,
    maker: Short<13>,
    name: Short<13>,
    serial: Short<13>,
    identifier: Short<40>,
    size: [i32; 2],
    native: [i32; 2],
    slowest: u32,
    has_native: bool,
    pq: bool,
    bt2020: bool,
}

/// Whether this is an EDID. Otherwise nothing is written.
///
/// # Safety
/// `data` must point to `len` bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_edid_read(data: *const u8, len: usize, facts: &mut Out<Facts>) -> bool {
    let Some(found) = edid::read(unsafe { slice(data, len) }) else { return false };
    let native = found.native.unwrap_or_default();
    facts.write(Facts {
        default_gamut: found.default_gamut.into(),
        gamut: found.gamut.into(),
        darkest: found.brightness.darkest,
        brightest: found.brightness.brightest.unwrap_or(0.0),
        average: found.brightness.average.unwrap_or(0.0),
        code: Short::of(&found.code),
        maker: Short::of(&found.maker),
        name: Short::of(&found.name),
        serial: Short::of(&found.serial),
        identifier: Short::of(&found.identifier),
        size: found.size.into(),
        native: native.into(),
        slowest: found.slowest.unwrap_or(0),
        has_native: found.native.is_some(),
        pq: found.pq,
        bt2020: found.bt2020,
    });
    true
}

/// Who has the three letters. Returns how long the name is and writes where in the list it begins.
///
/// # Safety
/// `list` must point to `len` bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_edid_vendor(list: *const u8, len: usize, code: &[u8; 3], start: &mut Out<usize>) -> usize {
    let list = unsafe { slice(list, len) };
    let name = edid::vendor(list, code);
    start.write(if name.is_empty() { 0 } else { name.as_ptr().addr() - list.as_ptr().addr() });
    name.len()
}
