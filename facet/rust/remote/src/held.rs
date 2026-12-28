// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a device holds down. A program can vanish at any time, and then nobody else would let go of its keys.

/// Keys or buttons, in the order in which they were pressed.
#[derive(Debug, Default)]
pub struct Pressed(Vec<u32>);

impl Pressed {
    /// Whether this changes anything. A key that is down can't be pressed again, and one that is up can't be released.
    pub fn change(&mut self, code: u32, down: bool) -> bool {
        let at = self.0.iter().position(|&other| other == code);
        match (at, down) {
            (None, true) => self.0.push(code),
            (Some(at), false) => drop(self.0.remove(at)),
            _ => return false,
        }
        true
    }

    /// Lets go of the next one.
    pub fn let_go(&mut self) -> Option<u32> { (!self.0.is_empty()).then(|| self.0.remove(0)) }
}

#[derive(Debug, Default)]
pub struct Held {
    pub keys: Pressed,
    pub buttons: Pressed,
    touches: Vec<i32>,
}

impl Held {
    pub fn touch(&mut self, id: i32) { self.touches.push(id) }

    /// Returns whether it was there.
    pub fn lift(&mut self, id: i32) -> bool {
        let before = self.touches.len();
        self.touches.retain(|&other| other != id);
        self.touches.len() < before
    }

    /// Forgets all touches. Returns whether there were any.
    pub fn lift_all(&mut self) -> bool { !std::mem::take(&mut self.touches).is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_count() {
        let mut keys = Pressed::default();
        assert!(!keys.change(30, false));
        assert!(keys.change(30, true) && !keys.change(30, true));
        assert!(keys.change(31, true) && keys.change(32, true));
        assert!(keys.change(31, false) && !keys.change(31, false));
        assert_eq!([keys.let_go(), keys.let_go(), keys.let_go()], [Some(30), Some(32), None]);
        assert!(keys.change(30, true));
    }

    #[test]
    fn touches() {
        let mut held = Held::default();
        assert!(!held.lift_all());
        held.touch(1);
        held.touch(1);
        held.touch(2);
        assert!(held.lift(1) && !held.lift(1));
        assert!(held.lift_all() && !held.lift_all() && !held.lift(2));
        held.touch(1);
        assert!(held.lift(1) && !held.lift(5));
        assert!(!held.lift_all());
    }
}
