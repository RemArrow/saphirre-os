// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What red, green, blue and white of a color space really look like.
use crate::matrix::{Matrix, Vector};
use crate::{nearly, nearly_zero};
use std::array::from_fn;

/// Chromaticity: a color without its brightness.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Xy {
    pub x: f64,
    pub y: f64,
}

/// Chromaticity and brightness.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct XyY {
    pub x: f64,
    pub y: f64,
    pub luminance: f64,
}

/// A color the way the eye responds to it (CIE 1931).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Xyz {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Xy {
    pub fn with_luminance(self, luminance: f64) -> XyY { XyY { x: self.x, y: self.y, luminance } }
}

impl XyY {
    pub fn to_xyz(self) -> Xyz {
        if self.y == 0.0 {
            return Xyz { x: 0.0, y: 0.0, z: 0.0 };
        }
        let scale = self.luminance / self.y;
        Xyz { x: scale * self.x, y: self.luminance, z: scale * (1.0 - self.x - self.y) }
    }
}

impl Xyz {
    pub fn to_xy_y(self) -> XyY {
        let sum = self.x + self.y + self.z;
        if nearly_zero(sum) {
            // Black has no chromaticity. This is made up, but it can be computed with.
            return XyY { x: 0.0, y: 0.0, luminance: 1.0 };
        }
        XyY { x: self.x / sum, y: self.y / sum, luminance: self.y }
    }
    pub fn vector(self) -> Vector { [self.x, self.y, self.z] }
}

impl From<Vector> for Xyz {
    fn from([x, y, z]: Vector) -> Xyz { Xyz { x, y, z } }
}

impl PartialEq for Xyz {
    fn eq(&self, other: &Self) -> bool { nearly(self.x, other.x) && nearly(self.y, other.y) && nearly(self.z, other.z) }
}

const BRADFORD: Matrix = Matrix([[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]]);

/// The response of the eye's three kinds of cones, in the variant that ICtCp is defined with.
const XYZ_TO_DOLBY_LMS: Matrix = Matrix([[0.3593, 0.6976, -0.0359], [-0.1921, 1.1005, 0.0754], [0.0071, 0.0748, 0.8433]]);

/// Makes one white look like another one (the Bradford method).
pub fn chromatic_adaptation(from: Xyz, to: Xyz) -> Matrix {
    if from == to {
        return Matrix::IDENTITY;
    }
    let (from, to) = (BRADFORD * from.vector(), BRADFORD * to.vector());
    BRADFORD.inverted() * Matrix::diagonal(from_fn(|i| to[i] / from[i])) * BRADFORD
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colorimetry {
    pub red: Xyz,
    pub green: Xyz,
    pub blue: Xyz,
    pub white: Xyz,
}

impl Colorimetry {
    pub fn from_chromaticities(red: Xy, green: Xy, blue: Xy, white: Xy) -> Colorimetry {
        let primaries = [red, green, blue].map(|p| p.with_luminance(1.0).to_xyz().vector());
        let white = white.with_luminance(1.0).to_xyz();
        // How bright each primary has to be for all three together to give white.
        let luminance = Matrix::from_columns(primaries).inverted() * white.vector();
        let [red, green, blue] = from_fn(|i| [red, green, blue][i].with_luminance(luminance[i]).to_xyz());
        Colorimetry { red, green, blue, white }
    }

    pub fn bt709() -> Colorimetry {
        Colorimetry::from_chromaticities(Xy { x: 0.64, y: 0.33 }, Xy { x: 0.30, y: 0.60 }, Xy { x: 0.15, y: 0.06 }, Xy { x: 0.3127, y: 0.3290 })
    }

    /// From red, green and blue, each from 0 to 1, to XYZ.
    pub fn to_xyz(&self) -> Matrix {
        let primaries = [self.red, self.green, self.blue].map(Xyz::vector);
        let scale = Matrix::from_columns(primaries).inverted() * self.white.vector();
        Matrix::from_columns(from_fn(|i| primaries[i].map(|c| c * scale[i])))
    }
    pub fn from_xyz(&self) -> Matrix { self.to_xyz().inverted() }
    pub fn to_lms(&self) -> Matrix { XYZ_TO_DOLBY_LMS * self.to_xyz() }
    pub fn from_lms(&self) -> Matrix { self.from_xyz() * XYZ_TO_DOLBY_LMS.inverted() }

    pub fn adapted_to(&self, white: XyY) -> Colorimetry {
        let white = white.to_xyz();
        let adapt = chromatic_adaptation(self.white, white);
        let [red, green, blue] = [self.red, self.green, self.blue].map(|c| Xyz::from(adapt * c.vector()));
        Colorimetry { red, green, blue, white }
    }

    pub fn with_white(&self, white: XyY) -> Colorimetry { Colorimetry { white: XyY { luminance: 1.0, ..white }.to_xyz(), ..*self } }

    /// The primaries part of the way towards those of `other`. White stays.
    pub fn towards(&self, other: &Colorimetry, factor: f64) -> Colorimetry {
        let mix = |a: Xyz, b: Xyz| Xyz::from(from_fn(|i| a.vector()[i] * (1.0 - factor) + b.vector()[i] * factor));
        Colorimetry { red: mix(self.red, other.red), green: mix(self.green, other.green), blue: mix(self.blue, other.blue), white: self.white }
    }

    pub fn relative_to(&self, other: &Colorimetry) -> Matrix { other.from_xyz() * chromatic_adaptation(self.white, other.white) * self.to_xyz() }
    pub fn absolute_to(&self, other: &Colorimetry) -> Matrix { other.from_xyz() * self.to_xyz() }
}

fn area(a: Xy, b: Xy, c: Xy) -> f64 { (0.5 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y))).abs() }

/// Whether a color space can be worked with: it covers more than a sliver, and white is inside.
pub fn is_valid(red: Xy, green: Xy, blue: Xy, white: Xy) -> bool {
    let whole = area(red, green, blue);
    // With white inside, the three triangles it makes with the primaries cover the same area.
    let parts = area(white, green, blue) + area(red, white, blue) + area(red, green, white);
    whole >= 0.02 && (parts - whole).abs() <= 0.001
}

/// Whether a display could have this color space.
pub fn is_real(red: Xy, green: Xy, blue: Xy, white: Xy) -> bool {
    let inside = |c: Xy| (0.0..=1.0).contains(&c.x) && (0.0..=1.0).contains(&c.y);
    is_valid(red, green, blue, white) && [red, green, blue, white].into_iter().all(inside)
}
