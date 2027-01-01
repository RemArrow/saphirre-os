// SPDX-FileCopyrightText: 2023 Fushan Wen <qydwhotmail@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Colors for people who see some of them less, or none.

/// Any number stands for red if no other one is meant, because that is the most common.
const GREEN: u32 = 1;
const BLUE: u32 = 2;
const NONE: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    /// Which color somebody sees less
    kind: u32,
    /// How much is done about it, up to 1
    strength: f32,
}

impl Sight {
    /// Everything is done if the settings don't say a number.
    pub fn new(kind: u32, strength: f32) -> Sight { Sight { kind, strength: if strength.is_nan() { 1.0 } else { strength.clamp(0.0, 1.0) } } }

    pub fn is_same(self, other: Sight) -> bool {
        let (a, b) = (self.strength, other.strength);
        self.kind == other.kind && (a - b).abs() * 100000.0 <= a.abs().min(b.abs())
    }

    /// What somebody sees of each color, in rows. Without any colors there is nothing to mix.
    pub fn matrix(self) -> Option<[f32; 9]> {
        match self.kind {
            GREEN => Some([1.0, 0.0, 0.0, 0.494207, 0.0, 1.24827, 0.0, 0.0, 1.0]),
            BLUE => Some([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, -0.395913, 0.801109, 0.0]),
            NONE => None,
            _ => Some([0.0, 2.02344, -2.52581, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
        }
    }

    pub fn saturation(self, saturation: f64) -> f64 { if self.kind == NONE { f64::from(1.0 - self.strength) } else { saturation } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_that_somebody_sees_less() {
        assert_eq!([0, 7, u32::MAX].map(|kind| Sight::new(kind, 1.0).matrix().unwrap()[1]), [2.02344; 3]);
        assert_eq!((Sight::new(1, 1.0).matrix().unwrap()[5], Sight::new(2, 1.0).matrix().unwrap()[7]), (1.24827, 0.801109));
        assert!(Sight::new(3, 1.0).matrix().is_none());
        assert_eq!([(3, 0.25), (3, 9.0), (3, -1.0), (0, 0.25)].map(|(kind, strength)| Sight::new(kind, strength).saturation(0.5)), [0.75, 0.0, 1.0, 0.5]);
    }

    #[test]
    fn a_change_that_nobody_sees_is_none() {
        let sight = Sight::new(0, 0.5);
        assert!(sight.is_same(Sight::new(0, 0.500001)) && !sight.is_same(Sight::new(0, 0.5001)) && !sight.is_same(Sight::new(1, 0.5)));
        assert!(Sight::new(0, -3.0).is_same(Sight::new(0, 0.0)) && Sight::new(0, f32::NAN).is_same(Sight::new(0, 1.0)));
        assert_eq!(Sight::new(3, f32::NAN).saturation(0.5), 0.0);
    }
}
