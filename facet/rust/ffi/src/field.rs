// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_geometry::Rect;
use facet_wayland::field::{self, Change, Field};

use crate::text::Utf16;

/// What counts right now. The texts and the actions stay where they are until the field changes.
#[repr(C)]
pub struct Look {
    enabled: bool,
    serial: u32,
    hints: u32,
    purpose: u32,
    cursor_at: i32,
    anchor_at: i32,
    cursor: Rect<f64>,
    text: Utf16,
    preedit: Utf16,
    preedit_begin: u32,
    preedit_end: u32,
    actions: *const u32,
    action_count: usize,
}

#[unsafe(no_mangle)]
extern "C" fn facet_field_hints(bits: u32, third: bool) -> u32 { field::hints(bits, third) }

#[unsafe(no_mangle)]
extern "C" fn facet_field_purpose(number: u32, third: bool) -> u32 { field::purpose(number, third) }

#[unsafe(no_mangle)]
extern "C" fn facet_field_purpose_for_method(purpose: u32) -> u32 { field::purpose_for_method(purpose) }

#[unsafe(no_mangle)]
extern "C" fn facet_field_within(text: Utf16, at: i32) -> i32 { field::within(unsafe { text.letters() }, at) }

#[unsafe(no_mangle)]
extern "C" fn facet_field_cursor(x: i32, y: i32, width: i32, height: i32, scale: f64) -> Rect<f64> { field::cursor(x, y, width, height, scale) }

#[unsafe(no_mangle)]
extern "C" fn facet_field_new() -> Box<Field> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_field_free(_field: Option<Box<Field>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_field_look(field: &Field) -> Look {
    let now = &field.now;
    Look {
        enabled: now.enabled,
        serial: field.serial,
        hints: now.content.hints,
        purpose: now.content.purpose,
        cursor_at: now.surrounding.cursor,
        anchor_at: now.surrounding.anchor,
        cursor: now.cursor,
        text: now.surrounding.text.as_slice().into(),
        preedit: now.preedit.text.as_slice().into(),
        preedit_begin: now.preedit.begin,
        preedit_end: now.preedit.end,
        actions: now.actions.as_ptr(),
        action_count: now.actions.len(),
    }
}

#[unsafe(no_mangle)]
extern "C" fn facet_field_enable(field: &mut Field) { field.enable(); }

#[unsafe(no_mangle)]
extern "C" fn facet_field_disable(field: &mut Field) { field.disable(); }

#[unsafe(no_mangle)]
extern "C" fn facet_field_set_content(field: &mut Field, bits: u32, number: u32) { field.set_content(bits, number); }

#[unsafe(no_mangle)]
extern "C" fn facet_field_set_surrounding(field: &mut Field, text: Utf16, cursor: i32, anchor: i32) {
    field.set_surrounding(unsafe { text.letters() }, cursor, anchor);
}

#[unsafe(no_mangle)]
extern "C" fn facet_field_set_cursor(field: &mut Field, x: i32, y: i32, width: i32, height: i32, scale: f64) { field.set_cursor(x, y, width, height, scale); }

/// The bytes are as they came from the program, so they may begin anywhere, and the last number may be incomplete.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_field_set_actions(field: &mut Field, data: *const u8, size: usize) {
    let bytes = unsafe { crate::slice(data, size) };
    field.set_actions(bytes.as_chunks::<4>().0.iter().map(|number| u32::from_ne_bytes(*number)));
}

#[unsafe(no_mangle)]
extern "C" fn facet_field_commit(field: &mut Field) -> bool { field.commit() }

#[unsafe(no_mangle)]
extern "C" fn facet_field_next(field: &mut Field, version: u32) -> Change { field.next(version) }

#[unsafe(no_mangle)]
extern "C" fn facet_field_shown(field: &mut Field) -> bool { field.shown() }

#[unsafe(no_mangle)]
extern "C" fn facet_field_leave(field: &mut Field) { field.leave(); }

#[unsafe(no_mangle)]
extern "C" fn facet_field_set_preedit(field: &mut Field, text: Utf16, begin: u32, end: u32) { field.set_preedit(unsafe { text.letters() }, begin, end); }

#[unsafe(no_mangle)]
extern "C" fn facet_field_done(field: &mut Field) { field.done(); }

#[unsafe(no_mangle)]
extern "C" fn facet_field_shows_preedit(field: &Field) -> bool { field.shows_preedit() }
