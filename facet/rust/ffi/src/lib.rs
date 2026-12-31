//! The border between C++ and Rust: C functions, declared for C++ in `include/facet`.
//!
//! It only translates. Everything that decides something lives in the other crates, which have no unsafe code.
#![deny(unsafe_op_in_unsafe_fn)]
mod constraint;
mod context;
mod dmabuf;
mod layer;
mod outputs;
mod picture;
mod wheel;
mod target;
mod click;
mod clipboard;
mod aim;
mod field;
mod filter;
mod method;
mod animate;
mod aside;
mod screen;
mod shot;
mod scripting;
mod next;
mod night;
mod slide;
mod slideback;
mod pointer;
mod fold;
mod gamepad;
mod area;
mod bridge;
mod buffer;
mod cast;
mod choice;
mod backlight;
mod color;
mod commands;
mod commit;
mod copy;
mod crtcs;
mod cursor;
mod decoration;
mod decorationpage;
mod cursornames;
mod desk;
mod desktopspage;
mod devices;
mod displays;
mod displaystore;
mod drag;
mod dragaction;
mod dwell;
mod marks;
mod notice;
mod sight;
mod edges;
mod edgespage;
mod edid;
mod edgeuse;
mod effects;
mod effectview;
mod effectspage;
mod front;
mod gestures;
mod gpu;
mod import;
mod keys;
mod locker;
mod look;
mod lamp;
mod light;
mod limits;
mod maximize;
mod modes;
mod modeset;
mod motion;
mod output;
mod placement;
mod planes;
mod pipeline;
mod plan;
mod policy;
mod profile;
mod quads;
mod queue;
mod rebinds;
mod region;
mod restack;
mod remote;
mod render;
mod room;
mod rulepage;
mod rules;
mod savedtiles;
mod scene;
mod search;
mod seat;
mod session;
mod shader;
mod shell;
mod shm;
mod shortcut;
mod stack;
mod start;
mod switcher;
mod text;
mod texture;
mod tiles;
mod timing;
mod toplevel;
mod toward;
mod transform;
mod vertices;
mod wobble;
mod words;
mod xdg;
mod x11;
mod zoom;

use std::{mem::MaybeUninit, slice};

/// Where C++ wants an answer. It need not have put anything there, and most values can't be just anything, so nobody may
/// look at it as a value before one is written.
type Out<T> = MaybeUninit<T>;

/// # Safety
/// `data` must point to `len` values that nobody changes for as long as the slice is in use, or `len` must be 0.
unsafe fn slice<'a, T>(data: *const T, len: usize) -> &'a [T] {
    if len == 0 { &[] } else { unsafe { slice::from_raw_parts(data, len) } }
}

/// # Safety
/// As for [`slice`], and nobody else may look at the values either.
unsafe fn slice_mut<'a, T>(data: *mut T, len: usize) -> &'a mut [T] {
    if len == 0 { &mut [] } else { unsafe { slice::from_raw_parts_mut(data, len) } }
}

/// # Safety
/// `data` must have room for `len` values that nobody else looks at. There need not be any yet.
unsafe fn room<'a, T>(data: *mut T, len: usize) -> &'a mut [Out<T>] { unsafe { slice_mut(data.cast(), len) } }
