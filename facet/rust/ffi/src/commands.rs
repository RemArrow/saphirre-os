// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use facet_policy::commands::{Command, Operation, Wheel};

/// # Safety
/// `name` must be there, as for the next two.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_command_named(name: Utf16, restricted: bool) -> i32 { Command::named(unsafe { name.letters() }, restricted) as i32 }

/// # Safety
/// As for `facet_command_named`.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_command_operation(name: Utf16, restricted: bool) -> Operation { Operation::named(unsafe { name.letters() }, restricted) }

/// # Safety
/// As for `facet_command_named`.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_command_wheel(name: Utf16) -> Wheel { Wheel::named(unsafe { name.letters() }) }

#[unsafe(no_mangle)]
extern "C" fn facet_command_turned(wheel: i32, up: bool) -> i32 { Wheel::new(wheel).turned(up) as i32 }
