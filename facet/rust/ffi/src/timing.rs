use crate::Out;
use facet_timing::waiting::{Loop, Moment};
use facet_timing::{Display, Schedule};

/// Writes when to start drawing, if there is something to start.
fn start(time: Option<i64>, out: &mut Out<i64>) -> bool { time.map(|time| out.write(time)).is_some() }

#[unsafe(no_mangle)]
extern "C" fn facet_loop_new(display: &Display) -> Loop { Loop::new(*display) }

#[unsafe(no_mangle)]
extern "C" fn facet_loop_ask(one: &mut Loop, not_before: i64, moment: &Moment, time: &mut Out<i64>) -> bool { start(one.ask(not_before, *moment), time) }

#[unsafe(no_mangle)]
extern "C" fn facet_loop_dropped(one: &mut Loop, moment: &Moment, time: &mut Out<i64>) -> bool { start(one.dropped(*moment), time) }

#[unsafe(no_mangle)]
extern "C" fn facet_loop_completed(one: &mut Loop, moment: &Moment, time: &mut Out<i64>) -> bool { start(one.completed(*moment), time) }

#[unsafe(no_mangle)]
extern "C" fn facet_loop_set_refresh_rate(one: &mut Loop, rate: i32) -> bool { one.set_refresh_rate(rate) }

#[unsafe(no_mangle)]
extern "C" fn facet_loop_again(one: &mut Loop, moment: &Moment, time: &mut Out<i64>) -> bool { start(one.again(*moment), time) }

#[unsafe(no_mangle)]
extern "C" fn facet_loop_inhibit(one: &mut Loop) -> bool { one.inhibit() }

#[unsafe(no_mangle)]
extern "C" fn facet_loop_uninhibit(one: &mut Loop, moment: &Moment, time: &mut Out<i64>) -> bool { start(one.uninhibit(*moment), time) }

#[unsafe(no_mangle)]
extern "C" fn facet_schedule_presented(schedule: &mut Schedule, time: i64, now: i64) -> bool { schedule.presented(time, now) }

#[unsafe(no_mangle)]
extern "C" fn facet_schedule_rendered(schedule: &mut Schedule, took: i64, presented: i64) { schedule.rendered(took, presented); }

#[unsafe(no_mangle)]
extern "C" fn facet_schedule_predicted_render_time(schedule: &Schedule) -> i64 { schedule.predicted_render_time() }
