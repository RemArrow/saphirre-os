// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{slice, slice_mut, text::Utf16};
use facet_geometry::Rect;
use facet_input::idle::{self, Step, Wish};
use facet_input::method::{self, Changes, Fields, Focus, Message, Panel, Reaction, Room, Style, Symbol, Update};
use facet_input::tablet::{self, Device, Guess, Mode};

#[unsafe(no_mangle)]
extern "C" fn facet_fields_focus(fields: Fields, supports2: bool, supports3: bool) -> Focus { fields.focus(supports2, supports3) }

/// Arrays can't be returned to C++ on their own.
#[repr(C)]
struct Messages {
    order: [Message; 4],
}

#[unsafe(no_mangle)]
extern "C" fn facet_fields_update(fields: Fields, what: Update) -> Messages { Messages { order: fields.update(what) } }

#[unsafe(no_mangle)]
extern "C" fn facet_fields_cursor(fields: Fields, v2: &Rect<f64>, v3: &Rect<f64>, window: &Rect<f64>) -> Rect<f64> { fields.cursor(*v2, *v3, *window) }

#[unsafe(no_mangle)]
extern "C" fn facet_fields_style(fields: Fields, index: u32, length: u32, style: u32) -> Style { fields.style(index, length, style) }

#[unsafe(no_mangle)]
extern "C" fn facet_fields_commit(fields: Fields) -> Changes { fields.commit() }

#[unsafe(no_mangle)]
extern "C" fn facet_fields_delete(fields: Fields, index: i32, length: u32) -> Changes { fields.delete(index, length) }

/// # Safety
/// There have to be `count` ranges, and nobody else may look at them during the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_fields_preedit(fields: Fields, cursor: i32, empty: bool, ranges: *mut [u32; 2], count: usize) -> Changes {
    fields.preedit(cursor, empty, unsafe { slice_mut(ranges, count) })
}

#[unsafe(no_mangle)]
extern "C" fn facet_method_symbol(state: i32, v2: bool, effects: bool) -> Symbol { method::symbol(state, v2, effects) }

#[unsafe(no_mangle)]
extern "C" fn facet_method_repeat(rate: i32, focused: bool, by_us: bool) -> i32 { method::repeat(rate, focused, by_us) }

#[unsafe(no_mangle)]
extern "C" fn facet_method_automatic(setting: i32, touch: bool, pen: bool) -> bool { method::automatic(setting, touch, pen) }

#[unsafe(no_mangle)]
extern "C" fn facet_method_changed(reason: u32) -> Reaction { method::changed(reason) }

#[unsafe(no_mangle)]
extern "C" fn facet_method_wanted(panel: Panel, allowed: bool, requested: bool) -> bool { panel.wanted(allowed, requested) }

#[unsafe(no_mangle)]
extern "C" fn facet_method_room(panel: Panel, shown: bool, ready: bool) -> Room { panel.room(shown, ready) }

#[unsafe(no_mangle)]
extern "C" fn facet_method_covered(window: &Rect<f64>, panel: &Rect<f64>, buffer: &Rect<f64>) -> Rect<f64> { method::covered(*window, *panel, *buffer) }

#[unsafe(no_mangle)]
extern "C" fn facet_method_quiet() -> i32 { method::QUIET_MS }

#[unsafe(no_mangle)]
extern "C" fn facet_method_restart(crashes: &mut u32) -> bool { method::restart(crashes) }

#[unsafe(no_mangle)]
extern "C" fn facet_tablet_matters(switch: bool, touch: bool, pointer: bool) -> bool { tablet::matters(switch, touch, pointer) }

/// # Safety
/// There have to be `count` devices.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_tablet_guess(devices: *const Device, count: usize) -> Guess { tablet::guess(unsafe { slice(devices, count) }) }

/// # Safety
/// The text must still be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_tablet_read(setting: Utf16) -> Mode { Mode::read(unsafe { setting.letters() }) }

#[unsafe(no_mangle)]
extern "C" fn facet_tablet_effective(mode: Mode, tablet: bool) -> bool { mode.effective(tablet) }

#[unsafe(no_mangle)]
extern "C" fn facet_idle_step(event: idle::Event, ignores: bool, inhibited: &mut bool, idle: &mut bool) -> Step { idle::step(event, ignores, inhibited, idle) }

#[unsafe(no_mangle)]
extern "C" fn facet_idle_wish(internal: bool, unmanaged: bool, seen: bool, awake: bool) -> Wish { idle::wish(internal, unmanaged, seen, awake) }
