// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use facet_effects::night::{Event, Facts, Night, Sky, Step, Wishes};

/// `data` stays valid until the next call with the same Night.
#[repr(C)]
pub struct Steps {
    data: *const Step,
    len: usize,
    timers: [i32; 4],
}

fn steps(night: &Night) -> Steps { Steps { data: night.steps.as_ptr(), len: night.steps.len(), timers: night.timers } }

#[unsafe(no_mangle)]
extern "C" fn facet_night_new() -> Box<Night> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_night_free(_night: Option<Box<Night>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_night_facts(night: &Night) -> Facts { night.facts }

#[unsafe(no_mangle)]
extern "C" fn facet_night_settings(night: &mut Night, wishes: Wishes) -> Steps {
    night.settings(wishes);
    steps(night)
}

#[unsafe(no_mangle)]
extern "C" fn facet_night_event(night: &mut Night, event: Event, sky: &Sky) -> Steps {
    night.event(event, sky);
    steps(night)
}

#[unsafe(no_mangle)]
extern "C" fn facet_night_preview(night: &mut Night, kelvin: u32, sky: &Sky) -> Steps {
    night.preview(kelvin, sky);
    steps(night)
}
