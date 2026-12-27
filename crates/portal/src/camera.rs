// SPDX-FileCopyrightText: 2018 Red Hat Inc
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Pictures of the screen, as the compositor takes them. It leaves out the windows of the program that asks for them, so
//! our window does that itself.
use anyhow::{Context, Result, ensure};
use async_io::Async;
use futures_lite::AsyncReadExt;
use png::{BitDepth, ColorType, Compression, Encoder};
use saphirre_kde::bus::Properties;
use saphirre_kde::service::{self, Place};
use std::collections::HashMap;
use std::io;
use std::os::fd::AsFd;
use zbus::Connection;
use zbus::zvariant::{Fd, Value};

const CAMERA: Place = ["org.kde.KWin.ScreenShot2", "/org/kde/KWin/ScreenShot2", "org.kde.KWin.ScreenShot2"];
/// What people can pick, in the order of the window
const AREAS: [&str; 3] = ["CaptureWorkspace", "CaptureActiveScreen", "CaptureActiveWindow"];

/// How the compositor writes a point, by Qt's numbers
#[derive(Clone, Copy)]
struct Format {
    is_blue_first: bool,
    /// Without it, the fourth byte means nothing.
    can_be_clear: bool,
    /// The colours of clear points are darker, by how clear they are.
    is_darker: bool,
}

fn format(number: u32) -> Option<Format> {
    let (is_blue_first, can_be_clear, is_darker) = match number {
        4 => (true, false, false),
        5 => (true, true, false),
        6 => (true, true, true),
        16 => (false, false, false),
        17 => (false, true, false),
        18 => (false, true, true),
        _ => return None,
    };
    Some(Format { is_blue_first, can_be_clear, is_darker })
}

/// The way Qt undoes it
fn lighter(color: u8, alpha: u8) -> u8 {
    let factor = 0xff_00ff_u32.checked_div(alpha.into()).unwrap_or(0);
    ((u32::from(color) * factor + 0x8000) >> 16) as u8
}

/// Only the points, without what the compositor puts at the end of a line, in the order of a PNG file
fn points(raw: &[u8], width: usize, stride: usize, format: Format) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    for line in raw.chunks_exact(stride) {
        for &[a, green, c, alpha] in line[..width * 4].as_chunks::<4>().0 {
            let color = if format.is_blue_first { [c, green, a] } else { [a, green, c] };
            out.extend(if format.is_darker && alpha < 0xff { color.map(|c| lighter(c, alpha)) } else { color });
            if format.can_be_clear {
                out.push(alpha);
            }
        }
    }
    out
}

/// As the content of a PNG file
fn picture(raw: &[u8], width: u32, height: u32, stride: u32, format: Format) -> Result<Vec<u8>> {
    let (line, lines) = (u64::from(stride), u64::from(height));
    ensure!(width > 0 && height > 0 && line >= u64::from(width) * 4 && raw.len() as u64 == line * lines, "a picture of {width} times {height} points with {stride} and {} bytes", raw.len());
    let mut out = Vec::new();
    let mut file = Encoder::new(&mut out, width, height);
    file.set_color(if format.can_be_clear { ColorType::Rgba } else { ColorType::Rgb });
    file.set_depth(BitDepth::Eight);
    file.set_compression(Compression::Fast);
    let mut file = file.write_header()?;
    file.write_image_data(&points(raw, width as usize, stride as usize, format))?;
    file.finish()?;
    Ok(out)
}

/// The content of a PNG file. The pointer and the frame of the window are only in it if somebody wants that.
pub async fn take(bus: &Connection, area: usize, pointer: bool, borders: bool) -> Result<Vec<u8>> {
    let method = AREAS.get(area).context("no such area")?;
    let (read, write) = io::pipe()?;
    let mut read = Async::new(read)?;
    let options = [("native-resolution", true), ("include-cursor", pointer), ("include-decoration", borders)];
    let options: HashMap<_, _> = options.into_iter().filter(|(_, is_wanted)| *is_wanted).map(|(key, yes)| (key, Value::from(yes))).collect();
    let reply = service::ask(bus, CAMERA, method, &(options, Fd::from(write.as_fd()))).await?;
    // The end comes when nobody else has it open.
    drop(write);
    let about: Properties = reply.body().deserialize()?;
    let number = |key: &str| about.get(key).and_then(|v| v.downcast_ref::<u32>().ok()).with_context(|| format!("no {key}"));
    let (width, height, stride, kind) = (number("width")?, number("height")?, number("stride")?, number("format")?);
    let format = format(kind).with_context(|| format!("points of an unknown kind: {kind}"))?;
    let mut raw = Vec::new();
    read.read_to_end(&mut raw).await?;
    blocking::unblock(move || picture(&raw, width, height, stride, format)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_of_all_kinds() {
        let raw = [10, 20, 30, 255, 1, 2, 3, 128, 9, 9, 9, 9, 40, 50, 60, 0, 70, 80, 90, 255, 9, 9, 9, 9];
        let all = |number| points(&raw, 2, 12, format(number).unwrap());
        assert_eq!(all(16), [10, 20, 30, 1, 2, 3, 40, 50, 60, 70, 80, 90]);
        assert_eq!(all(4)[..6], [30, 20, 10, 3, 2, 1]);
        assert_eq!(all(17)[..8], [10, 20, 30, 255, 1, 2, 3, 128]);
        assert_eq!(all(18), [10, 20, 30, 255, 2, 4, 6, 128, 0, 0, 0, 0, 70, 80, 90, 255]);
        assert_eq!(all(6)[4..8], [6, 4, 2, 128]);
        assert!(format(0).is_none() && format(3).is_none() && format(27).is_none());
        for alpha in 1..=255u8 {
            assert_eq!(lighter(alpha, alpha), 255);
        }
    }

    #[test]
    fn files() {
        let raw: Vec<u8> = (0..2 * 3 * 4).collect();
        let kind = format(16).unwrap();
        let file = picture(&raw, 2, 3, 8, kind).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(file)).read_info().unwrap();
        let mut out = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut out).unwrap();
        assert_eq!(out, points(&raw, 2, 8, kind));
        // Whoever says something odd gets no picture.
        for (width, height, stride) in [(0, 3, 8), (2, 0, 8), (3, 3, 8), (2, 4, 8), (2, 3, 7), (u32::MAX, 1, 24)] {
            assert!(picture(&raw, width, height, stride, kind).is_err(), "{width} {height} {stride}");
        }
    }
}
