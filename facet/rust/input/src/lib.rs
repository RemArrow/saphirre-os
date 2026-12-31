//! Decides what input does: which window gets it, what a click means for a window, and what fingers do on touchpads and
//! touchscreens.
#![forbid(unsafe_code)]
pub mod wheel;
pub mod target;
pub mod click;
pub mod aim;
pub mod look;
pub mod filter;
pub mod method;
pub mod tablet;
pub mod idle;
pub mod dark;
pub mod dwell;
pub mod swipe;
mod gestures;

pub use gestures::{Event, Kind, Motion, PinchDirection, Recognizer, SwipeDirection, pinch_progress, swipe_progress};
