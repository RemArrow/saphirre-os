// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::State::{Pressed, Released, Repeated};
use super::*;
use access::{Bells, BounceKeys, SlowKeys, StickyConfig, StickyKeys};
use mouse::{Action, MouseKeys};

const MS: i64 = 1_000_000;
const ALL: u32 = SHIFT | CONTROL | ALT | META | ALT_GR;

#[test]
fn bouncing_keys_count_once() {
    let mut keys = BounceKeys::default();
    assert!(!keys.filter(30, Pressed, 0, 100));
    assert!(keys.filter(30, Pressed, 99_999, 100));
    assert!(keys.filter(30, Repeated, 99_999, 100));
    // The rejected press started the delay again, and other keys have their own.
    assert!(keys.filter(30, Pressed, 150_000, 100));
    assert!(!keys.filter(31, Pressed, 150_000, 100));
    assert!(!keys.filter(30, Pressed, 250_000, 100));
    assert!(!keys.filter(30, Released, 250_000, 100));
}

#[test]
fn slow_keys_have_to_be_held() {
    let bells = Bells { press: true, reject: false, accept: true };
    let mut keys = SlowKeys::default();
    let first = keys.filter(30, Pressed, 0, 300, bells);
    assert!(first.consumed && first.bell);
    assert!(keys.filter(30, Repeated, 299 * MS, 300, bells).consumed);
    // The application has not seen the key yet, so the repeated event becomes the press.
    let accepted = keys.filter(30, Repeated, 300 * MS, 300, bells);
    assert_eq!((accepted.state, accepted.consumed, accepted.bell), (Pressed, false, true));
    assert_eq!(keys.filter(30, Repeated, 600 * MS, 300, bells).state, Repeated);
    assert!(!keys.filter(30, Released, 601 * MS, 300, bells).consumed);
    // Nobody hears of a key that was let go too soon.
    keys.filter(30, Pressed, 700 * MS, 300, bells);
    assert!(keys.filter(30, Released, 800 * MS, 300, bells).consumed);
}

fn sticky(config: StickyConfig) -> StickyKeys { StickyKeys { config, ..Default::default() } }
fn tap(keys: &mut StickyKeys, modifier: u32) -> access::Changes {
    keys.key(modifier, Pressed);
    keys.key(modifier, Released)
}

#[test]
fn sticky_keys_latch_then_lock_then_let_go() {
    let mut keys = sticky(StickyConfig { lock: true, notify: true, ..Default::default() });
    assert_eq!(tap(&mut keys, SHIFT).latch, SHIFT);
    let locked = tap(&mut keys, SHIFT);
    assert_eq!((locked.unlatch, locked.lock, locked.notify), (SHIFT, SHIFT, true));
    // Typing leaves a locked modifier alone.
    assert_eq!(keys.key(0, Pressed).unlatch, ALL & !SHIFT);
    assert_eq!(tap(&mut keys, SHIFT).unlock, SHIFT);
    assert_eq!((keys.latched, keys.locked, keys.pressed), (0, 0, 0));
}

#[test]
fn a_shortcut_does_not_latch_its_modifier() {
    let mut keys = sticky(StickyConfig { lock: true, ..Default::default() });
    keys.key(CONTROL, Pressed);
    keys.key(0, Pressed);
    assert_eq!(keys.key(CONTROL, Released), access::Changes::default());
}

#[test]
fn two_keys_at_once_turn_sticky_keys_off() {
    let mut keys = sticky(StickyConfig { lock: true, auto_off: true, ..Default::default() });
    tap(&mut keys, ALT);
    tap(&mut keys, ALT);
    keys.key(META, Pressed);
    let changes = keys.key(0, Pressed);
    assert_eq!((changes.disable, changes.unlatch, changes.unlock), (true, ALL, ALL));
}

#[test]
fn settings_take_locks_away() {
    let mut keys = sticky(StickyConfig { lock: true, ..Default::default() });
    tap(&mut keys, SHIFT);
    tap(&mut keys, SHIFT);
    tap(&mut keys, ALT);
    let changes = keys.configure(StickyConfig::default(), true);
    assert_eq!((changes.unlock, changes.unlatch, keys.latched), (SHIFT, 0, ALT));
    assert_eq!(keys.configure(StickyConfig::default(), false).unlatch, ALT);
}

fn mouse() -> MouseKeys {
    let mut keys = MouseKeys::default();
    keys.configure(true, 10, 0, 20);
    keys
}

#[test]
fn the_number_pad_moves_the_pointer() {
    let mut keys = mouse();
    assert_eq!(keys.key(77, Pressed), Action::Delay);
    assert_eq!(keys.key(72, Pressed), Action::Move);
    let motion = keys.motion(false);
    assert_eq!((motion.x, motion.y), (5.0, -5.0));
    // It gets faster while it repeats, up to the limit.
    assert_eq!(keys.motion(true).x, 10.0);
    assert_eq!(keys.motion(true).x, 20.0);
    assert_eq!([keys.factor(10), keys.factor(11), keys.factor(500)], [20.0; 3]);
    assert_eq!([keys.key(77, Released), keys.key(72, Released)], [Action::Consume, Action::Stop]);
    assert_eq!(keys.step, 0);
}

#[test]
fn the_number_pad_clicks() {
    let mut keys = mouse();
    assert_eq!([keys.key(76, Pressed), keys.key(76, Repeated), keys.key(76, Released)], [Action::Click, Action::Consume, Action::Click]);
    keys.key(74, Pressed);
    assert_eq!(keys.button, 0x111);
    assert_eq!(keys.key(30, Pressed), Action::Pass);
    keys.configure(false, 10, 0, 20);
    assert_eq!(keys.key(77, Pressed), Action::Pass);
}

#[test]
fn symbols_of_keys() {
    let all = |key, on_keypad, with_shift| crate::symbols::symbols(key, on_keypad, with_shift).collect::<Vec<_>>();
    // Letters have both cases.
    assert_eq!([all(0x41, false, false), all(0x41, false, true), all(0xe9, false, true), all(0xff, false, true)], [[0x61], [0x41], [0xc9], [0x13be]]);
    assert_eq!([all(0x39, false, true), all(0x39, true, false), all(0x100_0031, true, false)], [[0x39], [0xffb9], [0xffbf]]);
    // Return is there once, Enter only on the number block, and Shift on both sides.
    assert_eq!([all(0x100_0004, false, false), all(0x100_0005, true, false)], [[0xff0d], [0xff8d]]);
    assert_eq!(all(0x100_0020, false, false), [0xffe1, 0xffe2, 0xffe6]);
    // Everything else is a letter.
    assert_eq!([all(0x20ac, false, false), all(0xd800, false, false), all(0, true, true)], [[0x100_20ac], [0x100_fffd], [0x100_0000]]);
    assert!((0x100_0000..=0x100_1300).all(|key| all(key, false, false).len() <= crate::symbols::MOST));
}
