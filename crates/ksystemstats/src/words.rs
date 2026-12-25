// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The names of the sensors in the user's language, from the files of KDE's service.
use saphirre_kde::text::Texts;
use std::sync::LazyLock;

/// What KDE says to its translators about names.
pub const TITLE: &str = "@title";
/// And about descriptions.
pub const INFO: &str = "@info";

static PLUGINS: LazyLock<Texts> = LazyLock::new(|| Texts::load("ksystemstats_plugins"));
static HARDWARE: LazyLock<Texts> = LazyLock::new(|| Texts::load("ksysguard_systemstats"));
static CARDS: LazyLock<Texts> = LazyLock::new(|| Texts::load("processcore"));

pub fn say(context: &str, text: &str) -> String { PLUGINS.get(context, text) }

pub fn title(text: &str) -> String { say(TITLE, text) }

pub fn info(text: &str) -> String { say(INFO, text) }

/// With something to fill in.
pub fn fill(context: &str, text: &str, value: impl ToString) -> String { say(context, text).replace("%1", &value.to_string()) }

pub fn hardware(text: &str, value: &str) -> String { HARDWARE.get("@title %1 is a number", text).replace("%1", value) }

pub fn card(context: &str, text: &str, value: &str) -> String { CARDS.get(context, text).replace("%1", value) }
