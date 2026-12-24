use facet_input::{self as input, Event, Motion, PinchDirection, Recognizer, SwipeDirection};

/// Events stay valid until the recognizer's next call.
#[repr(C)]
pub struct RawEvents {
    events: *const Event,
    len: usize,
}

impl From<&[Event]> for RawEvents {
    fn from(events: &[Event]) -> Self { RawEvents { events: events.as_ptr(), len: events.len() } }
}

/// Directions can come from scripts, which can write any number.
fn swipe_direction(number: i32) -> SwipeDirection {
    use SwipeDirection::*;
    [Down, Left, Up, Right].into_iter().find(|&direction| direction as i32 == number).unwrap_or(Invalid)
}

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_new() -> Box<Recognizer> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_free(_recognizer: Option<Box<Recognizer>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_register_swipe(recognizer: &mut Recognizer, id: usize, fingers: u32, direction: i32) {
    recognizer.register(id, fingers, Motion::Swipe(swipe_direction(direction)));
}

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_register_pinch(recognizer: &mut Recognizer, id: usize, fingers: u32, direction: i32) {
    let direction = if direction == PinchDirection::Expanding as i32 { PinchDirection::Expanding } else { PinchDirection::Contracting };
    recognizer.register(id, fingers, Motion::Pinch(direction));
}

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_unregister(recognizer: &mut Recognizer, id: usize) -> bool { recognizer.unregister(id) }

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_start_swipe(recognizer: &mut Recognizer, fingers: u32) -> RawEvents { recognizer.start_swipe(fingers).into() }

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_update_swipe(recognizer: &mut Recognizer, x: f64, y: f64) -> RawEvents { recognizer.update_swipe((x, y)).into() }

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_end_swipe(recognizer: &mut Recognizer) -> RawEvents { recognizer.end_swipe().into() }

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_start_pinch(recognizer: &mut Recognizer, fingers: u32) -> RawEvents { recognizer.start_pinch(fingers).into() }

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_update_pinch(recognizer: &mut Recognizer, scale: f64) -> RawEvents { recognizer.update_pinch(scale).into() }

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_end_pinch(recognizer: &mut Recognizer) -> RawEvents { recognizer.end_pinch().into() }

#[unsafe(no_mangle)]
extern "C" fn facet_gestures_cancel(recognizer: &mut Recognizer) -> RawEvents { recognizer.cancel().into() }

#[unsafe(no_mangle)]
extern "C" fn facet_swipe_progress(direction: i32, x: f64, y: f64) -> f64 { input::swipe_progress(swipe_direction(direction), (x, y)) }

#[unsafe(no_mangle)]
extern "C" fn facet_pinch_progress(scale: f64) -> f64 { input::pinch_progress(scale) }
