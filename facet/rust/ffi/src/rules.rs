// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use crate::{slice, slice_mut};
use facet_policy::rules::{self, Match, Opacity, SUBJECTS};

#[repr(C)]
pub struct Pattern {
    text: Utf16,
    how: u32,
}

impl Pattern {
    /// # Safety
    /// As for `Utf16::letters`.
    unsafe fn read<'a>(&self) -> rules::Pattern<'a> { rules::Pattern { text: unsafe { self.text.letters() }, how: self.how } }
}

#[repr(C)]
pub struct Rule {
    enabled: bool,
    with_name: bool,
    parent: i32,
    kinds: u32,
    class: Pattern,
    role: Pattern,
    machine: Pattern,
    title: Pattern,
    tag: Pattern,
}

#[repr(C)]
pub struct Window {
    kind: i32,
    local: bool,
    has_parent: bool,
    name: Utf16,
    class: Utf16,
    role: Utf16,
    machine: Utf16,
    title: Utf16,
    tag: Utf16,
}

/// # Safety
/// All the texts must be there. `finds` must take any two texts, and mustn't keep them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rule_fits(rule: &Rule, window: &Window, finds: extern "C" fn(Utf16, Utf16) -> bool) -> Match {
    let (rule, window) = unsafe {
        let asks = rules::Rule {
            enabled: rule.enabled,
            kinds: rule.kinds,
            class: rule.class.read(),
            with_name: rule.with_name,
            role: rule.role.read(),
            machine: rule.machine.read(),
            title: rule.title.read(),
            tag: rule.tag.read(),
            parent: (rule.parent != 0).then_some(rule.parent > 0),
        };
        let is = rules::Window {
            kind: window.kind,
            name: window.name.letters(),
            class: window.class.letters(),
            role: window.role.letters(),
            machine: window.machine.letters(),
            local: window.local,
            title: window.title.letters(),
            tag: window.tag.letters(),
            has_parent: window.has_parent,
        };
        (asks, is)
    };
    rule.fits(&window, &|expression, text| finds(expression.into(), text.into()))
}

/// The number of the rule that decides, or -1.
///
/// # Safety
/// `strengths` must point to `len` numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rules_decisive(strengths: *const i32, len: usize, new: bool) -> isize {
    rules::decisive(unsafe { slice(strengths, len) }, new).map_or(-1, |rule| rule as isize)
}

/// # Safety
/// `rules` must point to `len` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rules_opacity(rules: *const Opacity, len: usize, own: f64) -> f64 { rules::opacity(unsafe { slice(rules, len) }, own) }

#[unsafe(no_mangle)]
extern "C" fn facet_rule_tidy(strengths: &mut [i32; SUBJECTS], no_colours: bool, no_size: bool) { rules::tidy(strengths, no_colours, no_size) }

/// # Safety
/// `strengths` must point to `len` numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rule_spend(strengths: *mut i32, len: usize, gone: bool) -> bool { rules::spend(unsafe { slice_mut(strengths, len) }, gone) }
