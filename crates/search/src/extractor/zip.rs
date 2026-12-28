// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reads ZIP, but only files in which everything is said twice and is the same both times: once in front of each member,
//! and once in the list at the end. In others, different programs find different things, and those are for KDE's.
use super::found::Stop;
use flate2::Crc;
use flate2::bufread::DeflateDecoder;
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::FileExt;

/// Nobody needs a longer list.
const LONGEST_LIST: u32 = 16 << 20;
/// So much of one member we unpack. The text in it can't be longer anyway.
const MOST: u32 = 128 << 20;
const PACKED: u16 = 8;
/// In the flags: the sizes come after the member, and names are in UTF-8. Two others say how hard the packer has tried.
const LATER: u16 = 1 << 3;
const UTF8: u16 = 1 << 11;
const KNOWN: u16 = LATER | UTF8 | 1 << 1 | 1 << 2;

struct Member {
    name: String,
    is_packed: bool,
    sum: u32,
    packed: u32,
    size: u32,
    start: u64,
}

pub struct Zip<'a> {
    file: &'a File,
    members: Vec<Member>,
}

fn small(bytes: &[u8], at: usize) -> Result<u16, Stop> { bytes.get(at..).and_then(|b| b.first_chunk()).map(|b| u16::from_le_bytes(*b)).ok_or(Stop::Theirs) }
fn large(bytes: &[u8], at: usize) -> Result<u32, Stop> { bytes.get(at..).and_then(|b| b.first_chunk()).map(|b| u32::from_le_bytes(*b)).ok_or(Stop::Theirs) }

fn need(is_so: bool) -> Result<(), Stop> { if is_so { Ok(()) } else { Err(Stop::Theirs) } }

/// So many bytes from there. `size` has to be a sensible one.
fn part(file: &File, start: u64, size: usize) -> Result<Vec<u8>, Stop> {
    let mut bytes = vec![0; size];
    file.read_exact_at(&mut bytes, start)?;
    Ok(bytes)
}

/// Whether nobody can take this for another path than we do
fn is_plain(name: &str) -> bool { !name.contains(['\\', '\0', ':']) && name.strip_suffix('/').unwrap_or(name).split('/').all(|p| !matches!(p, "" | "." | "..")) }

impl<'a> Zip<'a> {
    pub fn open(file: &'a File) -> Result<Self, Stop> {
        // Asking for anything else about the file isn't allowed here.
        let mut whole = file;
        let end = whole.seek(SeekFrom::End(0))?.checked_sub(22).ok_or(Stop::Theirs)?;
        let last = part(file, end, 22)?;
        // One disk, the same count twice, no comment
        let (count, size, start) = (small(&last, 8)?, large(&last, 12)?, large(&last, 16)?);
        need(last.starts_with(b"PK\x05\x06") && large(&last, 4)? == 0 && small(&last, 10)? == count && small(&last, 20)? == 0)?;
        need(count < u16::MAX && size <= LONGEST_LIST && u64::from(start) + u64::from(size) == end)?;
        let list = part(file, start.into(), size as usize)?;
        let (mut members, mut at, mut next) = (Vec::new(), 0, 0);
        for _ in 0..count {
            let entry = list.get(at..).filter(|e| e.starts_with(b"PK\x01\x02")).ok_or(Stop::Theirs)?;
            let lengths = [small(entry, 28)?, small(entry, 30)?, small(entry, 32)?].map(usize::from);
            let name = entry.get(46..46 + lengths[0]).ok_or(Stop::Theirs)?;
            at += 46 + lengths.iter().sum::<usize>();
            // They stand in the file as they stand in the list, one right after the other.
            need(small(entry, 34)? == 0 && u64::from(large(entry, 42)?) == next)?;
            let (member, end) = Self::member(file, entry, name, next)?;
            members.push(member);
            next = end;
        }
        need(at == list.len() && next == u64::from(start))?;
        let folders: HashSet<&str> = members.iter().flat_map(|m: &Member| m.name.match_indices('/').map(|(at, _)| &m.name[..at])).collect();
        let names: HashSet<&str> = members.iter().map(|m| &*m.name).collect();
        need(names.len() == members.len() && names.is_disjoint(&folders))?;
        Ok(Self { file, members })
    }

    /// One of them, which begins at `start`, and where it ends
    fn member(file: &File, entry: &[u8], name: &[u8], start: u64) -> Result<(Member, u64), Stop> {
        let (flags, how) = (small(entry, 8)?, small(entry, 10)?);
        let (sum, packed, size) = (large(entry, 16)?, large(entry, 20)?, large(entry, 24)?);
        let name = str::from_utf8(name).ok().filter(|n| (flags & UTF8 != 0 || n.is_ascii()) && is_plain(n)).ok_or(Stop::Theirs)?;
        // A folder has a slash at the end. Links and other things are not for us.
        let mode = if entry[5] == 3 { large(entry, 38)? >> 28 } else { 0 };
        need(mode == 0 || mode == if name.ends_with('/') { 4 } else { 8 })?;
        need(flags & !KNOWN == 0 && (how == 0 && packed == size || how == PACKED) && packed != u32::MAX && size != u32::MAX)?;
        let head = part(file, start, 30)?;
        let is_later = flags & LATER != 0;
        need(head.starts_with(b"PK\x03\x04") && small(&head, 6)? == flags && small(&head, 8)? == how && usize::from(small(&head, 26)?) == name.len())?;
        let said = [large(&head, 14)?, large(&head, 18)?, large(&head, 22)?];
        need(said == [sum, packed, size] || is_later && said == [0; 3])?;
        need(part(file, start + 30, name.len())? == name.as_bytes())?;
        let start = start + 30 + name.len() as u64 + u64::from(small(&head, 28)?);
        let mut end = start + u64::from(packed);
        if is_later {
            // KDE's library doesn't find the end of one that is empty, and then nothing of the whole file.
            need(packed > 0)?;
            let tail = part(file, end, 16)?;
            need(tail.starts_with(b"PK\x07\x08") && [large(&tail, 4)?, large(&tail, 8)?, large(&tail, 12)?] == [sum, packed, size])?;
            Self::looks_plain(file, start, end)?;
            end += 16;
        }
        Ok((Member { name: name.into(), is_packed: how == PACKED, sum, packed, size, start }, end))
    }

    /// Whoever reads from the front has to look for the end of such a member. Nothing in it may look like one.
    fn looks_plain(file: &File, start: u64, end: u64) -> Result<(), Stop> {
        let (mut at, mut bytes) = (start, vec![0; 1 << 16]);
        while at + 4 <= end {
            let size = (end - at).min(bytes.len() as u64) as usize;
            file.read_exact_at(&mut bytes[..size], at)?;
            need(!bytes[..size].array_windows().any(|w| matches!(w, b"PK\x07\x08" | b"PK\x01\x02" | b"PK\x03\x04")))?;
            // The next part begins with the last letters of this one.
            at += size as u64 - 3;
            if size < bytes.len() {
                break;
            }
        }
        Ok(())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> { self.members.iter().map(|m| &*m.name) }

    /// Whether there is a folder of this name
    pub fn has_folder(&self, name: &str) -> bool { self.names().any(|n| n.strip_prefix(name).is_some_and(|rest| rest.starts_with('/'))) }

    /// What is in this one, if it's there
    pub fn read(&self, name: &str) -> Result<Option<Vec<u8>>, Stop> {
        let Some(member) = self.members.iter().find(|m| m.name == name) else { return Ok(None) };
        if member.size > MOST || member.packed > MOST {
            return Err(Stop::TooLarge);
        }
        let mut bytes = part(self.file, member.start, member.packed as usize)?;
        if member.is_packed {
            let mut unpacked = Vec::new();
            let mut reader = DeflateDecoder::new(&bytes[..]).take(u64::from(member.size) + 1);
            reader.read_to_end(&mut unpacked)?;
            need(reader.into_inner().total_in() == u64::from(member.packed))?;
            bytes = unpacked;
        }
        let mut sum = Crc::new();
        sum.update(&bytes);
        need(bytes.len() == member.size as usize && sum.sum() == member.sum)?;
        Ok(Some(bytes))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::DeflateEncoder;
    use std::io::Write;

    /// Name, content, whether it's packed, and whether its sizes come later
    pub fn zip(members: &[(&str, &[u8], bool, bool)]) -> Vec<u8> {
        let (mut all, mut list) = (Vec::new(), Vec::new());
        for (name, content, is_packed, is_later) in members {
            let mut sum = Crc::new();
            sum.update(content);
            let packed = if *is_packed {
                let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
                encoder.write_all(content).unwrap();
                encoder.finish().unwrap()
            } else {
                content.to_vec()
            };
            let sizes: Vec<u8> = [sum.sum(), packed.len() as u32, content.len() as u32].iter().flat_map(|n| n.to_le_bytes()).collect();
            let flags = if *is_later { LATER } else { 0 } | if name.is_ascii() { 0 } else { UTF8 };
            let head = |sizes: &[u8]| [&flags.to_le_bytes()[..], &if *is_packed { PACKED } else { 0 }.to_le_bytes(), &[0, 0, 0x21, 0x58], sizes, &(name.len() as u16).to_le_bytes(), &[0, 0]].concat();
            let start = all.len() as u32;
            all.extend([&b"PK\x03\x04\x14\0"[..], &head(if *is_later { &[0; 12] } else { &sizes }), name.as_bytes(), &packed].concat());
            if *is_later {
                all.extend([&b"PK\x07\x08"[..], &sizes].concat());
            }
            list.extend([&b"PK\x01\x02\x14\0\x14\0"[..], &head(&sizes), &[0; 10], &start.to_le_bytes(), name.as_bytes()].concat());
        }
        let count = (members.len() as u16).to_le_bytes();
        let end = [&b"PK\x05\x06\0\0\0\0"[..], &count, &count, &(list.len() as u32).to_le_bytes(), &(all.len() as u32).to_le_bytes(), &[0, 0]].concat();
        [all, list, end].concat()
    }

    pub fn file(bytes: &[u8]) -> File {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(bytes).unwrap();
        file
    }

    #[test]
    fn there_and_back() -> Result<(), Stop> {
        let long = "words ".repeat(50_000);
        let file = file(&zip(&[("mimetype", b"a/b", false, false), ("ä/b.xml", long.as_bytes(), true, true), ("ä/c", b"", false, false), ("d/", b"", false, false)]));
        let zip = Zip::open(&file)?;
        assert_eq!(zip.names().collect::<Vec<_>>(), ["mimetype", "ä/b.xml", "ä/c", "d/"]);
        assert_eq!((zip.read("mimetype")?, zip.read("ä/b.xml")?, zip.read("ä")?), (Some(b"a/b".to_vec()), Some(long.into_bytes()), None));
        assert!(zip.has_folder("ä") && zip.has_folder("d") && !zip.has_folder("mimetype") && !zip.has_folder("ä/b"));
        Ok(())
    }

    #[test]
    fn whatever_is_odd() {
        let odd = |bytes: &[u8]| Zip::open(&file(bytes)).is_err();
        for name in ["/a", "a//b", "../a", "a/./b", "a\\b", ""] {
            assert!(odd(&zip(&[(name, b"x", false, false)])), "{name}");
        }
        assert!(odd(&zip(&[("a", b"x", false, false), ("a", b"y", false, false)])) && odd(&zip(&[("a", b"x", false, false), ("a/b", b"y", false, false)])));
        assert!(odd(b"") && odd(&zip(&[("a", b"in PK\x07\x08 it", false, true)])) && !odd(&zip(&[("a", b"in PK\x07\x08 it", false, false)])));
        // Every byte that is another one makes it odd, or doesn't matter.
        let good = zip(&[("one", b"some text", true, true), ("two", b"more text", false, false)]);
        for at in 0..good.len() {
            let mut bytes = good.clone();
            bytes[at] ^= 0x15;
            let file = file(&bytes);
            if let Ok(zip) = Zip::open(&file) {
                for (name, is) in [("one", &b"some text"[..]), ("two", b"more text")] {
                    assert!(zip.read(name).is_ok_and(|b| b.as_deref() == Some(is)) || zip.read(name).is_err(), "{at}");
                }
            }
            assert!(odd(&good[..at]), "{at}");
            assert!(odd(&[&good[..at], &b"x"[..], &good[at..]].concat()), "{at}");
        }
    }
}
