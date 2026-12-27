// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the compositor decides about a graphics card and the screens on it.
//!
//! A graphics card has connectors with screens on them, and a few CRTCs, as the kernel calls what sends a picture to a
//! screen. A CRTC puts its picture together from planes: a primary one, maybe one for the mouse pointer, and overlays.
//! Nothing here talks to the kernel. It says what to ask for, and in which order.
#![forbid(unsafe_code)]
pub mod crtcs;
pub mod modes;
pub mod modeset;
pub mod offer;
pub mod pace;
pub mod picture;
pub mod planes;
pub mod queue;
pub mod screen;
