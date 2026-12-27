// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the requests of Wayland programs come to: surfaces and what they show, windows and popups, and who gets input.
#![forbid(unsafe_code)]
pub mod commit;
pub mod drag;
pub mod seat;
pub mod xdg;
