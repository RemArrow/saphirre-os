// SPDX-FileCopyrightText: 2020 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which CRTC puts its picture together from which planes.

// The kinds of planes, as in KWin's DrmPlane.
pub const OVERLAY: u32 = 0;
pub const PRIMARY: u32 = 1;
pub const POINTER: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub kind: u32,
    /// One bit for each CRTC that can show it.
    pub possible: u32,
    /// The kernel's number of the CRTC that shows it at the moment, or 0.
    pub crtc: u32,
    /// It is the primary plane of a CRTC already.
    pub taken: bool,
}

impl Plane {
    fn fits(&self, kind: u32, index: u32) -> bool { self.kind == kind && self.possible & 1u32.wrapping_shl(index) != 0 }
}

/// What a plane is good for, numbered as KWin's OutputLayerType.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Primary,
    PointerOnly,
    SmallOverlay,
    Overlay,
}

/// The host of a virtual machine may move the plane for the pointer by itself. And without atomic modesetting there are no planes to
/// know, only a pointer.
pub fn role(kind: u32, only_pointer: bool) -> Role {
    match kind {
        PRIMARY => Role::Primary,
        POINTER if only_pointer => Role::PointerOnly,
        POINTER => Role::SmallOverlay,
        _ => Role::Overlay,
    }
}

/// How high a plane is if the driver doesn't say it.
pub fn usual_height(kind: u32) -> i32 {
    match kind {
        OVERLAY => 1,
        POINTER => 255,
        _ => 0,
    }
}

/// The primary plane for a CRTC, which has the kernel's number `id` and the bit `index`. If it shows one already, that's
/// the one.
pub fn primary(planes: &[Plane], id: u32, index: u32) -> Option<usize> {
    let free = |plane: &Plane| plane.fits(PRIMARY, index) && !plane.taken;
    planes.iter().position(|plane| free(plane) && plane.crtc == id).or_else(|| planes.iter().position(free))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Off,
    /// It should be on, but nothing sends a picture to it.
    Waiting,
    /// Which bit its CRTC has.
    On(u32),
}

/// What every screen gets in addition to its primary plane.
pub fn share(planes: &[Plane], screens: &[Screen]) -> Vec<Vec<usize>> {
    let mut taken = vec![false; planes.len()];
    // Overlays need memory bandwidth, which all screens share, and they could change from one to the other. So there are
    // none with more than one screen.
    let alone = screens.iter().filter(|screen| **screen != Screen::Off).count() == 1;
    let one = |screen: &Screen| {
        let Screen::On(index) = *screen else { return Vec::new() };
        let pointer = (0..planes.len()).find(|number| !taken[*number] && planes[*number].fits(POINTER, index));
        if let Some(number) = pointer {
            taken[number] = true;
        }
        let overlays = (0..planes.len()).filter(|number| alone && planes[*number].fits(OVERLAY, index));
        pointer.into_iter().chain(overlays).collect()
    };
    screens.iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::Screen::*;
    use super::*;

    fn plane(kind: u32, possible: u32) -> Plane { Plane { kind, possible, crtc: 0, taken: false } }

    #[test]
    fn what_planes_are_good_for() {
        assert_eq!([PRIMARY, OVERLAY, POINTER].map(|kind| role(kind, false)), [Role::Primary, Role::Overlay, Role::SmallOverlay]);
        assert_eq!([PRIMARY, OVERLAY, POINTER].map(|kind| role(kind, true)), [Role::Primary, Role::Overlay, Role::PointerOnly]);
        assert!(usual_height(PRIMARY) < usual_height(OVERLAY) && usual_height(OVERLAY) < usual_height(POINTER));
    }

    #[test]
    fn primary_planes() {
        let mut planes = [plane(OVERLAY, 3), plane(PRIMARY, 1), plane(PRIMARY, 3), plane(PRIMARY, 3)];
        assert_eq!(primary(&planes, 40, 0), Some(1));
        assert_eq!(primary(&planes, 41, 1), Some(2));
        planes[3].crtc = 41;
        assert_eq!(primary(&planes, 41, 1), Some(3));
        planes[3].taken = true;
        assert_eq!(primary(&planes, 41, 1), Some(2));
        assert_eq!(primary(&planes, 42, 2), None);
        assert_eq!(primary(&[], 40, 0), None);
    }

    #[test]
    fn one_screen_gets_overlays() {
        let planes = [plane(PRIMARY, 3), plane(OVERLAY, 1), plane(OVERLAY, 3), plane(POINTER, 2), plane(POINTER, 3), plane(OVERLAY, 2)];
        assert_eq!(share(&planes, &[On(0)]), [[4, 1, 2]]);
        assert_eq!(share(&planes, &[Off, On(1)]), [vec![], vec![3, 2, 5]]);
    }

    #[test]
    fn several_screens_share_pointers() {
        let planes = [plane(POINTER, 3), plane(OVERLAY, 3), plane(POINTER, 2)];
        assert_eq!(share(&planes, &[On(0), On(1)]), [[0], [2]]);
        // Whoever comes first gets it.
        assert_eq!(share(&planes, &[On(1), On(0)]), [vec![0], vec![]]);
        assert_eq!(share(&planes, &[Off, Off]), [[0; 0]; 2]);
        assert_eq!(share(&[], &[On(0)]), [[0; 0]]);
        assert_eq!(share(&planes, &[On(0), Waiting]), [vec![0], vec![]]);
    }
}
