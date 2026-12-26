// SPDX-FileCopyrightText: 2015 Pier Luigi Fiorini <pierluigi.fiorini@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! The terminals of the kernel, which one reaches with Ctrl+Alt+F1 and so on. Each session has one of them.
use anyhow::{Context, Result, bail};
use libc::{c_int, c_ulong};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::thread;
use std::time::{Duration, Instant};

/// Whichever is on the screen now
const ACTIVE: &str = "/dev/tty0";

const FIND_UNUSED: c_ulong = 0x5600;
const GET_MODE: c_ulong = 0x5601;
const GET_STATE: c_ulong = 0x5603;
const ACTIVATE: c_ulong = 0x5606;
const SET_PICTURE: c_ulong = 0x4b3a;
const GET_PICTURE: c_ulong = 0x4b3b;
const TEXT: c_int = 0;
const PICTURE: c_int = 1;

/// Programs have to agree when somebody leaves their terminal. That normally takes a moment.
const PATIENCE: Duration = Duration::from_secs(5);

/// `struct vt_mode`. If `mode` is 0, the kernel changes to another terminal without asking anybody.
#[repr(C)]
#[derive(Default)]
struct Mode {
    mode: u8,
    waits: u8,
    signals: [i16; 3],
}

/// `struct vt_stat`
#[repr(C)]
#[derive(Default)]
struct State {
    active: u16,
    signal: u16,
    in_use: u16,
}

/// Safety: `value` has to be what the kernel expects for `request`.
unsafe fn request<T>(file: &File, request: c_ulong, value: T) -> io::Result<()> {
    if unsafe { libc::ioctl(file.as_raw_fd(), request, value) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

pub fn path(number: u32) -> String { format!("/dev/tty{number}") }

fn open(path: &str) -> io::Result<File> { OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOCTTY).open(path) }

/// As long as we have it open, nobody else gets it as an unused one.
pub struct Terminal {
    pub number: u32,
    pub file: File,
}

impl Terminal {
    pub fn open(number: u32) -> Result<Self> { Ok(Self { number, file: open(&path(number)).with_context(|| path(number))? }) }

    pub fn unused() -> Result<Self> {
        let mut number: c_int = 0;
        unsafe { request(&open(ACTIVE).context(ACTIVE)?, FIND_UNUSED, &mut number) }?;
        Self::open(number.try_into().context("no terminal is free")?)
    }

    /// For somebody who can't log in here. Text needs a terminal without pictures.
    pub fn say(&mut self, text: &str) -> io::Result<()> {
        unsafe { request(&self.file, SET_PICTURE, TEXT) }?;
        write!(self.file, "\x1b[H\x1b[2J{}\r\n", text.replace('\n', "\r\n"))
    }
}

pub fn active() -> Result<u32> {
    let mut state = State::default();
    unsafe { request(&open(ACTIVE).context(ACTIVE)?, GET_STATE, &mut state) }?;
    Ok(state.active.into())
}

/// Brings a terminal to the screen, without its text.
pub fn show(terminal: &Terminal) -> Result<()> {
    let _ = (&terminal.file).write_all(b"\x1b[H\x1b[2J");
    // Otherwise there is a text cursor until the first picture.
    unsafe { request(&terminal.file, SET_PICTURE, PICTURE) }.unwrap_or_else(|e| eprintln!("saphirre-login: terminal {} shows text: {e}", terminal.number));
    let now = active()?;
    if now == terminal.number {
        return Ok(());
    }
    // The kernel never leaves a terminal with pictures if no program looks after it. That's what a crash leaves behind.
    let (mut mode, mut picture, old) = (Mode::default(), TEXT, open(&path(now))?);
    unsafe {
        request(&old, GET_MODE, &mut mode)?;
        request(&old, GET_PICTURE, &mut picture)?;
        if mode.mode == 0 && picture == PICTURE {
            request(&old, SET_PICTURE, TEXT)?;
        }
        request(&terminal.file, ACTIVATE, terminal.number as c_int)?;
    }
    let start = Instant::now();
    while active()? != terminal.number {
        if start.elapsed() > PATIENCE {
            bail!("terminal {now} doesn't make room for {}", terminal.number);
        }
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}
