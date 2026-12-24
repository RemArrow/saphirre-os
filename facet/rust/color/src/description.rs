// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::colorimetry::{Colorimetry, chromatic_adaptation};
use crate::curve::TransferFunction;
use crate::matrix::{Affine, Matrix};

/// What to do about colors and whites that differ between two color spaces.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Perceptual,
    RelativeColorimetric,
    AbsoluteColorimetricNoAdaptation,
    RelativeColorimetricWithBlackPoint,
}

/// The parts of `KWin::ColorDescription` that a conversion depends on.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Description {
    pub container: Colorimetry,
    /// What to take BT.709 for: people like their old pictures a bit more colorful than they were meant.
    pub sdr: Colorimetry,
    pub transfer_function: TransferFunction,
    pub reference_luminance: f64,
    pub min_luminance: f64,
}

/// Converts light from one color space into another.
pub fn conversion(from: &Description, to: &Description, intent: Intent) -> Affine {
    let source = match intent {
        Intent::Perceptual if from.container == Colorimetry::bt709() => &to.sdr,
        _ => &from.container,
    };
    let colors = match intent {
        Intent::AbsoluteColorimetricNoAdaptation => source.absolute_to(&to.container),
        _ => to.container.from_xyz() * chromatic_adaptation(source.white, to.container.white) * source.to_xyz(),
    };
    let scaled = |by: f64| Matrix(colors.0.map(|row| row.map(|c| c * by)));
    if !matches!(intent, Intent::Perceptual | Intent::RelativeColorimetricWithBlackPoint) {
        // Only the white of normal windows has to match.
        return scaled(to.reference_luminance / from.reference_luminance).into();
    }
    // Both black and the white of normal windows have to match.
    let black = |d: &Description| d.min_luminance.max(d.transfer_function.min);
    let span = |d: &Description| d.reference_luminance - d.min_luminance;
    let matrix = scaled(span(to) / span(from));
    let darkest = matrix * [black(from); 3];
    Affine { matrix, offset: darkest.map(|c| black(to) - c) }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YuvCoefficients {
    Identity,
    Bt601,
    Bt709,
    Bt2020,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    /// Video that leaves room below black and above white.
    Limited,
    Full,
}

/// From YCbCr, each channel from 0 to 1, to RGB.
pub fn yuv_to_rgb(coefficients: YuvCoefficients, range: Range) -> Affine {
    // How much red and blue there is in Y. Green is the rest.
    let (red, blue) = match coefficients {
        YuvCoefficients::Identity => return Matrix::IDENTITY.into(),
        YuvCoefficients::Bt601 => (0.299, 0.114),
        YuvCoefficients::Bt709 => (0.2126, 0.0722),
        YuvCoefficients::Bt2020 => (0.2627, 0.0593),
    };
    let green = 1.0 - red - blue;
    let (for_red, for_blue) = (2.0 - 2.0 * red, 2.0 - 2.0 * blue);
    let matrix = Matrix([[1.0, 0.0, for_red], [1.0, -blue / green * for_blue, -red / green * for_red], [1.0, for_blue, 0.0]]);
    let (scale, black) = match range {
        Range::Limited => ([255.0 / 219.0, 255.0 / 224.0, 255.0 / 224.0], 16.0 / 255.0),
        Range::Full => ([1.0; 3], 0.0),
    };
    let matrix = matrix * Matrix::diagonal(scale);
    Affine { matrix, offset: (matrix * [black, 0.5, 0.5]).map(|c| -c) }
}
