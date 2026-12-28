// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use crate::words::{Choice, Words, or_null};
use crate::{Out, slice};
use facet_pages::rules::{self, Candidate, Fresh, List, Policy, State};
use std::ffi::c_char;

#[repr(C)]
pub struct Property {
    key: *const c_char,
    name: *const c_char,
    section: *const c_char,
    icon: *const c_char,
    told: *const c_char,
    tip: Words,
    kind: u32,
    policy: u32,
    flags: u32,
    list: u32,
}

/// Says if there is one with this number.
#[unsafe(no_mangle)]
extern "C" fn facet_rulepage_property(number: usize, x11: bool, to: &mut Out<Property>) -> bool {
    let Some(property) = rules::property(number, x11) else { return false };
    to.write(Property {
        key: property.key.as_ptr(),
        name: property.name.as_ptr(),
        section: property.section.as_ptr(),
        icon: property.icon.as_ptr(),
        told: or_null(property.told),
        tip: property.tip.into(),
        kind: property.kind as u32,
        policy: property.policy() as u32,
        flags: property.flags,
        list: property.list as u32,
    });
    true
}

/// The choices of a list, one after the other. Says if there is one with this number.
#[unsafe(no_mangle)]
extern "C" fn facet_rulepage_choice(list: u32, number: usize, to: &mut Out<Choice>) -> bool { Choice::give(rules::choices(List::new(list)), number, to) }

#[unsafe(no_mangle)]
extern "C" fn facet_rulepage_policy(policy: u32, number: usize, to: &mut Out<Choice>) -> bool { Choice::give(&rules::policies(Policy::new(policy)), number, to) }

#[unsafe(no_mangle)]
extern "C" fn facet_rulepage_meant(policy: u32, saved: i32) -> i32 { rules::meant(Policy::new(policy), saved) }

#[unsafe(no_mangle)]
extern "C" fn facet_rulepage_kinds(picked: u32, offered: u32, before: u32) -> u32 { rules::kinds(picked, offered, before) }

#[unsafe(no_mangle)]
extern "C" fn facet_rulepage_kind(kind: i32) -> u32 { facet_policy::rules::kind_bit(kind) }

/// # Safety
/// `states` must point to `len` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rulepage_warnings(states: *const State, len: usize) -> u32 { rules::warnings(unsafe { slice(states, len) }) }

/// The number of the rule, or -1.
///
/// # Safety
/// `rules` must point to `len` of them.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rulepage_best(rules: *const Candidate, len: usize, whole_program: bool, has_parent: bool) -> isize {
    rules::best(unsafe { slice(rules, len) }, whole_program, has_parent).map_or(-1, |rule| rule as isize)
}

/// # Safety
/// All the texts must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_rulepage_fresh(name: Utf16, class: Utf16, role: Utf16, kind: i32, whole_program: bool) -> Fresh {
    unsafe { rules::fresh(name.letters(), class.letters(), role.letters(), kind, whole_program) }
}
