// SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
// SPDX-FileCopyrightText: 2020, 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2021, 2022 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rules for the files of an X server: the lock that says whose display a number is, the folder of the sockets, and the
//! authority file with the secret that lets programs in. Copied word for word from `facet/rust/bridge/src/files.rs`, which
//! the compositor uses for the same files. Change both.

/// What stands in a lock file: the number of the process in ten places, and a new line.
pub fn lock_text(process: i64) -> [u8; 11] {
    let text = format!("{process:>10}\n");
    let mut bytes = [0; 11];
    // A longer number is cut off, new line and all
    let length = text.len().min(bytes.len());
    bytes[..length].copy_from_slice(&text.as_bytes()[..length]);
    bytes
}

/// What is wrong with the directory of the sockets, which everybody shares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Directory {
    #[default]
    Fine,
    NoDirectory,
    /// Its owner is neither the system nor us, and could put sockets of their own there.
    Foreign,
    /// Everybody can delete the sockets of everybody.
    NotSticky,
}

pub fn directory(mode: u32, owner: u32, us: u32) -> Directory {
    if mode & 0o170000 != 0o040000 {
        Directory::NoDirectory
    } else if owner != 0 && owner != us {
        Directory::Foreign
    } else if mode & 0o1000 == 0 {
        Directory::NotSticky
    } else {
        Directory::Fine
    }
}

/// The name of the kind of secret.
const COOKIE: &[u8] = b"MIT-MAGIC-COOKIE-1";

/// The entries of the authority file for these displays, all with the same secret: one for programs on this computer, which
/// has the name `host`, and one for everybody, should the name change.
pub fn authority(displays: &[i32], host: &[u8], secret: &[u8; 16]) -> Vec<u8> {
    const LOCAL: u16 = 256;
    const WILD: u16 = 65535;
    let mut bytes = Vec::with_capacity(displays.len() * (2 * 60 + host.len()));
    for display in displays {
        let number = display.to_string();
        for (family, address) in [(LOCAL, host), (WILD, &[][..])] {
            bytes.extend(family.to_be_bytes());
            for part in [address, number.as_bytes(), COOKIE, secret] {
                bytes.extend((part.len() as u16).to_be_bytes());
                bytes.extend(part);
            }
        }
    }
    bytes
}
