// SPDX-FileCopyrightText: 2024 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which backlight belongs to which display.

#[derive(Clone, Copy)]
pub struct Display<'a> {
    pub internal: bool,
    /// Whether its brightness may be set through the cable (DDC/CI), which some displays can't take.
    pub cable: bool,
    /// What the display says about itself. Empty if that makes no sense.
    pub edid: &'a [u8],
}

#[derive(Clone, Copy)]
pub struct Backlight<'a> {
    pub internal: bool,
    /// Works through the cable (DDC/CI).
    pub cable: bool,
    /// How the EDID of its display begins.
    pub edid: &'a [u8],
}

impl Backlight<'_> {
    fn fits(&self, display: &Display) -> bool {
        self.internal == display.internal
            && (display.cable || !self.cable)
            && (display.internal || !self.edid.is_empty() && display.edid.starts_with(self.edid))
    }
}

/// Gives every backlight the first display that it fits and that has none yet.
pub fn assign(displays: &[Display], backlights: &[Backlight]) -> Vec<Option<usize>> {
    let mut taken = vec![false; displays.len()];
    let mut find = |backlight: &Backlight| {
        let found = (0..displays.len()).find(|&i| !taken[i] && backlight.fits(&displays[i]))?;
        taken[found] = true;
        Some(found)
    };
    backlights.iter().map(&mut find).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_display_only_once() {
        let (inside, outside) = (Display { internal: true, cable: true, edid: &[] }, Display { internal: false, cable: true, edid: &[1, 2, 3] });
        let (panel, monitor) = (Backlight { internal: true, cable: false, edid: &[] }, Backlight { internal: false, cable: true, edid: &[1, 2] });
        assert_eq!(assign(&[outside, inside, outside], &[monitor, panel, monitor, panel, monitor]), [Some(0), Some(1), Some(2), None, None]);
        assert_eq!(assign(&[Display { cable: false, ..outside }, outside], &[monitor]), [Some(1)]);
        assert_eq!(assign(&[outside], &[Backlight { edid: &[], ..monitor }, Backlight { edid: &[1, 2, 3, 4], ..monitor }]), [None, None]);
        assert_eq!(assign(&[Display { edid: &[], ..outside }], &[monitor]), [None]);
    }
}
