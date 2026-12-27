// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use Event::*;

fn locker() -> Locker {
    let mut l = Locker::new(u32::MAX);
    l.configure(Settings { minutes: 0.125, grace_seconds: 3, automatic: true, lock: true, password: true, resume: true, start: false });
    l
}

#[test]
fn idle_and_grace() {
    let mut l = locker();
    assert_eq!(l.idle(), 7500);
    let a = l.inhibit(":1.1");
    let b = l.inhibit(":1.1");
    assert_eq!((a,b), (u32::MAX,0));
    let c = l.inhibit(":1.2");
    assert_eq!(l.idle(), 0);
    assert!(!l.event(Idle, 0, false).lock);
    assert!(l.release(a));
    assert!(!l.release(a));
    assert_eq!(l.vanished(":1.1"), [b]);
    l.power(true);
    assert!(l.release(c));
    assert_eq!(l.idle(), 0);
    l.power(false);
    assert_eq!(l.event(Idle, 100, false).grace, 3000);
    assert!(l.event(Activity, 3099, false).unlock);
    assert!(l.event(Idle, 4000, false).lock);
    assert!(!l.event(Activity, 7000, false).unlock);
    assert_eq!(l.active_time(8000), 4000);
}

#[test]
fn only_clean_exit_authenticates() {
    let mut l = locker();
    assert!(l.event(Immediate, 0, false).lock);
    for (code, normal) in [(0, false), (1, true), (9, false)] {
        let p = l.event(exited(code, normal), 50, false);
        assert!(p.launch && p.immediate && p.software && !p.unlock);
    }
    assert!(l.event(exited(0, true), 100, false).unlock);
    assert!(!l.event(Failure, 101, false).launch);
    assert!(!l.event(Immediate, 105, false).software);
}

#[test]
fn two_early_failures_and_emergency() {
    let mut l = locker();
    assert!(l.event(Immediate, 0, true).ours);
    assert!(l.event(Failure, 1, true).ours);
    l.event(Window, 2, true);
    assert!(!l.event(Failure, 5000, true).ours);
    let fallback = l.event(Failure, 5001, true);
    assert!(fallback.launch && !fallback.ours);
    assert!(l.event(Failure, 5002, true).emergency);
    assert!(!l.event(Immediate, 5003, true).signal);
    assert!(l.event(Unlock, 5004, true).unlock);
}

#[test]
fn late_failures_also_end_with_the_other_program() {
    let mut l = locker();
    assert!(l.event(Immediate, 0, true).ours);
    for i in 1..4 {
        l.event(Window, i * 6000 - 5500, true);
        assert!(l.event(Failure, i * 6000, true).ours);
    }
    l.event(Window, 18500, true);
    for i in 0..2 {
        let p = l.event(Failure, 24000 + i, true);
        assert!(p.launch && !p.ours && p.software);
    }
    assert!(l.event(Failure, 24002, true).emergency);
}

#[test]
fn a_program_without_a_window() {
    let mut l = locker();
    assert!(l.event(Immediate, 0, true).ours);
    l.outputs(0, &[1]);
    let again = l.event(Timer, PATIENCE, true);
    assert!(again.kill && again.ours && !again.unlock);
    assert!(!l.event(Timer, 2 * PATIENCE, true).kill);
    let other = l.event(Timer, 3 * PATIENCE, true);
    assert!(other.kill && other.launch && !other.ours);
}

#[test]
fn no_screen_is_not_a_failure() {
    let mut l = locker();
    l.event(Immediate, 0, false);
    l.outputs(0, &[]);
    assert_eq!((l.timer(1), l.acquiring()), (-1, 0));
    assert!(!l.event(Timer, 10 * PATIENCE, false).kill);
    l.outputs(1_000_000, &[1]);
    assert_eq!(l.timer(1_000_001) as u64, PATIENCE - 1);
    l.event(Window, 1_000_100, false);
    for on in [&[][..], &[1]] {
        l.outputs(1_000_200, on);
        assert_eq!(l.timer(1_000_200), -1);
    }
}

#[test]
fn screens_that_go_off_need_no_cover() {
    let mut l = locker();
    l.event(Connected, 0, false);
    l.event(Sleep, 0, false);
    l.outputs(0, &[1, 2, 3]);
    let generation = l.acquiring();
    l.presented(generation, 1);
    l.outputs(5, &[1, 2, 4]);
    assert!(l.delay_sleep());
    l.outputs(6, &[1, 4]);
    assert!(l.active() && !l.delay_sleep());
}

#[test]
fn no_signal_before_the_window() {
    let mut l = locker();
    l.event(Idle, 0, false);
    assert!(!l.event(Immediate, 1, false).signal);
    assert!(l.event(Window, 2, false).signal);
    assert!(!l.event(Window, 3, false).signal);
    assert!(!l.event(Delayed, 4, false).signal);
    assert!(l.event(Immediate, 5, false).signal);
}

#[test]
fn sleep_waits_for_each_new_frame() {
    let mut l = locker();
    l.event(Connected, 0, false);
    assert!(l.delay_sleep());
    l.event(Idle, 1, false);
    let old = l.acquiring();
    l.event(Activity, 2, false);
    assert!(l.event(Sleep, 3, false).lock);
    assert!(l.active());
    let generation = l.acquiring();
    l.outputs(3, &[1,2]);
    l.presented(old, 1);
    l.presented(generation, 2);
    assert!(l.delay_sleep());
    assert!(!l.event(Activity, 4, false).unlock);
    let p = l.event(Success, 5, false);
    assert!(p.launch && !p.unlock && !p.software);
    l.presented(generation, 1);
    assert!(!l.delay_sleep());
    l.event(Wake, 100, false);
    assert!(l.active() && l.delay_sleep());
    assert!(l.event(Unlock, 101, false).terminate);
    assert!(l.event(Failure, 102, false).unlock);
}

#[test]
fn bounded_wait_and_relock() {
    let mut l = locker();
    l.event(Connected, 0, false);
    l.event(Idle, 1, false);
    l.outputs(1, &[1]);
    assert!(!l.event(Sleep, 2, false).lock);
    assert_eq!(l.timer(3), 2999);
    l.event(Timer, 3002, false);
    assert!(!l.delay_sleep() && l.active());
    l.event(Wake, 3003, false);
    let late = 1 + PATIENCE;
    assert!(!l.event(Timer, late - 1, false).kill);
    assert!(l.event(Timer, late, false).kill);
    l.event(Unlock, late + 1, false);
    let restart = l.event(Immediate, late + 2, false);
    assert!(restart.kill && restart.launch && !restart.unlock);
    l.event(Unlock, late + 3, false);
    assert!(l.event(Timer, late + 2003, false).unlock);
}

#[test]
fn shortcuts_and_printable_keys() {
    assert!(allowed("/component/kmix", Some("mic_mute")));
    assert!(!allowed("/component/kwin", Some("mute")));
    assert!(!allowed("/component/unknown", None));
    assert_eq!(shortcut(32, 256, 256, true), 0);
    assert_eq!(shortcut(126, 0, 256, false), 0);
    assert_eq!(shortcut(65, 768, 256, false), 577);
    assert_eq!(shortcut(128, 256, 256, true), 384);
}

#[test]
fn late_power_reply() {
    let mut l = locker();
    let a = l.inhibit(":1.4");
    let b = l.inhibit(":1.4");
    assert!(l.power_reply(a, 0));
    assert_eq!(l.vanished(":1.4"), [0, u32::MAX]);
    assert_eq!(l.take_power(a), Some(0));
    assert_eq!(l.take_power(b), None);
    assert!(!l.power_reply(b, 99));
}

#[test]
fn the_text_gets_one_more_try_at_wake() {
    let mut l = locker();
    l.event(Immediate, 0, true);
    l.outputs(0, &[1]);
    let mut last = Plan::default();
    for at in 1..=4 { last = l.event(Failure, at, true); }
    assert!(last.emergency && l.active());
    let again = l.event(Wake, 10, true);
    assert!(again.launch && !again.unlock && !again.emergency);
    assert!(l.event(Failure, 11, true).emergency);
    assert!(l.active());
}

#[test]
fn slow_tries_get_more_time() {
    let mut l = locker();
    l.event(Immediate, 0, false);
    l.outputs(0, &[1]);
    assert!(l.event(Timer, PATIENCE, false).launch);
    assert!(!l.event(Timer, 2 * PATIENCE + PATIENCE - 1, false).kill);
    assert!(l.event(Timer, 3 * PATIENCE, false).launch);
    assert!(!l.event(Timer, 7 * PATIENCE - 1, false).kill);
}
