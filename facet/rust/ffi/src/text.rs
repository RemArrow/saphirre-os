// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

/// A text of Qt's.
#[repr(C)]
pub struct Utf16 {
    data: *const u16,
    len: usize,
}

impl Utf16 {
    pub const NONE: Utf16 = Utf16 { data: std::ptr::null(), len: 0 };

    pub fn is_there(&self) -> bool { !self.data.is_null() }

    /// # Safety
    /// The text must still be there, for as long as what comes back is used.
    pub unsafe fn letters<'a>(&self) -> &'a [u16] { unsafe { crate::slice(self.data, self.len) } }
}

/// For Qt to read. The letters must still be there then.
impl From<&[u16]> for Utf16 {
    fn from(letters: &[u16]) -> Utf16 { Utf16 { data: letters.as_ptr(), len: letters.len() } }
}
