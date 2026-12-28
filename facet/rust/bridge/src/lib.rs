// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stands between X programs and Wayland programs: who owns a selection and who may read it, the data on its way in both
//! directions, drag and drop with the XDND protocol, the keys X programs may hear, and when Xwayland starts again.
//!
//! Nothing here talks to an X server or a Wayland program. Every function gets what happened and answers with what to do.

#![forbid(unsafe_code)]

pub mod files;
pub mod hearing;
pub mod incoming;
pub mod names;
pub mod outgoing;
pub mod proxy;
pub mod selection;
pub mod steps;
pub mod visit;
