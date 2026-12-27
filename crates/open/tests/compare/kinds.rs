// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kmimetypefinder` with names and contents of many kinds, right ones and wrong ones.
use super::{Case, Seen, What, compare};
use anyhow::Result;
use saphirre_kde::testing::Random;
use std::sync::OnceLock;

/// All endings that the system knows
fn endings() -> &'static [String] {
    static ALL: OnceLock<Vec<String>> = OnceLock::new();
    ALL.get_or_init(|| {
        let text = std::fs::read_to_string("/usr/share/mime/globs2").expect("the list of kinds");
        text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split(':').nth(2)).map(|p| p.replace('*', "x").replace("[0-9]", "1")).collect()
    })
}

const CONTENTS: [&[u8]; 24] = [
    b"", b"text\n", b"\0\x01\x02\xff", b"#!/bin/sh\necho\n", b"#!/usr/bin/python3\n", b"#!/usr/bin/env python3\n", b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x02\0", b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x03\0", b"%PDF-1.4\n", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", b"\xff\xd8\xff\xe0",
    b"GIF89a", b"PK\x03\x04\x14\0", b"\x1f\x8b\x08\0", b"<?xml version=\"1.0\"?>\n<svg></svg>", b"<html><body>", b"<!DOCTYPE html>", b"[Desktop Entry]\nType=Link\n", b"MZ\x90\0", b"\xef\xbb\xbftext", b"BZh9", b"{\"a\": 1}", b"OggS\0\x02", b"RIFF\0\0\0\0WEBPVP8 ",
];

fn make(r: &mut Random, _: &str) -> (&'static str, Case) {
    let ending = r.one(endings());
    let name = match r.below(9) {
        0 => ending.to_uppercase(),
        1 => format!("{ending}{}", r.one(endings())),
        2 => r.one(&["noend", "a b.txt", "\u{dc}.TXT", ".hidden", "x.tar.gz", "Makefile", "core", "x.", "x~", "README", "x.C", "x.c"]).into(),
        _ => ending,
    }.replace('/', "");
    let mut content = r.one(&CONTENTS).to_vec();
    if r.below(4) == 0 {
        content.extend(r.one(&CONTENTS));
    }
    if r.below(8) == 0 {
        content.extend(vec![b'x'; 20000]);
        content.push(0);
    }
    let file = (format!("home/{name}").into(), What::File(content.clone()), r.one(&[0, 0, 0o755, 0o000]));
    let mut case = Case { is_somebody: r.below(2) == 0, ..Case::default() };
    if r.below(6) > 0 {
        case.files.push(file);
    }
    if r.below(3) == 0 {
        case.arguments.push(r.one(&["-c", "-f", "--content", "--filename-only", "-cf"]).into());
    }
    case.arguments.push("--".into());
    case.arguments.push(match r.below(12) {
        0 => {
            case.input = content;
            "-".into()
        }
        1 => r.one(&[".", "..", "/", "/dev/null", "/dev/tty", "/dev/stdin", "", "gone/", "/proc/self/maps", "/usr/bin/true", "/usr/lib/libc.so.6"]).into(),
        2 => format!("{name}/").into(),
        _ => name.into(),
    });
    ("kmimetypefinder", case)
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_kinds() -> Result<()> { compare(700, 100, make, |_, _: &mut [Seen; 2]| {}) }
