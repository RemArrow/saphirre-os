// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::slice;
use facet_effects::notice::{self, Obstacle};
use facet_effects::shake::Detector;
use facet_effects::slide::{self, Path};
use facet_effects::spring::{Spring, State};
use facet_effects::time::{Clock, Timeline};
use facet_effects::zoom::{self, Neighbours, Place, Push, Tracking};
use facet_geometry::{Point, Rect};

#[unsafe(no_mangle)]
extern "C" fn facet_clock_tick(clock: &mut Clock, now: i64, refresh_rate: u32) -> i64 { clock.tick(now, refresh_rate) }

#[unsafe(no_mangle)]
extern "C" fn facet_timeline_position(timeline: &Timeline) -> f64 { timeline.position() }

#[unsafe(no_mangle)]
extern "C" fn facet_timeline_advance(timeline: &mut Timeline, now: i64, refresh_rate: u32) { timeline.advance(now, refresh_rate); }

#[unsafe(no_mangle)]
extern "C" fn facet_timeline_reset(timeline: &mut Timeline) { timeline.reset(); }

#[unsafe(no_mangle)]
extern "C" fn facet_timeline_set_elapsed(timeline: &mut Timeline, elapsed: i64) { timeline.set_elapsed(elapsed); }

#[unsafe(no_mangle)]
extern "C" fn facet_timeline_set_duration(timeline: &mut Timeline, duration: i64) { timeline.set_duration(duration); }

#[unsafe(no_mangle)]
extern "C" fn facet_timeline_set_direction(timeline: &mut Timeline, backward: bool) { timeline.set_direction(backward); }

#[unsafe(no_mangle)]
extern "C" fn facet_shake_new() -> Box<Detector> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_shake_free(_detector: Option<Box<Detector>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_shake_reset(detector: &mut Detector) { detector.reset(); }

#[unsafe(no_mangle)]
extern "C" fn facet_shake_update(detector: &mut Detector, to: &Point, now: i64, interval: i64, sensitivity: f64) -> bool {
    detector.update(*to, now, interval, sensitivity)
}

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_step(zoom: f64, target: f64, source: f64, time: i32, total: i64) -> f64 { zoom::step(zoom, target, source, time, total) }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_translation(tracking: i32, zoom: f64, point: &Place, size: &Place) -> Place { zoom::translation(Tracking::new(tracking), zoom, *point, *size) }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_aim(push: &mut Push, zoom: f64, pointer: &Place, size: &Place) -> Place { push.aim(zoom, *pointer, *size) }

#[unsafe(no_mangle)]
extern "C" fn facet_zoom_push(push: &mut Push, at: &Place, screen: &Rect<i32>, neighbours: &Neighbours) -> Place { push.push(*at, screen, *neighbours) }

#[unsafe(no_mangle)]
extern "C" fn facet_spring_advance(spring: &Spring, last: &mut [State; 2], part: &mut f64, milliseconds: i64) { spring.advance(last, part, milliseconds); }

#[unsafe(no_mangle)]
extern "C" fn facet_slide_shortest(path: &Path, grid: &Place) -> Path { path.shortest(*grid) }

#[unsafe(no_mangle)]
extern "C" fn facet_slide_within(place: &Point, grid: &Place, around: bool) -> Point { slide::within(*place, *grid, around) }

/// # Safety
/// As [`slice`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_notice_way_out(notice: &Rect<f64>, screen: &Rect<f64>, obstacles: *const Obstacle, count: usize) -> Point {
    notice::way_out(notice, screen, unsafe { slice(obstacles, count) })
}
