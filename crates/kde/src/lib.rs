// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What KDE's background services have in common. The formats are KDE's, so that its programs work with ours.
pub mod ask;
pub mod base64;
pub mod bus;
pub mod clock;
pub mod colors;
pub mod config;
pub mod daylight;
pub mod disks;
#[cfg(feature = "gate")]
pub mod gate;
#[cfg(feature = "idle")]
pub mod idle;
pub mod keys;
pub mod menu;
pub mod login;
pub mod look;
pub mod mime;
pub mod mounts;
pub mod notify;
pub mod openers;
pub mod options;
pub mod plain;
pub mod plural;
pub mod progress;
pub mod qt;
pub mod say;
pub mod service;
pub mod sizes;
pub mod sound;
pub mod text;
#[cfg(feature = "testing")]
pub mod testing;
pub mod wallet;
pub mod watch;
