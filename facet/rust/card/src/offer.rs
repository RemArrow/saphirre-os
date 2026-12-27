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
    pub fn has(&self, value: u64) -> bool { if self.bits { value & !self.names == 0 } else { value < 64 && self.names >> value & 1 == 1 } }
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
