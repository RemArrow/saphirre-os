//! Makes sense of what fingers do on touchpads and touchscreens.
#![forbid(unsafe_code)]
mod gestures;

pub use gestures::{Event, Kind, Motion, PinchDirection, Recognizer, SwipeDirection, pinch_progress, swipe_progress};
