// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What drivers offer, and what to tell them.
//!
//! Connectors, CRTCs and planes have properties. Which ones is up to the driver, and so is which values they can have.

/// What the driver offers for one property.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Offer {
    pub there: bool,
    /// It can only be read.
    pub fixed: bool,
    /// Its values are sets of bits.
    pub bits: bool,
    /// The values with names that the driver knows, by our own numbers: one bit for each.
    pub names: u64,
    pub min: u64,
    pub max: u64,
}

impl Offer {
    pub fn has(&self, value: u64) -> bool { has(self.names, self.bits, value) }
}

fn has(names: u64, bits: bool, value: u64) -> bool { if bits { value & !names == 0 } else { value < 64 && names >> value & 1 == 1 } }

/// Some values have names, and the driver decides which number belongs to which. So do we: ours is the place in our list, or a bit
/// at that place if a value is a set of bits.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Names {
    /// The driver's numbers, by our own. For bits, which one it is.
    values: [u64; Self::MOST],
    /// Which of ours the driver knows, one bit for each.
    known: u64,
    bits: bool,
}

impl Names {
    /// No property has that many names that we know.
    pub const MOST: usize = 8;

    pub fn new(bits: bool) -> Self { Self { bits, ..Self::default() } }

    pub fn learn(&mut self, ours: usize, driver: u64) {
        if ours < Self::MOST && (!self.bits || driver < 64) {
            self.values[ours] = driver;
            self.known |= 1 << ours;
        }
    }

    pub fn has(&self, ours: u64) -> bool { has(self.known, self.bits, ours) }

    /// All that the driver knows, as pairs of ours and its own
    fn pairs(&self) -> impl Iterator<Item = (u64, u64)> { self.values.iter().zip(0u64..).filter(|(_, ours)| self.known >> ours & 1 == 1).map(|(driver, ours)| (ours, *driver)) }

    /// 0 for what the driver doesn't know
    pub fn to_driver(&self, ours: u64) -> u64 {
        if self.bits {
            return self.pairs().filter(|pair| ours >> pair.0 & 1 == 1).fold(0, |all, pair| all | 1 << pair.1);
        }
        self.pairs().find(|pair| pair.0 == ours).map_or(0, |pair| pair.1)
    }

    /// None if we have no name for it
    pub fn from_driver(&self, driver: u64) -> Option<u64> {
        if self.bits {
            return Some(self.pairs().filter(|pair| driver >> pair.1 & 1 == 1).fold(0, |all, pair| all | 1 << pair.0));
        }
        self.pairs().find(|pair| pair.1 == driver).map(|pair| pair.0)
    }
}

/// Something to tell the driver.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub property: u32,
    /// The value is one of our own numbers, for which the driver has another one.
    pub named: bool,
    pub value: u64,
}

/// Why something can't work with this driver.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Refusal {
    #[default]
    None,
    Hdr,
    WideColor,
    Rotation,
    LimitedRgb,
    Yuv,
}

/// What to tell the driver, in this order. A refusal comes after the steps.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Plan {
    steps: [Step; 16],
    len: usize,
    refusal: Refusal,
}

impl Plan {
    /// None of the plans has more than 16 steps.
    fn push(&mut self, step: Step) {
        if let Some(place) = self.steps.get_mut(self.len) {
            *place = step;
            self.len += 1;
        }
    }

    pub fn say(&mut self, property: u32, value: u64) { self.push(Step { property, named: false, value }) }
    pub fn name(&mut self, property: u32, value: u64) { self.push(Step { property, named: true, value }) }

    pub fn refused(mut self, refusal: Refusal) -> Self {
        self.refusal = refusal;
        self
    }

    pub fn steps(&self) -> &[Step] { &self.steps[..self.len] }
    pub fn refusal(&self) -> Refusal { self.refusal }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_with_names() {
        let mut names = Names::new(false);
        [(0, 7), (2, 0), (3, u64::MAX), (Names::MOST, 5)].into_iter().for_each(|(ours, driver)| names.learn(ours, driver));
        assert_eq!([0, 1, 2, 3, 24, 64].map(|ours| names.has(ours)), [true, false, true, true, false, false]);
        assert_eq!([0, 1, 2, 3, u64::MAX].map(|ours| names.to_driver(ours)), [7, 0, 0, u64::MAX, 0]);
        assert_eq!([7, 0, u64::MAX, 5].map(|driver| names.from_driver(driver)), [Some(0), Some(2), Some(3), None]);
    }

    #[test]
    fn sets_of_bits() {
        let mut names = Names::new(true);
        [(0, 0), (1, 5), (2, 63), (3, 64)].into_iter().for_each(|(ours, driver)| names.learn(ours, driver));
        assert!(names.has(0) && names.has(0b111) && !names.has(0b1000) && !names.has(1 << 63));
        assert_eq!([0, 1, 0b110, 0b1000].map(|ours| names.to_driver(ours)), [0, 1, 1 << 63 | 1 << 5, 0]);
        assert_eq!([0, 1 << 63 | 1, 0b10].map(|driver| names.from_driver(driver)), [Some(0), Some(0b101), Some(0)]);
    }
}
