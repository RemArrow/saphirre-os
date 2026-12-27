// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_wayland::outputs::{self, Fault, Setting};

#[repr(C)]
pub struct Wish {
    enabled: bool,
    mirrors_itself: bool,
    moved: bool,
    mode: Fault,
    x: i32,
    y: i32,
}

#[repr(C)]
pub struct Verdict {
    fault: Fault,
    screen: usize,
}

/// 0 if there is no such scale.
#[unsafe(no_mangle)]
extern "C" fn facet_outputs_scale(wish: f64) -> f64 { outputs::scale(wish).unwrap_or(0.0) }

#[unsafe(no_mangle)]
extern "C" fn facet_outputs_allows(setting: u32, value: u32) -> bool { Setting::from_number(setting).is_some_and(|setting| setting.allows(value)) }

#[unsafe(no_mangle)]
extern "C" fn facet_outputs_color_source(number: u32) -> u32 { outputs::color_source(number) }

#[unsafe(no_mangle)]
extern "C" fn facet_outputs_transform(number: i32) -> u32 { outputs::transform(number) }

#[unsafe(no_mangle)]
extern "C" fn facet_outputs_brightness_is_wrong(wish: i32) -> bool { outputs::brightness_is_wrong(wish) }

#[unsafe(no_mangle)]
extern "C" fn facet_outputs_abilities(flags: u32) -> u32 { outputs::abilities(flags) }

#[unsafe(no_mangle)]
extern "C" fn facet_outputs_mode_fault(width: i32, height: i32, refresh: u32) -> Fault { outputs::mode_fault(width, height, refresh) }

/// # Safety
/// There must be as many wishes as `len` says.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_outputs_check(wishes: *const Wish, len: usize) -> Verdict {
    let wishes: Vec<_> = unsafe { crate::slice(wishes, len) }
        .iter()
        .map(|wish| outputs::Wish { enabled: wish.enabled, mirrors_itself: wish.mirrors_itself, mode: wish.mode, position: wish.moved.then_some((wish.x, wish.y)) })
        .collect();
    let (fault, screen) = outputs::check(&wishes);
    Verdict { fault, screen }
}
