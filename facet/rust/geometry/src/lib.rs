//! Rectangles and regions, for whole device pixels (`i32`) and for logical coordinates (`f64`).
//!
//! A port of KWin's `core/rect.h` and `core/region.cpp`, which hold every algorithm twice, once per
//! number type. Here there is one of each.
#![forbid(unsafe_code)]
mod bands;
mod number;
mod point;
pub mod quads;
mod rect;
mod region;
#[cfg(test)]
mod tests;
mod thumbnail;
mod transform;

pub use number::{Number, max, min};
pub use point::Point;
pub use rect::{Margins, Rect};
pub use region::{
    Answer, Rounding, View, bounds_of, from_rects_sorted_by_y, from_unsorted_rects, grown, intersected, rounded, scale, scaled,
    scaled_and_rounded_out, subtracted, translate, united, xored,
};
pub use thumbnail::thumbnail;
pub use transform::Transform;
