// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window shows. The two kinds of it have the same parts.
use serde::Serialize;

#[derive(Serialize)]
pub struct Paragraph {
    pub text: String,
    pub is_strong: bool,
}

#[derive(Serialize)]
pub struct Button {
    /// With & in front of the letter that is its key
    pub text: String,
    pub icon: String,
    /// Nothing happens then. It has the keyboard, and the key for closing means it, too.
    pub is_usual: bool,
}

#[derive(Serialize)]
pub struct Ask {
    /// Whose window it is. Qt puts it behind the title.
    pub name: String,
    pub title: String,
    pub icon: String,
    /// The icon is a program's, and there is a problem with that.
    pub has_warning: bool,
    pub text: Vec<Paragraph>,
    /// A button that shows the facts. Nothing if there are none.
    pub details: String,
    pub facts: Vec<String>,
    /// A box to tick: never ask this again. Nothing if there is none.
    pub remember: String,
    pub buttons: [Button; 2],
    /// What we're doing after a click on the other button, if that takes a while
    pub busy: String,
}
