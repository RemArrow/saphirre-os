// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Recordings of a window, a screen or a part of the desktop, which go to other programs through PipeWire.
//!
//! Both sides first agree on what a frame is: the recording offers formats and sizes, the other program chooses. Then the
//! frames come in buffers, either in the memory of the graphics card or in that of the computer. Nothing here talks to
//! PipeWire or draws. It says what to offer, and what goes into a frame.
#![forbid(unsafe_code)]

pub mod area;
pub mod format;
pub mod frame;
pub mod shot;
pub mod stream;

pub use stream::Stream;
