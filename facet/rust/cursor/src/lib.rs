// SPDX-FileCopyrightText: 2002 Keith Packard
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads Xcursor files: the pictures of one mouse pointer, in several sizes, perhaps animated.
//!
//! Cursor themes are downloaded from anywhere, so nothing in the file is trusted. A file starts with a table that
//! says where its pictures are. Everything in it is a little-endian `u32`.
#![forbid(unsafe_code)]

pub mod names;
pub mod theme;

const MAGIC: u32 = u32::from_le_bytes(*b"Xcur");
const IMAGE: u32 = 0xfffd_0002;
const MAX_ENTRIES: u32 = 0x10000;
const MAX_SIDE: u32 = 0x7fff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image<'a> {
    /// The size it is meant for, which is not always the size it has.
    pub nominal_size: u32,
    pub width: u32,
    pub height: u32,
    /// The point of the picture that points.
    pub hotspot: (u32, u32),
    /// Milliseconds until the next picture.
    pub delay: u32,
    /// Premultiplied ARGB, four bytes each, blue first.
    pub pixels: &'a [u8],
}

struct Entry {
    kind: u32,
    size: u32,
    position: u32,
}

/// Takes the next `N` numbers off the front.
fn numbers<const N: usize>(data: &mut &[u8]) -> Option<[u32; N]> {
    let (front, rest) = data.split_at_checked(4 * N)?;
    *data = rest;
    let words = front.as_chunks().0;
    Some(std::array::from_fn(|i| u32::from_le_bytes(words[i])))
}

fn table(file: &[u8]) -> Option<Vec<Entry>> {
    let [magic, header_length, _version, entries] = numbers(&mut &file[..])?;
    if magic != MAGIC || entries > MAX_ENTRIES || header_length < 16 {
        return None;
    }
    let mut rest = file.get(header_length as usize..)?;
    (0..entries).map(|_| numbers(&mut rest).map(|[kind, size, position]| Entry { kind, size, position })).collect()
}

fn image<'a>(file: &'a [u8], entry: &Entry) -> Option<Image<'a>> {
    let mut rest = file.get(entry.position as usize..)?;
    let [_header_length, kind, size, _version, width, height, x, y, delay] = numbers(&mut rest)?;
    let fits = (1..=MAX_SIDE).contains(&width) && (1..=MAX_SIDE).contains(&height) && x <= width && y <= height;
    if (kind, size) != (entry.kind, entry.size) || !fits {
        return None;
    }
    let pixels = rest.get(..width as usize * height as usize * 4)?;
    Some(Image { nominal_size: size, width, height, hotspot: (x, y), delay, pixels })
}

/// The pictures in the size closest to `size`: more than one if the pointer is animated, none if the file is broken.
pub fn load(file: &[u8], size: u32) -> Vec<Image<'_>> { try_load(file, size).unwrap_or_default() }

fn try_load(file: &[u8], size: u32) -> Option<Vec<Image<'_>>> {
    let table = table(file)?;
    let images = || table.iter().filter(|e| e.kind == IMAGE && e.size != 0);
    let best = images().map(|e| e.size).min_by_key(|s| s.abs_diff(size))?;
    let images: Vec<_> = images().filter(|e| e.size == best).map(|e| image(file, e)).collect::<Option<_>>()?;
    // A small file could list one picture over and over again, and unpack to more than fits into memory.
    (images.iter().map(|i| i.pixels.len()).sum::<usize>() <= file.len()).then_some(images)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(numbers: &[u32]) -> Vec<u8> { numbers.iter().flat_map(|n| n.to_le_bytes()).collect() }

    /// A file with one picture for each of the given sizes. Its pixels all have the number of the picture.
    fn file(sizes: &[u32]) -> Vec<u8> {
        let mut file = bytes(&[MAGIC, 16, 0x10000, sizes.len() as u32]);
        let mut position = 16 + 12 * sizes.len() as u32;
        for size in sizes {
            file.extend(bytes(&[IMAGE, *size, position]));
            position += 36 + 4 * 2 * 3;
        }
        for (i, size) in sizes.iter().enumerate() {
            file.extend(bytes(&[36, IMAGE, *size, 1, 2, 3, 1, 2, 50]));
            file.extend(bytes(&[i as u32; 6]));
        }
        file
    }

    #[test]
    fn picks_the_closest_size() {
        let file = file(&[24, 32, 32, 64]);
        for (wanted, size, frames) in [(1, 24, 1), (24, 24, 1), (30, 32, 2), (40, 32, 2), (1000, 64, 1)] {
            let images = load(&file, wanted);
            assert_eq!((images[0].nominal_size, images.len()), (size, frames), "{wanted}");
        }
        let animation = load(&file, 32);
        assert_eq!(animation[1], Image { nominal_size: 32, width: 2, height: 3, hotspot: (1, 2), delay: 50, pixels: &bytes(&[2; 6]) });
    }

    #[test]
    fn broken_files_have_no_pictures() {
        let whole = file(&[24, 24]);
        for length in 0..whole.len() {
            assert!(load(&whole[..length], 24).is_empty(), "{length} bytes");
        }
        let broken = |position: usize, value: u32| {
            let mut file = whole.clone();
            file[position..position + 4].copy_from_slice(&value.to_le_bytes());
            load(&file, 24).is_empty()
        };
        let first = 16 + 2 * 12;
        assert!(broken(0, 1), "not a cursor");
        assert!(broken(4, 3), "a header that is too short");
        assert!(broken(4, u32::MAX), "a header that is longer than the file");
        assert!(broken(12, u32::MAX), "more entries than anyone needs");
        assert!(broken(24, u32::MAX), "a picture outside the file");
        assert!(broken(first + 8, 25), "a picture of another size than the table says");
        assert!(broken(first + 16, 0) && broken(first + 20, 0), "no pixels");
        assert!(broken(first + 16, MAX_SIDE) && broken(first + 16, u32::MAX), "more pixels than there are");
        assert!(broken(first + 24, 3), "a hotspot outside the picture");
    }

    #[test]
    fn one_picture_listed_many_times() {
        let mut file = bytes(&[MAGIC, 16, 0x10000, 500]);
        (0..500).for_each(|_| file.extend(bytes(&[IMAGE, 24, 16 + 12 * 500])));
        file.extend(bytes(&[36, IMAGE, 24, 1, 100, 100, 0, 0, 50]));
        file.extend(bytes(&[0; 100 * 100]));
        assert!(load(&file, 24).is_empty());
    }
}
