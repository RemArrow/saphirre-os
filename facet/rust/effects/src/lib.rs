// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What makes effects move. A port of parts of KWin's `wobblywindows.cpp`.
#![forbid(unsafe_code)]
mod wobble;
pub use wobble::{Settings, Sheet};
