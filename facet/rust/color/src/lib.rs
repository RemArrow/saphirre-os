//! Color spaces, brightness curves, display profiles and pipelines.
//! Pipelines round the output of each stage to single precision, like the graphics card.
#![forbid(unsafe_code)]
mod colorimetry;
mod curve;
mod description;
mod matrix;
pub mod hardware;
pub mod pipeline;
pub mod profile;
pub mod recipe;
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
