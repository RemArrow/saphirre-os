// SPDX-FileCopyrightText: 2002 Carsten Pfeiffer <pfeiffer@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! `kmimetypefinder`: says what kind of file something is.
use crate::open::{VERSION_OF_KDE, asks_for_authors};
use saphirre_kde::mime::Types;
use saphirre_kde::options::{AUTHOR, ENTRY, End, Given, HELP, HELP_ALL, LICENSE, Tool, VERSION, flag};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

pub const TOOL: Tool = Tool {
    name: "kmimetypefinder",
    domain: "kmimetypefinder",
    about: "Gives the MIME type for a given file",
    version: VERSION_OF_KDE,
    options: &[
        HELP,
        HELP_ALL,
        VERSION,
        AUTHOR,
        LICENSE,
        ENTRY,
        flag(&["c", "content"], "Use only the file content for determining the MIME type."),
        flag(&["f", "filename-only"], "Whether use the file name only for determining the MIME type. Not used if -c is specified."),
    ],
    words: &[["filename", "The filename to test. '-' to read from stdin.", "filename"]],
    ..Tool::NONE
};
const UNKNOWN: &str = "application/octet-stream";
/// As much as Qt looks at
const LOOK: u64 = 16384;

pub fn find(given: &Given) -> Option<End> {
    if asks_for_authors(given) {
        return None;
    }
    let Some(name) = given.words.first() else { return Some(End { code: 1, ..End::says("No filename specified") }) };
    let (types, file) = (Types::load(), Path::new(name));
    let is_file = fs::metadata(file).is_ok_and(|m| m.is_file());
    let by_name = given.has("filename-only") && !given.has("content");
    let kind = if name == "-" {
        let mut data = Vec::new();
        io::stdin().read_to_end(&mut data).ok()?;
        types.of_content(&data).to_owned()
    } else if given.has("content") && (is_file || !file.exists()) {
        let mut data = Vec::new();
        let is_read = File::open(file).and_then(|f| f.take(LOOK).read_to_end(&mut data)).is_ok();
        if is_read { types.of_content(&data).to_owned() } else { UNKNOWN.into() }
    } else if name.ends_with('/') && !file.exists() {
        // By the name it's a folder, but nobody knows.
        if by_name { "inode/directory" } else { UNKNOWN }.into()
    } else if by_name {
        if name.ends_with('/') { "inode/directory".into() } else { types.of_name(file) }
    } else {
        types.of(file)
    };
    Some(if kind == UNKNOWN { End::code(1) } else { End::says(kind) })
}
