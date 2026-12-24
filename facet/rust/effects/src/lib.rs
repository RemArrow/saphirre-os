// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What makes effects move.
#![forbid(unsafe_code)]
pub mod expo;
mod wobble;
pub use wobble::{Settings, Sheet};
