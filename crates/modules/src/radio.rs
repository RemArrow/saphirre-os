// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The switches for the radios in this computer, of which this is only about Bluetooth. Some are real switches.
use async_io::Async;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};

const FILE: &str = "/dev/rfkill";
const BLUETOOTH: u8 = 2;
const GONE: u8 = 1;
const ALL: u8 = 3;

/// One message: number, kind, what happened, switched off by a program, switched off by hand
type Event = [u8; 8];

#[derive(Default)]
pub struct Radio {
    /// Not there without any radio, or without the right to look
    file: Option<Async<File>>,
    /// Which ones are off
    off: BTreeMap<u32, bool>,
}

impl Radio {
    pub fn open() -> Self {
        let file = File::open(FILE).and_then(Async::new).ok();
        let mut new = Self { file, off: BTreeMap::new() };
        // It begins with all that are there.
        while let Some(event) = new.file.as_ref().and_then(|f| read(f.get_ref()).ok()) {
            new.apply(event);
        }
        new
    }

    fn apply(&mut self, [a, b, c, d, kind, what, soft, hard]: Event) {
        if kind != BLUETOOTH {
            return;
        }
        let (number, off) = (u32::from_ne_bytes([a, b, c, d]), soft != 0 || hard != 0);
        match what {
            GONE => _ = self.off.remove(&number),
            ALL => self.off.values_mut().for_each(|o| *o = off),
            _ => _ = self.off.insert(number, off),
        }
    }

    pub fn is_off(&self) -> bool { self.off.values().any(|o| *o) }

    /// Waits until one of them changes.
    pub async fn next(&mut self) {
        let event = match &self.file {
            Some(file) => file.read_with(read).await.ok(),
            None => None,
        };
        match event {
            Some(event) => self.apply(event),
            None => std::future::pending().await,
        }
    }
}

fn read(mut file: &File) -> std::io::Result<Event> {
    let mut event = Event::default();
    file.read_exact(&mut event)?;
    Ok(event)
}

/// Takes a while with some of them.
pub async fn switch(off: bool) {
    let write = move || File::options().write(true).open(FILE)?.write_all(&[0, 0, 0, 0, BLUETOOTH, ALL, off.into(), 0]);
    if let Err(e) = blocking::unblock(write).await {
        eprintln!("can't switch Bluetooth {}: {e}", if off { "off" } else { "on" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches() {
        let mut radio = Radio::default();
        let mut after = |event| {
            radio.apply(event);
            radio.is_off()
        };
        assert!(!after([1, 0, 0, 0, 1, 0, 1, 1]), "Wi-Fi");
        assert!(!after([2, 0, 0, 0, BLUETOOTH, 0, 0, 0]));
        assert!(after([3, 0, 0, 0, BLUETOOTH, 0, 0, 1]));
        assert!(after([0, 0, 0, 0, BLUETOOTH, ALL, 1, 0]));
        assert!(after([3, 0, 0, 0, BLUETOOTH, GONE, 0, 0]));
        assert!(!after([2, 0, 0, 0, BLUETOOTH, 2, 0, 0]));
    }
}
