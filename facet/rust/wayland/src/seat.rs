// SPDX-FileCopyrightText: 2016 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2020 Adrien Faveraux <ad1rie3@hotmail.fr>
// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which button of the mouse was pressed when, which keys are down, who hears about it, and what each program hears about
//! scrolling.

struct Button {
    code: u32,
    /// The number of its last change, which programs give back to say what they answer to.
    serial: u32,
    pressed: bool,
}

/// Every button that was ever used.
#[derive(Default)]
pub struct Buttons(Vec<Button>);

/// What happens after a button changed.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Nobody hears about it: something is being dragged.
    Ignore,
    Send,
    /// Send it, and then look which surface is under the pointer: while a button is down that doesn't change.
    SendAndLook,
    /// What is being dragged falls here.
    Drop,
}

impl Buttons {
    /// `drag`: the number of the press that something is being dragged with.
    pub fn change(&mut self, code: u32, serial: u32, pressed: bool, drag: Option<u32>) -> Step {
        let before = self.serial(code);
        match self.0.iter_mut().find(|b| b.code == code) {
            Some(button) => (button.serial, button.pressed) = (serial, pressed),
            None => self.0.push(Button { code, serial, pressed }),
        }
        match (drag, pressed) {
            (None, true) => Step::Send,
            (None, false) => Step::SendAndLook,
            (Some(drag), false) if drag == before => Step::Drop,
            _ => Step::Ignore,
        }
    }

    /// The number of a button's last change, or 0.
    pub fn serial(&self, code: u32) -> u32 { self.0.iter().find(|b| b.code == code).map_or(0, |b| b.serial) }

    pub fn pressed(&self, code: u32) -> bool { self.0.iter().any(|b| b.code == code && b.pressed) }

    pub fn any_pressed(&self) -> bool { self.0.iter().any(|b| b.pressed) }

    /// Whether this is the number of a press that still lasts.
    pub fn holds(&self, serial: u32) -> bool { self.0.iter().any(|b| b.serial == serial && b.pressed) }
}

/// The kernel's number for a `Qt::MouseButton`, or 0. Qt names the buttons on the side by what they do, and the kernel's
/// numbers end before Qt's do.
pub fn code(button: u32) -> u32 {
    const CODES: [u32; 16] = [0x110, 0x111, 0x112, 0x116, 0x115, 0x117, 0x114, 0x113, 0x118, 0x119, 0x11a, 0x11b, 0x11c, 0x11d, 0x11e, 0x11f];
    if button.is_power_of_two() { CODES.get(button.trailing_zeros() as usize).copied().unwrap_or(0) } else { 0 }
}

/// The keys that the program with the keyboard knows to be down, in the order in which it heard of them.
#[derive(Default)]
pub struct Keys(Vec<u32>);

impl Keys {
    /// Another program gets the keyboard, while these are down.
    pub fn begin(&mut self, down: &[u32]) {
        self.0.clear();
        self.0.extend_from_slice(down);
    }

    /// Whether the program hears about it. `state` is a `KeyboardKeyState`: released, pressed or repeated.
    pub fn change(&mut self, key: u32, state: u32) -> bool {
        let place = self.0.iter().position(|&k| k == key);
        match (state, place) {
            (0, Some(place)) => _ = self.0.remove(place),
            (0, None) | (1, Some(_)) => return false,
            (_, Some(_)) => {}
            // Also when it's repeated: an input method may have kept the press for itself.
            (_, None) => self.0.push(key),
        }
        true
    }

    pub fn down(&self) -> &[u32] { &self.0 }
}

/// How often a program should repeat a key in a second. From version 10 on, the compositor does it.
pub fn key_rate(rate: i32, version: u32) -> i32 { if version >= 10 { 0 } else { rate } }

/// Somebody scrolls.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Turn {
    pub distance: f64,
    /// Of a wheel, 120 for a click. 0 for everything else.
    pub units: i32,
    /// For programs that only know whole clicks: how many there are by now, and the distance since the last one.
    pub clicks: i32,
    pub click_distance: i32,
    /// `PointerAxisSource`
    pub source: u32,
}

/// What a program hears about that, in this order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Events {
    /// As the protocol numbers it, or -1.
    pub source: i32,
    pub direction: bool,
    pub units: bool,
    /// 0 if it doesn't hear about clicks.
    pub clicks: i32,
    pub moved: bool,
    pub distance: f64,
    pub stopped: bool,
}

/// `version` is that of the program's pointer.
pub fn events(turn: &Turn, version: u32) -> Events {
    let mut events = Events { source: -1, ..Events::default() };
    let wheel = turn.units != 0;
    if version < 8 && wheel && turn.clicks == 0 {
        return events; // it hears about it once there is a whole click
    }
    if turn.source != 0 && version >= 5 {
        events.source = turn.source as i32 - 1;
    }
    if turn.distance == 0.0 {
        events.stopped = version >= 5;
        return events;
    }
    events.direction = version >= 9;
    events.moved = true;
    events.distance = turn.distance;
    if wheel && version >= 8 {
        events.units = true;
    } else if wheel {
        events.clicks = if version >= 5 { turn.clicks } else { 0 };
        events.distance = turn.click_distance.into();
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons() {
        let mut buttons = Buttons::default();
        assert_eq!(buttons.change(0x110, 5, true, None), Step::Send);
        assert_eq!(buttons.change(0x111, 6, true, None), Step::Send);
        assert!(buttons.holds(5) && !buttons.holds(7) && buttons.any_pressed());
        assert_eq!(buttons.change(0x110, 7, false, None), Step::SendAndLook);
        assert!(!buttons.pressed(0x110) && buttons.pressed(0x111));
        // The number of a release holds nothing.
        assert!(!buttons.holds(5) && !buttons.holds(7));
        assert_eq!([0x110, 0x111, 0x112].map(|code| buttons.serial(code)), [7, 6, 0]);
    }

    #[test]
    fn dragging() {
        let mut buttons = Buttons::default();
        buttons.change(0x110, 5, true, None);
        assert_eq!(buttons.change(0x111, 6, true, Some(5)), Step::Ignore);
        assert_eq!(buttons.change(0x111, 7, false, Some(5)), Step::Ignore);
        assert_eq!(buttons.change(0x110, 8, false, Some(5)), Step::Drop);
        assert!(!buttons.any_pressed());
    }

    #[test]
    fn numbers_of_buttons() {
        assert_eq!([1, 2, 4, 8, 0x8000].map(code), [0x110, 0x111, 0x112, 0x116, 0x11f]);
        assert_eq!([0, 3, 0x10000, 0x8000_0000].map(code), [0; 4]);
    }

    #[test]
    fn keys() {
        let mut keys = Keys::default();
        keys.begin(&[30, 31, 30]);
        assert!(!keys.change(31, 1) && keys.change(32, 1) && keys.change(32, 2) && keys.change(33, 2));
        assert_eq!(keys.down(), [30, 31, 30, 32, 33]);
        // One of the two that it was told of
        assert!(keys.change(30, 0));
        assert_eq!(keys.down(), [31, 30, 32, 33]);
        assert!(keys.change(30, 0) && !keys.change(30, 0));
        keys.begin(&[]);
        assert!(keys.down().is_empty() && !keys.change(31, 0));
        assert_eq!([1, 9, 10, 11].map(|version| key_rate(25, version)), [25, 25, 0, 0]);
    }

    #[test]
    fn scrolling() {
        let wheel = Turn { distance: 5.0, units: 40, clicks: 0, click_distance: 0, source: 1 };
        let silent = Events { source: -1, ..Events::default() };
        assert_eq!(events(&wheel, 7), silent);
        let all = Events { source: 0, direction: true, units: true, moved: true, distance: 5.0, ..Events::default() };
        assert_eq!(events(&wheel, 9), all);
        let click = Turn { clicks: 1, click_distance: 15, ..wheel };
        assert_eq!(events(&click, 5), Events { source: 0, clicks: 1, moved: true, distance: 15.0, ..Events::default() });
        assert_eq!(events(&click, 4), Events { source: -1, moved: true, distance: 15.0, ..Events::default() });
        // Fingers that leave the touchpad
        let end = Turn { distance: 0.0, units: 0, clicks: 0, click_distance: 0, source: 2 };
        assert_eq!(events(&end, 5), Events { source: 1, stopped: true, ..Events::default() });
        assert_eq!(events(&end, 4), silent);
    }
}
