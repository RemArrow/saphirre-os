// SPDX-FileCopyrightText: 2016 Sebastian Kügler <sebas@kde.org>
// SPDX-FileCopyrightText: 2018 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2022 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screens that are plugged in, and how to arrange them. After KScreen's `OsdAction`, which only knows what to do with two.
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use wayland_client::backend::ObjectId;
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_registry::WlRegistry};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop, event_created_child};

#[allow(clippy::all, clippy::pedantic, dead_code, unused_imports, missing_docs)]
mod device {
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("/usr/share/plasma-wayland-protocols/kde-output-device-v2.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("/usr/share/plasma-wayland-protocols/kde-output-device-v2.xml");
}
#[allow(clippy::all, clippy::pedantic, dead_code, unused_imports, missing_docs)]
mod management {
    use super::device::{kde_output_device_mode_v2, kde_output_device_v2};
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use super::super::device::__interfaces::*;
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("/usr/share/plasma-wayland-protocols/kde-output-management-v2.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("/usr/share/plasma-wayland-protocols/kde-output-management-v2.xml");
}
use management::kde_mode_list_v2::KdeModeListV2;
use management::kde_output_configuration_v2::{self, KdeOutputConfigurationV2};
use device::kde_output_device_mode_v2::{self, KdeOutputDeviceModeV2};
use device::kde_output_device_registry_v2::{self, KdeOutputDeviceRegistryV2};
use device::kde_output_device_v2::{self, Capability, KdeOutputDeviceV2};
use management::kde_output_management_v2::KdeOutputManagementV2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    External,
    BuiltIn,
    Mirror,
    Left,
    Right,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mode {
    id: Option<ObjectId>,
    size: (i32, i32),
    /// In mHz
    refresh: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
    id: String,
    /// Of the socket, such as `eDP-1`
    pub name: String,
    pub is_on: bool,
    can_be_off: bool,
    position: (i32, i32),
    scale: f64,
    /// By a quarter
    is_turned: bool,
    modes: Vec<Mode>,
    /// One of `modes`
    mode: Option<Mode>,
    /// The first ones get the panel.
    priority: u32,
    is_known: bool,
}

/// What becomes of a display
#[derive(Clone, Debug, PartialEq)]
struct Change {
    is_on: bool,
    position: (i32, i32),
    mode: Option<Mode>,
    /// The display that this one shows, too
    source: String,
    priority: u32,
}

impl Display {
    fn is_built_in(&self) -> bool {
        let name = self.name.to_ascii_uppercase();
        ["LVDS", "IDP", "EDP", "LCD", "DSI"].iter().any(|kind| name.starts_with(kind))
    }

    /// The one that it has, or the largest and fastest
    fn best_mode(&self) -> Option<Mode> {
        let area = |m: &Mode| i64::from(m.size.0) * i64::from(m.size.1);
        self.mode.clone().or_else(|| self.modes.iter().max_by_key(|m| (area(m), m.refresh)).cloned())
    }

    fn width(&self) -> i32 {
        let (width, height) = self.best_mode().unwrap_or_default().size;
        let pixels = if self.is_turned { height } else { width };
        #[allow(clippy::cast_possible_truncation, reason = "no display is that large")]
        let width = (f64::from(pixels) / self.scale.max(0.1)).ceil() as i32;
        width
    }
}

/// The built-in display, or the first one of a computer that doesn't have any
fn main(all: &[Display]) -> usize { all.iter().position(Display::is_built_in).unwrap_or(0) }

/// The one to ask on
pub fn place(all: &[Display]) -> Option<&Display> {
    let on = || all.iter().filter(|d| d.is_on && d.mode.is_some());
    on().find(|d| d.is_built_in()).or_else(|| on().min_by_key(|d| d.priority))
}

/// None if there is nothing to choose from
fn plan(all: &[Display], wish: Wish) -> Option<Vec<Change>> {
    if all.len() < 2 {
        return None;
    }
    let main = main(all);
    let mut changes: Vec<_> = all
        .iter()
        .map(|d| Change { is_on: true, position: d.position, mode: d.mode.clone(), source: String::new(), priority: d.priority })
        .collect();
    // Those that are on stay in their order.
    let mut others: Vec<_> = (0..all.len()).filter(|i| *i != main).collect();
    others.sort_by_key(|i| (!all[*i].is_on, all[*i].position));
    let mut row = |order: &[usize]| {
        let mut x = 0;
        for &i in order {
            changes[i].position = (x, 0);
            // One that was off has none.
            changes[i].mode = all[i].best_mode();
            x += all[i].width();
        }
    };
    // Some displays are always on.
    let stay = |i: &usize| !all[*i].can_be_off;
    match wish {
        Wish::External => row(&[&*others, &[main]].concat()),
        Wish::BuiltIn => row(&[main].into_iter().chain(others.iter().copied().filter(stay)).collect::<Vec<_>>()),
        Wish::Right => row(&[&[main], &*others].concat()),
        Wish::Left => row(&[&*others, &[main]].concat()),
        // The compositor finds modes that fit.
        Wish::Mirror => others.iter().for_each(|i| changes[*i].source.clone_from(&all[main].id)),
    }
    match wish {
        Wish::External => changes[main].is_on = stay(&main),
        Wish::BuiltIn => others.iter().for_each(|i| changes[*i].is_on = stay(i)),
        _ => {}
    }
    let mut order: Vec<_> = (0..all.len()).filter(|i| changes[*i].is_on).collect();
    order.sort_by_key(|i| (changes[*i].priority, &all[*i].name));
    changes.iter_mut().for_each(|c| c.priority = 0);
    for (priority, i) in (1..).zip(order) {
        changes[i].priority = priority;
    }
    Some(changes)
}

#[derive(Default)]
struct State {
    /// In the compositor's order
    displays: Vec<(KdeOutputDeviceV2, Display)>,
    modes: HashMap<ObjectId, (KdeOutputDeviceModeV2, Mode)>,
    /// If somebody has asked for a change
    answer: Option<Result<(), String>>,
}

impl State {
    fn display(&mut self, device: &KdeOutputDeviceV2) -> Option<&mut Display> { self.displays.iter_mut().find(|(d, _)| d == device).map(|(_, d)| d) }

    /// Modes say what they're like after the display has named them.
    fn all(&self) -> Vec<Display> {
        let whole = |mode: &Mode| mode.id.as_ref().and_then(|id| self.modes.get(id)).map(|(_, m)| m.clone());
        let known = self.displays.iter().filter(|(_, d)| d.is_known);
        known.map(|(_, d)| Display { modes: d.modes.iter().filter_map(whole).collect(), mode: d.mode.as_ref().and_then(whole), ..d.clone() }).collect()
    }
}

fn open() -> Result<(State, EventQueue<State>, GlobalList)> {
    let connection = Connection::connect_to_env().context("no compositor")?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
    let _: KdeOutputDeviceRegistryV2 = globals.bind(&queue.handle(), 21..=26, ())?;
    let mut state = State::default();
    // The displays come with the first answer, and what they're like with the second.
    for _ in 0..2 {
        queue.roundtrip(&mut state)?;
    }
    Ok((state, queue, globals))
}

/// Tells which displays there are, now and whenever that changes.
pub fn watch(mut tell: impl FnMut(Vec<Display>)) -> Result<()> {
    let (mut state, mut queue, _globals) = open()?;
    let mut old = state.all();
    tell(old.clone());
    loop {
        queue.blocking_dispatch(&mut state)?;
        let new = state.all();
        if new != old {
            tell(new.clone());
            old = new;
        }
    }
}

/// Arranges the displays, and waits until it's done.
pub fn arrange(wish: Wish) -> Result<()> {
    let (mut state, mut queue, globals) = open()?;
    let all = state.all();
    let Some(plan) = plan(&all, wish) else { return Ok(()) };
    let handle = queue.handle();
    let management: KdeOutputManagementV2 = globals.bind(&handle, 13..=22, ())?;
    let new = management.create_configuration(&handle, ());
    for (display, change) in all.iter().zip(&plan) {
        let Some((device, _)) = state.displays.iter().find(|(_, d)| d.id == display.id) else { continue };
        if change.is_on != display.is_on {
            new.enable(device, change.is_on.into());
        }
        if change.position != display.position {
            new.position(device, change.position.0, change.position.1);
        }
        let mode = change.mode.as_ref().filter(|_| change.mode != display.mode).and_then(|m| state.modes.get(m.id.as_ref()?));
        if let Some((mode, _)) = mode {
            new.mode(device, mode);
        }
        new.set_priority(device, change.priority);
        new.set_replication_source(device, change.source.clone());
    }
    new.apply();
    let answer = loop {
        queue.blocking_dispatch(&mut state)?;
        if let Some(answer) = state.answer.take() {
            break answer;
        }
    };
    new.destroy();
    queue.flush()?;
    match answer {
        Ok(()) => Ok(()),
        Err(reason) => bail!("the compositor can't do that: {reason}"),
    }
}

impl Dispatch<KdeOutputDeviceRegistryV2, ()> for State {
    fn event(state: &mut Self, _: &KdeOutputDeviceRegistryV2, event: kde_output_device_registry_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        if let kde_output_device_registry_v2::Event::Output { output } = event {
            state.displays.push((output, Display { scale: 1.0, can_be_off: true, ..Display::default() }));
        }
    }

    event_created_child!(State, KdeOutputDeviceRegistryV2, [kde_output_device_registry_v2::EVT_OUTPUT_OPCODE => (KdeOutputDeviceV2, ())]);
}

impl Dispatch<KdeOutputDeviceV2, ()> for State {
    fn event(state: &mut Self, device: &KdeOutputDeviceV2, event: kde_output_device_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        use kde_output_device_v2::Event as E;
        if let E::Removed = event {
            state.displays.retain(|(d, _)| d != device);
            device.release();
            return;
        }
        if let E::Mode { mode } = &event {
            state.modes.insert(mode.id(), (mode.clone(), Mode { id: Some(mode.id()), ..Mode::default() }));
        }
        let Some(display) = state.display(device) else { return };
        match event {
            E::Uuid { uuid } => display.id = uuid,
            E::Name { name } => display.name = name,
            E::Enabled { enabled } => display.is_on = enabled != 0,
            E::Geometry { x, y, transform, .. } => (display.position, display.is_turned) = ((x, y), transform % 2 == 1),
            E::Scale { factor } => display.scale = factor,
            E::Mode { mode } => display.modes.push(Mode { id: Some(mode.id()), ..Mode::default() }),
            E::CurrentMode { mode } => display.mode = Some(Mode { id: Some(mode.id()), ..Mode::default() }),
            E::Priority { priority } => display.priority = priority,
            // Older compositors don't say it.
            E::Capabilities { flags } => display.can_be_off = device.version() < 25 || u32::from(flags) & Capability::Disable.bits() != 0,
            E::Done => display.is_known = true,
            _ => {}
        }
    }

    event_created_child!(State, KdeOutputDeviceV2, [kde_output_device_v2::EVT_MODE_OPCODE => (KdeOutputDeviceModeV2, ())]);
}

impl Dispatch<KdeOutputDeviceModeV2, ()> for State {
    fn event(state: &mut Self, mode: &KdeOutputDeviceModeV2, event: kde_output_device_mode_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        use kde_output_device_mode_v2::Event as E;
        let id = mode.id();
        match event {
            E::Size { width, height } => _ = state.modes.get_mut(&id).map(|(_, m)| m.size = (width, height)),
            E::Refresh { refresh } => _ = state.modes.get_mut(&id).map(|(_, m)| m.refresh = refresh),
            E::Removed => _ = state.modes.remove(&id),
            _ => {}
        }
    }
}

impl Dispatch<KdeOutputConfigurationV2, ()> for State {
    fn event(state: &mut Self, _: &KdeOutputConfigurationV2, event: kde_output_configuration_v2::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        use kde_output_configuration_v2::Event as E;
        match event {
            E::Applied => state.answer = Some(Ok(())),
            // The reason may have come before.
            E::Failed => _ = state.answer.get_or_insert_with(|| Err("it doesn't say why".to_owned())),
            E::FailureReason { reason } => state.answer = Some(Err(reason)),
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

delegate_noop!(State: KdeOutputManagementV2);
delegate_noop!(State: KdeModeListV2);

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(width: i32, height: i32, refresh: i32) -> Mode { Mode { id: None, size: (width, height), refresh } }

    fn display(name: &str, is_on: bool, x: i32, priority: u32) -> Display {
        let modes = vec![mode(1920, 1080, 60000), mode(2560, 1440, 60000), mode(2560, 1440, 144_000), mode(1280, 720, 240_000)];
        let mode = is_on.then(|| modes[0].clone());
        Display { id: format!("id-{name}"), name: name.into(), is_on, can_be_off: true, position: (x, 0), scale: 1.0, modes, mode, priority, ..Display::default() }
    }

    fn short(all: &[Display], wish: Wish) -> Vec<String> {
        let describe = |(d, c): (&Display, &Change)| {
            let place = if c.is_on { format!("{} at {}", c.priority, c.position.0) } else { "off".to_owned() };
            let mode = c.mode.as_ref().filter(|_| c.mode != d.mode).map(|m| format!(" {}x{}@{}", m.size.0, m.size.1, m.refresh / 1000));
            format!("{} {place}{}{}", d.name, mode.unwrap_or_default(), if c.source.is_empty() { String::new() } else { format!(" shows {}", c.source) })
        };
        all.iter().zip(&plan(all, wish).unwrap()).map(describe).collect()
    }

    #[test]
    fn two() {
        let all = [display("HDMI-A-1", false, 0, 0), display("eDP-1", true, 0, 1)];
        assert_eq!(short(&all, Wish::External), ["HDMI-A-1 1 at 0 2560x1440@144", "eDP-1 off"]);
        assert_eq!(short(&all, Wish::BuiltIn), ["HDMI-A-1 off", "eDP-1 1 at 0"]);
        assert_eq!(short(&all, Wish::Mirror), ["HDMI-A-1 1 at 0 shows id-eDP-1", "eDP-1 2 at 0"]);
        assert_eq!(short(&all, Wish::Right), ["HDMI-A-1 1 at 1920 2560x1440@144", "eDP-1 2 at 0"]);
        assert_eq!(short(&all, Wish::Left), ["HDMI-A-1 1 at 0 2560x1440@144", "eDP-1 2 at 2560"]);
        assert_eq!(place(&all).unwrap().name, "eDP-1");
    }

    #[test]
    fn three() {
        let all = [display("DP-2", true, 4000, 3), display("DP-1", true, 1920, 2), display("eDP-1", true, 0, 1)];
        assert_eq!(short(&all, Wish::Right), ["DP-2 3 at 3840", "DP-1 2 at 1920", "eDP-1 1 at 0"]);
        assert_eq!(short(&all, Wish::Left), ["DP-2 3 at 1920", "DP-1 2 at 0", "eDP-1 1 at 3840"]);
        assert_eq!(short(&all, Wish::External), ["DP-2 2 at 1920", "DP-1 1 at 0", "eDP-1 off"]);
        assert_eq!(short(&all, Wish::BuiltIn), ["DP-2 off", "DP-1 off", "eDP-1 1 at 0"]);
    }

    #[test]
    fn sizes() {
        let mut all = [display("DP-1", true, 0, 2), display("DP-2", true, 1920, 1)];
        // Nothing is built in, so the first one counts as that.
        all[0].scale = 1.35;
        assert_eq!(short(&all, Wish::Right), ["DP-1 2 at 0", "DP-2 1 at 1423"]);
        all[0].is_turned = true;
        assert_eq!(short(&all, Wish::Right), ["DP-1 2 at 0", "DP-2 1 at 800"]);
        assert_eq!(place(&all).unwrap().name, "DP-2");
    }

    #[test]
    fn nothing_to_choose() {
        assert_eq!(plan(&[], Wish::Left), None);
        assert_eq!(plan(&[display("eDP-1", true, 0, 1)], Wish::External), None);
        assert!(place(&[]).is_none());
        let mut all = [display("eDP-1", true, 0, 1), display("DP-1", true, 1920, 2)];
        all[0].can_be_off = false;
        assert_eq!(short(&all, Wish::External), ["eDP-1 1 at 1920", "DP-1 2 at 0"]);
    }
}
