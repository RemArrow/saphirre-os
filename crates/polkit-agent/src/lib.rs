// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the agent and its window tell each other, one line of JSON each. The window is a program of its own, so that
//! nothing of Qt has to stay in memory while nobody needs a password.
use serde::{Deserialize, Serialize};

/// KDE's program, whose translations and settings for sounds we use.
pub const KDE: &str = "polkit-kde-authentication-agent-1";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Ask {
    pub message: String,
    pub action: String,
    /// What the action is, and who made it.
    pub description: String,
    pub vendor: String,
    pub vendor_url: String,
    /// Who could allow it, as shown to people.
    pub users: Vec<String>,
    pub current: usize,
    /// The window that wants it, if we know.
    pub parent: String,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub enum ToWindow {
    Ask(Ask),
    Question,
    Failed,
    Problem(String),
    Info(String),
    Parent(String),
    /// Lets the window come to the front.
    Token(String),
}

#[derive(Deserialize, PartialEq, Serialize)]
pub enum FromWindow {
    Password(String),
    User(usize),
    Cancel,
}

/// Nobody but root may look into this program's memory.
pub fn protect() {
    let _ = rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable);
}
