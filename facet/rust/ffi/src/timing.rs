use crate::Out;
use facet_timing::{Display, Schedule};

/// Returns whether the plan changed, and writes when to start drawing.
#[unsafe(no_mangle)]
extern "C" fn facet_schedule_plan(schedule: &mut Schedule, display: &Display, now: i64, after: i64, not_before: i64, planned: bool, start: &mut Out<i64>) -> bool {
    match schedule.plan(display, now, after, not_before, planned) {
        Some(time) => {
            start.write(time);
            true
        }
        None => false,
    }
}

#[unsafe(no_mangle)]
extern "C" fn facet_schedule_is_earlier(schedule: &Schedule, not_before: i64) -> bool { schedule.is_earlier(not_before) }

#[unsafe(no_mangle)]
extern "C" fn facet_schedule_presented(schedule: &mut Schedule, time: i64, now: i64) -> bool { schedule.presented(time, now) }

#[unsafe(no_mangle)]
extern "C" fn facet_schedule_rendered(schedule: &mut Schedule, took: i64, presented: i64) { schedule.rendered(took, presented); }

#[unsafe(no_mangle)]
extern "C" fn facet_schedule_predicted_render_time(schedule: &Schedule) -> i64 { schedule.predicted_render_time() }
