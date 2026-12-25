// SPDX-FileCopyrightText: 2015 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2019 Konrad Materka <materka@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! From what a window shows to a picture with transparent parts.

/// Width, height, and four bytes for each point: alpha, red, green, blue.
pub type Picture = (i32, i32, Vec<u8>);

/// `data` is what the X server sent, in this computer's byte order. Nothing if there is nothing to see: programs that run in
/// Wine show an empty icon for a moment now and then.
pub fn picture(data: &[u8], width: usize, height: usize, depth: u8, bits: u8) -> Option<Picture> {
    let count = width * height;
    let row = data.len().checked_div(height)?;
    let words = || data.as_chunks().0.iter().map(|b| u32::from_ne_bytes(*b));
    let mut points: Vec<u32> = match (depth, bits) {
        (24 | 32, 32) => words().collect(),
        (30, 32) => words().map(|p| 0xff << 24 | (p >> 22 & 0xff) << 16 | (p >> 12 & 0xff) << 8 | p >> 2 & 0xff).collect(),
        (16, 16) => data.chunks_exact(row).flat_map(|line| line.as_chunks().0.iter().take(width)).map(|b| {
            let p = u32::from(u16::from_ne_bytes(*b));
            let (r, g, b) = (p >> 11, p >> 5 & 63, p & 31);
            0xff << 24 | (r << 3 | r >> 2) << 16 | (g << 2 | g >> 4) << 8 | b << 3 | b >> 2
        }).collect(),
        _ => return None,
    };
    if count == 0 || points.len() < count {
        return None;
    }
    points.truncate(count);
    // Without transparency of its own, the color around the icon counts as none.
    if depth == 24 && points.iter().all(|p| p >> 24 == 0) {
        cut_out(&mut points, width, height);
    }
    points.iter().any(|p| p >> 24 != 0).then(|| (width as i32, height as i32, points.iter().flat_map(|p| p.to_be_bytes()).collect()))
}

/// Everything that is reached from the edges through one color becomes transparent. Which color, the corners decide, the same
/// way as QImage::createHeuristicMask does.
fn cut_out(points: &mut [u32], width: usize, height: usize) {
    points.iter_mut().for_each(|p| *p |= 0xff << 24);
    let (right, bottom) = (width - 1, height - 1);
    let [a, b, c, d] = [(0, 0), (right, 0), (0, bottom), (right, bottom)].map(|(x, y)| points[y * width + x]);
    let background = if a == b || a == c || a == d { a } else if b != d && b != c && c == d { d } else { b };
    let mut open: Vec<(usize, usize)> = (0..width).flat_map(|x| [(x, 0), (x, bottom)]).chain((0..height).flat_map(|y| [(0, y), (right, y)])).collect();
    while let Some((x, y)) = open.pop() {
        let point = &mut points[y * width + x];
        if *point != background {
            continue;
        }
        *point = 0;
        open.extend([(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)].into_iter().filter(|&(x, y)| x < width && y < height));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(points: &[u32]) -> Vec<u8> { points.iter().flat_map(|p| p.to_ne_bytes()).collect() }

    #[test]
    fn keeps_transparency() {
        let (w, h, data) = picture(&bytes(&[0x8011_2233, 0, 0xff00_00ff, 1]), 2, 2, 32, 32).unwrap();
        assert_eq!((w, h, &data[..4], &data[8..12]), (2, 2, &[0x80, 0x11, 0x22, 0x33][..], &[0xff, 0, 0, 0xff][..]));
        assert_eq!(picture(&bytes(&[0x11_2233; 4]), 2, 2, 32, 32), None);
        assert_eq!(picture(&bytes(&[1; 3]), 2, 2, 32, 32), None);
        assert_eq!(picture(&[], 0, 0, 32, 32), None);
    }

    #[test]
    fn cuts_out_the_background() {
        // A ring: what is inside stays, although it has the color of the background.
        let (o, x) = (0x00aa_aaaa, 0x0012_3456);
        let ring = [o, o, o, o, o, o, x, x, x, o, o, x, o, x, o, o, x, x, x, o, o, o, o, o, o];
        let (_, _, data) = picture(&bytes(&ring), 5, 5, 24, 32).unwrap();
        let alpha: Vec<u8> = data.chunks(4).map(|p| p[0]).collect();
        let inside = |i: usize| (1..4).contains(&(i % 5)) && (1..4).contains(&(i / 5));
        assert!(alpha.iter().enumerate().all(|(i, a)| (*a == 0xff) == inside(i)), "{alpha:?}");
        assert_eq!(picture(&bytes(&[o; 9]), 3, 3, 24, 32), None);
    }

    #[test]
    fn other_depths() {
        let (_, _, data) = picture(&bytes(&[0x3ff << 20 | 0x3ff]), 1, 1, 30, 32).unwrap();
        assert_eq!(data, [0xff, 0xff, 0, 0xff]);
        // Rows end at multiples of four bytes.
        let line: Vec<u8> = [0xf800u16, 0x07e0, 0x001f, 0].iter().flat_map(|p| p.to_ne_bytes()).collect();
        let (_, _, data) = picture(&line, 3, 1, 16, 16).unwrap();
        assert_eq!(data, [0xff, 0xff, 0, 0, 0xff, 0, 0xff, 0, 0xff, 0, 0, 0xff]);
        assert_eq!(picture(&[1; 8], 8, 8, 1, 1), None);
    }
}
