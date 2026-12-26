use facet_input::wheel::{Scroll, Wheel};

#[unsafe(no_mangle)]
extern "C" fn facet_wheel_turn(wheel: &mut Wheel, distance: f64, units: i32, time: i64) -> Scroll {
    wheel.turn(distance, units, time)
}
