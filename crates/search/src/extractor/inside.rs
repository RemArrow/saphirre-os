// SPDX-FileCopyrightText: 2012-2014 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2018 Stefan Brüns <stefan.bruens@rwth-aachen.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The part of us that looks into files. It begins with giving up everything that it doesn't need: it can't open a file,
//! start a program or call anybody. What it gets is an open file, and what it can do is to say something about it.
//!
//! Each reader stops as soon as a file isn't quite what it should be, and KDE's reads it. So whatever we say about a file
//! is the same as what KDE's would have said, and the odd files are those that never come here.
use super::found::{Found, MOST_TEXT, Stop};
use super::sandbox::close_in;
use super::zip::Zip;
use super::{csv, dates, documents, pages, png, po, postscript, talk, text, xml};
use crate::index::Id;
use crate::thai;
use anyhow::{Context, Result, bail};
use flate2::bufread::GzDecoder;
use rustix::fd::{AsFd, OwnedFd};
use saphirre_kde::mime::Types;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;

/// Questions: what kind of file is this, what is in it, and what is in this index
pub const LOOK: u8 = b'L';
pub const READ: u8 = b'R';
pub const PAGES: u8 = b'P';
/// Answers, and the first thing that we say
const HELLO: u8 = b'H';
const FOUND: u8 = b'F';
pub const THEIRS: u8 = b'T';
pub const TOO_LARGE: u8 = b'L';

/// All that we may ever need
const MEMORY: u64 = 1 << 30;
/// Qt looks at so much to see what a file is.
const START: usize = 16384;
/// Where the comments of PostScript usually end
const START_OF_POSTSCRIPT: usize = 1 << 20;
/// We read no larger documents. Texts have a limit of their own.
const LARGEST: usize = 64 << 20;
/// The largest index that KDE's program can have written
const LARGEST_INDEX: usize = 512 << 20;

/// Who reads a kind of file
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// Nobody. Its name and its kind are all there is.
    Nobody,
    Theirs,
    /// KDE's program needs others for it.
    Tools,
    Text,
    Table,
    Translation,
    Postscript,
    Xml,
    OpenDocument,
    Office,
    Book,
    Krita,
    Png,
}

/// The kinds that KDE's readers say they can read. Everything that isn't in here is a special case of something else.
const WAYS: &[(Way, &[&str])] = &[
    (Way::Text, &["text/plain"]),
    (Way::Table, &["text/csv"]),
    (Way::Translation, &["text/x-gettext-translation"]),
    (Way::Postscript, &["application/postscript", "image/x-eps"]),
    (Way::Xml, &["application/xml", "image/svg", DRAWING, PACKED_DRAWING]),
    (Way::OpenDocument, &[
        "application/vnd.oasis.opendocument.text", "application/vnd.oasis.opendocument.text-template", "application/vnd.oasis.opendocument.text-master",
        "application/vnd.oasis.opendocument.text-master-template", "application/vnd.oasis.opendocument.text-flat-xml", "application/vnd.oasis.opendocument.presentation",
        "application/vnd.oasis.opendocument.presentation-template", "application/vnd.oasis.opendocument.presentation-flat-xml", "application/vnd.oasis.opendocument.spreadsheet",
        "application/vnd.oasis.opendocument.spreadsheet-template", "application/vnd.oasis.opendocument.spreadsheet-flat-xml", "application/vnd.oasis.opendocument.graphics",
        "application/vnd.oasis.opendocument.graphics-template", "application/vnd.oasis.opendocument.graphics-flat-xml",
    ]),
    (Way::Office, &[
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "application/vnd.openxmlformats-officedocument.wordprocessingml.template",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation", "application/vnd.openxmlformats-officedocument.presentationml.slide",
        "application/vnd.openxmlformats-officedocument.presentationml.slideshow", "application/vnd.openxmlformats-officedocument.presentationml.template",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "application/vnd.openxmlformats-officedocument.spreadsheetml.template",
        "application/vnd.ms-xpsdocument", "application/oxps", "model/3mf",
    ]),
    (Way::Book, &[BOOK, PACKED_BOOK]),
    (Way::Krita, &["application/x-krita"]),
    (Way::Png, &["image/png"]),
    (Way::Tools, &["application/msword", "application/vnd.ms-excel", "application/vnd.ms-powerpoint"]),
    (Way::Theirs, &[
        "application/x-iso9660-appimage", "application/vnd.appimage", "application/epub+zip", "application/x-mobipocket-ebook", "application/pdf",
        // Pictures
        "image/bmp", "image/gif", "image/jp2", "image/jpeg", "image/pgf", "image/tiff", "image/webp", "image/avif", "image/heif", "image/jxl", "image/x-canon-cr3",
        "image/x-exv", "image/x-canon-cr2", "image/x-canon-crw", "image/x-fuji-raf", "image/x-minolta-mrw", "image/x-nikon-nef", "image/x-olympus-orf", "image/x-panasonic-rw2",
        "image/x-pentax-pef", "image/x-photoshop", "image/x-samsung-srw", "image/x-tga",
        // Films
        "video/mp2t", "video/mp4", "video/mpeg", "video/ogg", "video/quicktime", "video/vnd.avi", "video/webm", "video/x-flv", "video/x-matroska", "video/x-ms-asf",
        "video/x-ms-wmv", "video/x-msvideo",
        // Music
        "audio/flac", "audio/mp4", "audio/mpeg", "audio/ogg", "audio/wav", "audio/vnd.audible.aax", "audio/vnd.audible.aaxc", "audio/vnd.wave", "audio/x-aiff", "audio/x-aifc",
        "audio/x-ape", "audio/x-flac+ogg", "audio/x-ms-wma", "audio/x-musepack", "audio/x-opus+ogg", "audio/x-speex+ogg", "audio/x-vorbis+ogg", "audio/x-wav", "audio/x-wavpack",
        "audio/x-mod", "audio/x-s3m", "audio/x-xm", "audio/x-it",
    ]),
];
const DRAWING: &str = "image/svg+xml";
const PACKED_DRAWING: &str = "image/svg+xml-compressed";
const BOOK: &str = "application/x-fictionbook+xml";
const PACKED_BOOK: &str = "application/x-zip-compressed-fb2";

/// As KFileMetaData finds its readers: for the kind itself, for older names of it, and then for what it is a special case of
fn way(types: &Types, kind: &str) -> Way {
    let find = |kind: &str| WAYS.iter().find(|(_, kinds)| kinds.contains(&kind)).map(|w| w.0);
    let mut all = Vec::new();
    above(types, kind, &mut all, 0);
    let known = find(kind).or_else(|| types.aliases(kind).into_iter().find_map(find)).or_else(|| all.iter().find_map(|k| find(k)));
    known.unwrap_or(Way::Nobody)
}

/// All more general kinds, in Qt's order
fn above(types: &Types, kind: &str, all: &mut Vec<String>, depth: usize) {
    let parents = types.parents(kind);
    parents.iter().for_each(|p| if !all.contains(p) { all.push(p.clone()) });
    if depth < 16 {
        parents.iter().for_each(|p| above(types, p, all, depth + 1));
    }
}

fn read(way: Way, file: &File, kind: &str) -> Result<Found, Stop> {
    let whole = || all(file, LARGEST);
    match way {
        Way::Nobody => Ok(Found::default()),
        Way::Theirs | Way::Tools => Err(Stop::Theirs),
        Way::Text => text::read(&all(file, MOST_TEXT)?),
        Way::Table => csv::read(&whole()?),
        Way::Translation => po::read(&whole()?),
        Way::Postscript => match postscript::read(&start(file, START_OF_POSTSCRIPT)?, kind)? {
            (found, true) => Ok(found),
            _ => postscript::read(&whole()?, kind).map(|(found, _)| found),
        },
        Way::Xml => match kind {
            DRAWING | "image/svg" => documents::drawing(&whole()?),
            PACKED_DRAWING => documents::drawing(&unpacked(&whole()?)?),
            _ => xml::read(&whole()?),
        },
        Way::OpenDocument if !documents::is_open(kind) => Err(Stop::Theirs),
        Way::OpenDocument if kind.ends_with("-flat-xml") => documents::open_flat(&whole()?, kind),
        Way::OpenDocument => documents::open_document(&Zip::open(file)?, kind),
        Way::Office => documents::office_document(&Zip::open(file)?),
        Way::Book => match kind {
            BOOK => documents::book(&whole()?),
            PACKED_BOOK => documents::packed_book(&Zip::open(file)?),
            _ => Err(Stop::Theirs),
        },
        Way::Krita => documents::krita(&Zip::open(file)?),
        Way::Png => png::read(file),
    }
}

/// What gzip has packed, if there is nothing else in the file
fn unpacked(bytes: &[u8]) -> Result<Vec<u8>, Stop> {
    let mut all = Vec::new();
    let mut reader = GzDecoder::new(bytes).take(LARGEST as u64 + 1);
    reader.read_to_end(&mut all)?;
    if all.len() > LARGEST {
        return Err(Stop::TooLarge);
    }
    if reader.into_inner().into_inner().is_empty() { Ok(all) } else { Err(Stop::Theirs) }
}

/// The beginning of a file
fn start(file: &File, most: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = vec![0; most];
    let mut size = 0;
    while size < most {
        match file.read_at(&mut bytes[size..], size as u64)? {
            0 => break,
            more => size += more,
        }
    }
    bytes.truncate(size);
    Ok(bytes)
}

/// All of a file, but no more than `most`
fn all(file: &File, most: usize) -> Result<Vec<u8>, Stop> {
    let mut bytes = Vec::new();
    loop {
        let start = bytes.len();
        bytes.resize((start + (1 << 20)).min(most + 1), 0);
        let size = file.read_at(&mut bytes[start..], start as u64)?;
        bytes.truncate(start + size);
        if size == 0 {
            return Ok(bytes);
        }
        if bytes.len() > most {
            return Err(Stop::TooLarge);
        }
    }
}

fn look(types: &Types, name: &[u8], file: Option<&File>) -> Result<String> {
    let start = file.and_then(|f| start(f, START).ok());
    Ok(types.strict(str::from_utf8(name)?, start.as_deref()))
}

fn index(file: &File, files: &[u8]) -> Option<Vec<u8>> {
    let files: Vec<Id> = files.as_chunks().0.iter().map(|id| Id::from_le_bytes(*id)).collect();
    let all = pages::read(&all(file, LARGEST_INDEX).ok()?, &files)?;
    let mut answer = Vec::new();
    for content in all {
        answer.push(u8::from(content.is_some()));
        if let Some(content) = content {
            content.pack(&mut answer);
        }
    }
    Some(answer)
}

pub fn run() -> Result<()> {
    let line = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    let types = Types::load();
    dates::prepare();
    thai::prepare();
    let walls = close_in(MEMORY).context("nobody can lock us in")?;
    talk::send(&line, HELLO, &walls.bytes(), None)?;
    let mut now: Option<(Option<File>, String)> = None;
    while let Some((what, about, file)) = talk::receive(&line, None)? {
        let file = file.map(|f: OwnedFd| File::from(f));
        match what {
            LOOK => {
                let kind = look(&types, &about, file.as_ref())?;
                talk::send(&line, LOOK, kind.as_bytes(), None)?;
                now = Some((file, kind));
            }
            READ => {
                let (Some(file), kind) = now.take().context("no file")? else { bail!("nobody can read it") };
                let way = way(&types, &kind);
                match read(way, &file, &kind) {
                    Ok(found) => {
                        let mut bytes = Vec::new();
                        found.content(&kind).pack(&mut bytes);
                        talk::send(&line, FOUND, &bytes, None)?;
                    }
                    Err(Stop::Theirs) => talk::send(&line, THEIRS, if way == Way::Tools { b"T" } else { b"" }, None)?,
                    Err(Stop::TooLarge) => talk::send(&line, TOO_LARGE, b"", None)?,
                }
            }
            PAGES => talk::send(&line, PAGES, &index(&file.context("no index")?, &about).unwrap_or_default(), None)?,
            _ => bail!("nobody asks {what}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_reads_what() -> Result<()> {
        let folder = tempfile::tempdir()?;
        std::fs::create_dir(folder.path().join("mime"))?;
        std::fs::write(folder.path().join("mime/subclasses"), "a/b application/x-old\na/b text/x-c\na/c a/c\na/c a/d\na/d application/octet-stream\n")?;
        std::fs::write(folder.path().join("mime/aliases"), "application/msword application/x-word\napplication/x-other application/x-old\n")?;
        let types = Types::from(&[folder.path().into()]);
        let mut all = Vec::new();
        above(&types, "a/b", &mut all, 0);
        assert_eq!(all, ["application/x-old", "text/x-c", "application/octet-stream", "text/plain"]);
        assert_eq!([way(&types, "a/b"), way(&types, "application/x-word"), way(&types, "a/c"), way(&types, "a/x")], [Way::Text, Way::Tools, Way::Nobody, Way::Nobody]);
        Ok(())
    }
}
