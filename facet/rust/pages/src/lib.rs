// SPDX-FileCopyrightText: 2020 Ismael Asensio <isma.af@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window manager's pages in System Settings decide. They are plugins of their own, and what they show and draw stays
//! with Qt. Texts are KDE's, in English: the pages look up the translations.
#![forbid(unsafe_code)]
pub mod decoration;
pub mod desktops;
pub mod edges;
pub mod effects;
pub mod rules;

use std::ffi::CStr;

/// A text that somebody reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Words {
    /// What helps to translate it
    pub context: Option<&'static CStr>,
    pub text: &'static CStr,
    /// It has KDE's tags in it.
    pub rich: bool,
}

pub const fn plain(text: &'static CStr) -> Words { Words { context: None, text, rich: false } }

/// How a choice goes together with others. The numbers are those of `OptionsModel::OptionType`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Together,
    /// Only alone. The page itself makes those.
    Alone,
    /// Stands for all the others.
    All,
}

/// One thing to choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: i32,
    pub name: Words,
    pub icon: Option<&'static CStr>,
    pub tip: Option<&'static CStr>,
    pub how: How,
}

impl Choice {
    const fn new(value: i32, name: &'static CStr) -> Choice { Choice { value, name: plain(name), icon: None, tip: None, how: How::Together } }
    const fn icon(self, icon: &'static CStr) -> Choice { Choice { icon: Some(icon), ..self } }
    const fn tip(self, tip: &'static CStr) -> Choice { Choice { tip: Some(tip), ..self } }
}
