// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Requests to change state, geometry and stacking order.

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changes {
    pub fullscreen: i8,
    pub vertical: i8,
    pub horizontal: i8,
    pub above: i8,
    pub below: i8,
    pub taskbar: i8,
    pub pager: i8,
    pub switcher: i8,
    pub attention: i8,
    pub modal: i8,
}

/// Only these bits are writable. A negative answer leaves a setting alone, including a single axis.
pub fn changes(state: u32, mask: u32) -> Changes {
    let bit = |index: u32| {
        let flag = 1u32 << index;
        if mask & flag == 0 { -1 } else { i8::from(state & flag != 0) }
    };
    Changes {
        fullscreen: bit(9), vertical: bit(2), horizontal: bit(3), above: bit(6), below: bit(10),
        taskbar: bit(5), pager: bit(7), switcher: bit(12), attention: bit(11), modal: bit(0),
    }
}

pub fn maximize(state: u32) -> i32 { ((state >> 2) & 3) as i32 }

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Configure {
    pub notify: bool,
    pub border: bool,
    pub geometry: bool,
    pub stack: bool,
}

pub fn configure(mask: u32, interactive: bool, fullscreen: bool, splash: bool) -> Configure {
    if interactive || fullscreen || splash {
        return Configure { notify: !interactive, ..Configure::default() };
    }
    Configure { notify: true, border: mask & 16 != 0, geometry: mask & 15 != 0, stack: mask & 64 != 0 }
}

/// Before the window is managed, pass just the geometry and border in the order of the mask.
pub fn unmanaged(mask: u32, values: &mut [u32; 5]) -> u32 {
    let mut used = 0;
    for (index, value) in (*values).into_iter().enumerate() {
        if mask & (1 << index) != 0 {
            values[used] = value;
            used += 1;
        }
    }
    mask & 31
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stack { Ignore, Above, Below, Raise, Lower, Toggle }

pub fn stack(detail: i32, sibling: bool, intersects: bool, window: isize, other: isize) -> Stack {
    use Stack::*;
    match detail {
        0 => if sibling { Above } else { Raise },
        1 => if sibling { Below } else { Lower },
        2 if sibling && intersects => Raise,
        3 if sibling && intersects => Lower,
        4 if !sibling => Toggle,
        4 if window >= 0 && (other < 0 || window <= other) => Above,
        4 if other >= 0 => Below,
        _ => Ignore,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sync {
    pub high: i32,
    pub low: u32,
    pub enabled: bool,
    pub pending: bool,
    pub acked: bool,
    pub resizing: bool,
}

impl Sync {
    /// Never send another request before an answer. Zero means there is no new timer.
    pub fn send(&mut self, interactive: bool) -> i32 {
        if !self.enabled || self.pending { return 0; }
        self.low = self.low.wrapping_add(1);
        if self.low == 0 { self.high = self.high.wrapping_add(1); }
        self.pending = true;
        self.resizing = interactive;
        10_000
    }

    /// After a timeout the request stays pending. A late answer just turns synchronization back on.
    pub fn acknowledge(&mut self) -> bool {
        self.pending = false;
        if !self.enabled {
            self.enabled = true;
            return false;
        }
        self.acked = true;
        true
    }

    pub fn waiting(&self) -> bool { self.enabled && (self.pending || self.acked) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignore_hidden_and_sticky() {
        let change = changes(u32::MAX, 2 | 256 | 4);
        assert_eq!(change, changes(4, 4));
        assert_eq!((change.vertical, change.horizontal), (1, -1));
    }

    #[test]
    fn geometry() {
        let mut values = [1, 2, 3, 4, 5];
        assert_eq!(unmanaged(0x76, &mut values), 22);
        assert_eq!(&values[..3], &[2, 3, 5]);
        assert!(!configure(127, true, true, false).notify);
        assert!(!configure(127, false, true, false).geometry);
        assert_eq!(stack(4, true, false, 1, 1), Stack::Above);
        assert_eq!(stack(4, true, false, -1, -1), Stack::Ignore);
    }

    #[test]
    fn late_answer_and_carry() {
        let mut sync = Sync { enabled: true, high: i32::MAX, low: u32::MAX, ..Sync::default() };
        assert_eq!(sync.send(true), 10_000);
        assert_eq!((sync.high, sync.low), (i32::MIN, 0));
        assert_eq!(sync.send(false), 0);
        assert!(sync.waiting());
        sync.enabled = false;
        assert!(!sync.waiting());
        assert!(!sync.acknowledge());
        assert!(sync.enabled && !sync.acked);
        assert_eq!(sync.send(false), 10_000);
        assert!(sync.acknowledge() && sync.waiting());
    }
}
