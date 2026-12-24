use super::*;

const START: i64 = 1000 * SECOND;
const HZ_60: Display = Display { refresh_rate: 60_000, max_pending_frames: 2, safety_margin: MILLISECOND, mode: Mode::VSync };

/// A display that was just refreshed, with drawing times that are always the same.
fn steady(display: &Display, render_time: i64) -> Schedule {
    let mut schedule = Schedule { last_presentation: START, next_presentation: START, ..Schedule::default() };
    for frame in 0..2000 {
        schedule.rendered(render_time, START - (2000 - frame) * display.interval());
    }
    schedule
}

#[test]
fn starts_just_in_time_for_the_next_refresh() {
    let interval = HZ_60.interval();
    let mut schedule = steady(&HZ_60, 4 * MILLISECOND);
    let start = schedule.plan(&HZ_60, START + MILLISECOND, START, START + MILLISECOND, false).unwrap();
    assert_eq!(schedule.next_presentation, START + interval);
    let spare = schedule.next_presentation - start;
    assert!((6 * MILLISECOND..8 * MILLISECOND).contains(&spare), "{spare}");
}

#[test]
fn slow_frames_start_a_refresh_earlier_until_it_is_calm_again() {
    let interval = HZ_60.interval();
    let mut schedule = steady(&HZ_60, 20 * MILLISECOND);
    schedule.plan(&HZ_60, START, START, START, false).unwrap();
    assert_eq!(schedule.next_presentation, START + 2 * interval);

    schedule.journal = steady(&HZ_60, 4 * MILLISECOND).journal;
    let mut now = START;
    let mut ahead = vec![];
    for _ in 0..12 {
        schedule.last_presentation = now;
        schedule.plan(&HZ_60, now, now, now, false).unwrap();
        ahead.push((schedule.next_presentation - now) / interval);
        now += interval;
    }
    assert_eq!(ahead, [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1]);
}

#[test]
fn a_planned_frame_only_moves_forward() {
    let interval = HZ_60.interval();
    let mut schedule = steady(&HZ_60, 4 * MILLISECOND);
    let later = START + 5 * interval + MILLISECOND;
    schedule.plan(&HZ_60, START, START, later, false).unwrap();
    assert_eq!(schedule.next_presentation, START + 6 * interval);
    assert!(schedule.is_earlier(START + interval));
    schedule.plan(&HZ_60, START, START, START + interval + 1, true).unwrap();
    assert_eq!(schedule.next_presentation, START + 2 * interval);
    // The same frame again, now with a new timestamp from the display: the refresh stays the same.
    schedule.presented(START + 500 * MICROSECOND, START);
    schedule.plan(&HZ_60, START + interval, START, START + interval + 1, true).unwrap();
    assert_eq!(schedule.next_presentation, START + 2 * interval + 500 * MICROSECOND);
}

#[test]
fn never_plans_two_frames_for_one_refresh() {
    let interval = HZ_60.interval();
    let mut schedule = steady(&HZ_60, 4 * MILLISECOND);
    schedule.plan(&HZ_60, START, START + interval, START, false).unwrap();
    assert_eq!(schedule.next_presentation, START + 2 * interval);
}

#[test]
fn displays_that_wait() {
    let interval = HZ_60.interval();
    let adaptive = Display { mode: Mode::AdaptiveSync, ..HZ_60 };
    let mut schedule = steady(&adaptive, 4 * MILLISECOND);
    schedule.plan(&adaptive, START + MILLISECOND, START, START + MILLISECOND, false).unwrap();
    assert_eq!(schedule.next_presentation, START + interval);
    schedule.plan(&adaptive, START + 3 * interval, START, START, false).unwrap();
    assert_eq!(schedule.next_presentation, START + 3 * interval);
    let tearing = Display { mode: Mode::Async, ..HZ_60 };
    schedule.plan(&tearing, START + MILLISECOND, START, START, false).unwrap();
    assert_eq!(schedule.next_presentation, START + MILLISECOND);
}

#[test]
fn nonsense_from_the_driver() {
    let mut schedule = steady(&HZ_60, 4 * MILLISECOND);
    assert!(!schedule.presented(0, START + 7));
    assert_eq!(schedule.last_presentation, START + 7);
    let broken = Display { refresh_rate: 0, ..HZ_60 };
    assert!(schedule.plan(&broken, START, START, START, false).is_some());
}
