// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A few things to do one after the other.

/// The longest list there is.
pub const MOST: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Steps<T> {
    pub count: u32,
    pub all: [T; MOST],
}

impl<T: Copy + Default> Default for Steps<T> {
    fn default() -> Self {
        Steps { count: 0, all: [T::default(); MOST] }
    }
}

impl<T: Copy + Default> Steps<T> {
    pub fn push(&mut self, step: T) {
        if let Some(place) = self.all.get_mut(self.count as usize) {
            *place = step;
            self.count += 1;
        }
    }

    pub fn as_slice(&self) -> &[T] {
        &self.all[..self.count as usize]
    }
}

impl<T: Copy + Default, const N: usize> From<[T; N]> for Steps<T> {
    fn from(from: [T; N]) -> Self {
        let mut steps = Steps::default();
        from.into_iter().for_each(|step| steps.push(step));
        steps
    }
}
