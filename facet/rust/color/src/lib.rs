//! Color spaces, brightness curves and the conversions between them. A port of KWin's `core/colorspace.cpp`.
//!
//! Everything is computed in double precision, where the original goes through `QVector3D` and `QMatrix4x4`
//! and rounds to single precision at every step. Only finished results are handed back as `f32`.
#![forbid(unsafe_code)]
mod colorimetry;
mod curve;
mod description;
mod matrix;
mod temperature;
#[cfg(test)]
mod tests;

pub use colorimetry::{Colorimetry, Xy, XyY, Xyz, chromatic_adaptation, is_real, is_valid};
pub use curve::{Kind, TransferFunction};
pub use description::{Description, Intent, Range, YuvCoefficients, conversion, yuv_to_rgb};
pub use matrix::{Affine, Matrix, Vector};
pub use temperature::night_light;

/// The smallest difference that still counts, for channels from 0 to 1.
pub const RESOLUTION: f64 = 0.00001;

/// Qt's `qFuzzyCompare`: the same but for the last few digits.
fn nearly(a: f64, b: f64) -> bool { (a - b).abs() * 1e12 <= a.abs().min(b.abs()) }

/// Qt's `qFuzzyIsNull`.
fn nearly_zero(a: f64) -> bool { a.abs() <= 1e-12 }
