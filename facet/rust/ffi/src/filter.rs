// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_geometry::Point;
use facet_input::filter::{self, Answer, Choice, Puller, Touch};
use facet_input::swipe::{Screen, Step, Swipe};

#[unsafe(no_mangle)]
extern "C" fn facet_filter_on_frame(touch: Touch, held: i32, finger: i32, frame: bool) -> Answer { filter::on_frame(touch, held, finger, frame) }

#[unsafe(no_mangle)]
extern "C" fn facet_puller_moves(puller: &mut Puller, finger: i32) -> bool { puller.moves(finger) }

#[unsafe(no_mangle)]
extern "C" fn facet_puller_lets_go(puller: &mut Puller, finger: i32) -> bool { puller.lets_go(finger) }

#[unsafe(no_mangle)]
extern "C" fn facet_filter_choice(key: u32, slow: bool) -> Choice { filter::choice(key, slow) }

#[unsafe(no_mangle)]
extern "C" fn facet_swipe_new() -> Box<Swipe> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_swipe_free(_swipe: Option<Box<Swipe>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_swipe_taken(swipe: &Swipe) -> bool { swipe.taken() }

#[unsafe(no_mangle)]
extern "C" fn facet_swipe_fingers(swipe: &Swipe) -> usize { swipe.fingers() }

#[unsafe(no_mangle)]
extern "C" fn facet_swipe_down(swipe: &mut Swipe, id: i32, at: &Point, time: i64, screen: Screen) -> Step { swipe.down(id, *at, time, screen) }

#[unsafe(no_mangle)]
extern "C" fn facet_swipe_motion(swipe: &mut Swipe, id: i32, at: &Point, screen: Screen, way: &mut Point) -> Step {
    let step;
    (step, *way) = swipe.motion(id, *at, screen);
    step
}

#[unsafe(no_mangle)]
extern "C" fn facet_swipe_up(swipe: &mut Swipe, id: i32) -> Step { swipe.up(id) }

#[unsafe(no_mangle)]
extern "C" fn facet_swipe_cancel(swipe: &mut Swipe) -> bool { swipe.cancel() }
