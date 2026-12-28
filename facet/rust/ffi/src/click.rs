// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_input::click::{self, Clicked, Command, Commands, Direction, FramePress, Plan};

/// The number of a command, or -1.
fn number(command: Option<Command>) -> i32 { command.map_or(-1, |command| command as i32) }

#[unsafe(no_mangle)]
extern "C" fn facet_click_chosen(button: u32, commands: &Commands) -> i32 { number(click::chosen(button, commands)) }

#[unsafe(no_mangle)]
extern "C" fn facet_click_press(button: u32, active: bool, behind: bool, commands: &Commands) -> i32 {
    number(click::press(button, active, behind, commands))
}

#[unsafe(no_mangle)]
extern "C" fn facet_click_everywhere(held: u32, wanted: u32, shortcuts_off: bool, constrained: bool) -> bool {
    click::everywhere(held, wanted, shortcuts_off, constrained)
}

#[unsafe(no_mangle)]
extern "C" fn facet_click_consumes(command: Command, active: bool, focusable: bool, movable: bool) -> bool { command.consumes(active, focusable, movable) }

#[unsafe(no_mangle)]
extern "C" fn facet_click_plan(command: Command, window: Clicked) -> Plan { click::plan(command, window) }

#[unsafe(no_mangle)]
extern "C" fn facet_click_frame(button: u32, commands: &Commands) -> FramePress { click::frame_press(button, commands) }

#[unsafe(no_mangle)]
extern "C" fn facet_click_double(section: u32, title_bar: i32, borders: bool) -> i32 { click::double_click(section, title_bar, borders) }

#[unsafe(no_mangle)]
extern "C" fn facet_click_on_title_bar(section: u32, edge: u32) -> bool { click::on_title_bar(section, edge) }

#[unsafe(no_mangle)]
extern "C" fn facet_wheel_steps(turned: &mut f64, delta: f64, v120: i32) -> f64 { click::steps(turned, delta, v120) }

#[unsafe(no_mangle)]
extern "C" fn facet_wheel_direction(sideways: bool, delta: f64) -> Direction { click::direction(sideways, delta) }
