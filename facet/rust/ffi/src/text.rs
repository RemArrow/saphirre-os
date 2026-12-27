// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

/// A text of Qt's.
#[repr(C)]
pub struct Utf16 {
    data: *const u16,
    len: usize,
}

impl Utf16 {
    /// # Safety
    /// The text must still be there, for as long as what comes back is used.
    pub unsafe fn letters<'a>(&self) -> &'a [u16] { unsafe { crate::slice(self.data, self.len) } }
}
