// SPDX-FileCopyrightText: 2023-2026 Xaver Hugl <xaver.hugl@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the pixels of a buffer say their colour: the kernel's formats, and what OpenGL and Vulkan call them.
use std::fmt::Write;

/// The kernel names its formats with four letters.
const fn code(letters: &[u8; 4]) -> u32 { u32::from_le_bytes(*letters) }

pub const ARGB8888: u32 = code(b"AR24");
pub const XRGB8888: u32 = code(b"XR24");
pub const ABGR8888: u32 = code(b"AB24");
pub const XBGR8888: u32 = code(b"XB24");
pub const RGBA8888: u32 = code(b"RA24");
pub const RGBX8888: u32 = code(b"RX24");
pub const BGRA8888: u32 = code(b"BA24");
pub const BGRX8888: u32 = code(b"BX24");
pub const RGB888: u32 = code(b"RG24");
pub const BGR888: u32 = code(b"BG24");
pub const NV12: u32 = code(b"NV12");

/// The layout is that of KWin's FormatInfo.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub code: u32,
    pub color_bits: u32,
    pub alpha_bits: u32,
    pub pixel_bits: u32,
    pub opengl: i32,
    /// 0 if Vulkan has nothing like it.
    pub vulkan: i32,
    pub float: bool,
    pub yuv: bool,
}

// OpenGL's numbers
const RGBA4: i32 = 0x8056;
const RGB5_A1: i32 = 0x8057;
const RGBA8: i32 = 0x8058;
const RGB10_A2: i32 = 0x8059;
const RGBA16: i32 = 0x805b;
const RGBA16F: i32 = 0x881a;

const fn rgb(letters: &[u8; 4], [color_bits, alpha_bits, pixel_bits]: [u32; 3], opengl: i32, vulkan: i32) -> Format {
    Format { code: code(letters), color_bits, alpha_bits, pixel_bits, opengl, vulkan, float: opengl == RGBA16F, yuv: false }
}
// With Vulkan, these don't work yet
const fn yuv(letters: &[u8; 4], bits: [u32; 3], opengl: i32) -> Format { Format { yuv: true, ..rgb(letters, bits, opengl, 0) } }

/// All formats that KWin can handle. Vulkan names the channels in the order in which they are in memory if they have whole
/// bytes, and otherwise from the highest bit to the lowest, as the kernel always does.
pub static FORMATS: [Format; 53] = [
    rgb(b"XR24", [8, 0, 32], RGBA8, 44),
    rgb(b"XB24", [8, 0, 32], RGBA8, 37),
    rgb(b"RX24", [8, 0, 32], RGBA8, 0),
    rgb(b"BX24", [8, 0, 32], RGBA8, 0),
    rgb(b"AR24", [8, 8, 32], RGBA8, 44),
    rgb(b"AB24", [8, 8, 32], RGBA8, 37),
    rgb(b"RA24", [8, 8, 32], RGBA8, 0),
    rgb(b"BA24", [8, 8, 32], RGBA8, 0),
    rgb(b"XR30", [10, 0, 32], RGB10_A2, 58),
    rgb(b"XB30", [10, 0, 32], RGB10_A2, 64),
    rgb(b"RX30", [10, 0, 32], RGB10_A2, 0),
    rgb(b"BX30", [10, 0, 32], RGB10_A2, 0),
    rgb(b"AR30", [10, 2, 32], RGB10_A2, 58),
    rgb(b"AB30", [10, 2, 32], RGB10_A2, 64),
    rgb(b"RA30", [10, 2, 32], RGB10_A2, 0),
    rgb(b"BA30", [10, 2, 32], RGB10_A2, 0),
    rgb(b"XR48", [16, 0, 64], RGBA16, 0),
    rgb(b"XB48", [16, 0, 64], RGBA16, 91),
    rgb(b"AR48", [16, 16, 64], RGBA16, 0),
    rgb(b"AB48", [16, 16, 64], RGBA16, 91),
    rgb(b"XR4H", [16, 0, 64], RGBA16F, 0),
    rgb(b"XB4H", [16, 0, 64], RGBA16F, 97),
    rgb(b"AR4H", [16, 16, 64], RGBA16F, 0),
    rgb(b"AB4H", [16, 16, 64], RGBA16F, 97),
    rgb(b"AR12", [4, 4, 16], RGBA4, 0),
    rgb(b"AB12", [4, 4, 16], RGBA4, 0),
    rgb(b"RA12", [4, 4, 16], RGBA4, 2),
    rgb(b"BA12", [4, 4, 16], RGBA4, 3),
    rgb(b"AR15", [5, 1, 16], RGB5_A1, 8),
    rgb(b"AB15", [5, 1, 16], RGB5_A1, 0),
    rgb(b"RA15", [5, 1, 16], RGB5_A1, 6),
    rgb(b"BA15", [5, 1, 16], RGB5_A1, 7),
    yuv(b"NV12", [8, 0, 24], RGBA8),
    yuv(b"NV21", [8, 0, 24], RGBA8),
    yuv(b"NV16", [8, 0, 24], RGBA8),
    yuv(b"NV61", [8, 0, 24], RGBA8),
    yuv(b"NV24", [8, 0, 24], RGBA8),
    yuv(b"NV42", [8, 0, 24], RGBA8),
    // Four pixels in five bytes. These are the bits of all four, as KWin has them
    yuv(b"NV15", [40, 0, 80], RGBA16),
    yuv(b"NV20", [40, 0, 80], RGBA16),
    yuv(b"NV30", [40, 0, 80], RGBA16),
    yuv(b"P010", [10, 0, 48], RGBA16),
    yuv(b"YUYV", [8, 0, 32], RGBA8),
    yuv(b"YVYU", [8, 0, 32], RGBA8),
    yuv(b"UYVY", [8, 0, 32], RGBA8),
    yuv(b"VYUY", [8, 0, 32], RGBA8),
    yuv(b"AYUV", [8, 8, 32], RGBA8),
    yuv(b"AVUY", [8, 8, 32], RGBA8),
    yuv(b"XYUV", [8, 0, 32], RGBA8),
    yuv(b"XVUY", [8, 0, 32], RGBA8),
    yuv(b"VU24", [8, 0, 24], RGBA8),
    yuv(b"VU30", [10, 0, 30], RGBA16),
    yuv(b"XY30", [10, 0, 32], RGBA16),
];

/// For the journal. The highest bit says that the bytes are the other way round.
pub fn name(format: u32) -> String {
    let letters = format.to_le_bytes();
    let mut text: String = [letters[0], letters[1], letters[2], letters[3] & 0x7f].map(char::from).iter().collect();
    let _ = write!(text, " {}-endian (0x{format:08x})", if format >> 31 == 1 { "big" } else { "little" });
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_format_once() {
        for (i, format) in FORMATS.iter().enumerate() {
            assert!(FORMATS[..i].iter().all(|other| other.code != format.code));
            assert!(format.pixel_bits >= format.color_bits && !(format.yuv && format.vulkan != 0));
        }
        assert_eq!(FORMATS.iter().filter(|format| format.float).count(), 4);
        assert_eq!(FORMATS.iter().filter(|format| format.yuv).count(), 21);
    }

    #[test]
    fn names() {
        assert_eq!(name(ARGB8888), "AR24 little-endian (0x34325241)");
        assert_eq!(name(ARGB8888 | 1 << 31), "AR24 big-endian (0xb4325241)");
    }
}
