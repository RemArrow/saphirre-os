// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which file systems are where in the folder tree.
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

const FILE: &str = "/proc/self/mountinfo";

#[derive(Clone, Debug, PartialEq)]
pub struct Mount {
    /// The number of the device, like `8:1`
    pub number: String,
    /// What of the file system is there: `/` for all of it
    pub part: String,
    pub place: PathBuf,
    /// The kind of file system
    pub kind: String,
    /// A file below `/dev`, a computer in the network, or anything
    pub device: String,
}

/// Everything that this program can see, the last ones on top of the others
pub fn read() -> Vec<Mount> { parse(&fs::read(FILE).unwrap_or_default()) }

pub fn parse(text: &[u8]) -> Vec<Mount> {
    let string = |bytes: &[u8]| String::from_utf8_lossy(&unescape(bytes)).into_owned();
    let one = |line: &[u8]| {
        let mut parts = line.split(|b| *b == b' ').skip(2);
        let (number, part, place) = (parts.next()?, parts.next()?, parts.next()?);
        let mut after = parts.skip_while(|p| *p != b"-").skip(1);
        Some(Mount { number: string(number), part: string(part), place: OsString::from_vec(unescape(place)).into(), kind: string(after.next()?), device: string(after.next()?) })
    };
    text.split(|b| *b == b'\n').filter_map(one).collect()
}

/// Spaces and a few others are written as three octal digits.
fn unescape(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = text;
    while let [first, after @ ..] = rest {
        let code = after.get(..3).filter(|_| *first == b'\\').and_then(|c| u8::from_str_radix(str::from_utf8(c).ok()?, 8).ok());
        out.push(code.unwrap_or(*first));
        rest = if code.is_some() { &after[3..] } else { after };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let all = parse(b"30 1 0:27 /@home /home rw,noatime shared:15 master:2 - btrfs /dev/nvme0n1p2 rw\n36 30 0:50 / /home/sam/My\\040Disk\\134 rw - nfs4 server:/work rw\nbroken\n");
        let mount = |number: &str, part: &str, place: &str, kind: &str, device: &str| Mount { number: number.into(), part: part.into(), place: place.into(), kind: kind.into(), device: device.into() };
        assert_eq!(all, [mount("0:27", "/@home", "/home", "btrfs", "/dev/nvme0n1p2"), mount("0:50", "/", "/home/sam/My Disk\\", "nfs4", "server:/work")]);
        assert_eq!(unescape(br"\1234\04"), br"S4\04");
    }
}
