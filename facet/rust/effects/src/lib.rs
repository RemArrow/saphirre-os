// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What makes effects move.
#![forbid(unsafe_code)]
pub mod animate;
pub mod aside;
pub mod screen;
pub mod night;
pub mod slideback;
pub mod pointer;
pub mod scripted;
pub mod fold;
pub mod expo;
pub mod lamp;
pub mod marks;
pub mod notice;
pub mod overview;
pub mod shake;
pub mod sight;
pub mod slide;
pub mod spring;
#[cfg(test)]
mod tests;
pub mod time;
pub mod toggle;
pub mod view;
mod wobble;
pub mod zoom;
pub use wobble::{Settings, Sheet};
