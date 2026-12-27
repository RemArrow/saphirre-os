// SPDX-FileCopyrightText: 2026 Xaver Hugl <xaver.hugl@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which device can draw into buffers of another one, and what to call it.

/// Something that can draw: a graphics card, or the processor.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Renderer {
    pub id: u64,
    /// The processor does the work for OpenGL.
    pub software: bool,
    pub has_vulkan: bool,
    /// The processor does the work for Vulkan. Means nothing without it.
    pub vulkan_software: bool,
    /// One of the kernel's devices is behind it.
    pub has_device: bool,
    /// That one is a part of the chip, as in a phone.
    pub platform: bool,
    /// That one is the device that somebody asks for.
    pub same: bool,
    /// Can show pictures as well as draw them.
    pub shows: bool,
}

/// The best that is there for a device. `platform` says whether that is a part of the chip: then showing and drawing can be two
/// devices, and any such pair is fine. Otherwise it has to be the device itself, or something that needs none.
pub fn compatible(platform: bool, all: &[Renderer]) -> Option<usize> {
    let order = |&index: &usize| {
        let one = &all[index];
        (
            one.software,
            !one.has_vulkan,
            one.has_vulkan && one.vulkan_software,
            // Drawing into plain memory is usually slower than into memory that a graphics card shares
            one.has_device,
            one.has_device && !one.same,
            one.has_device && one.shows,
            // So that it's always the same one
            one.id,
        )
    };
    let fits = |&index: &usize| {
        let one = &all[index];
        !one.has_device || if platform { one.platform } else { one.same }
    };
    (0..all.len()).filter(fits).min_by_key(order)
}

/// A name for people. Drivers put a lot into parentheses.
pub fn pretty(name: &str) -> String {
    let name = name.replace("(TM)", "\u{2122}").replace("(R)", "\u{ae}");
    name.split('(').next().unwrap_or_default().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: Renderer = Renderer { id: 5, software: false, has_vulkan: true, vulkan_software: false, has_device: true, platform: false, same: true, shows: false };
    const MEMORY: Renderer = Renderer { id: 9, software: true, has_vulkan: true, vulkan_software: true, has_device: false, platform: false, same: false, shows: false };

    #[test]
    fn the_card_itself() {
        assert_eq!(compatible(false, &[]), None);
        assert_eq!(compatible(false, &[MEMORY, CARD]), Some(1));
        assert_eq!(compatible(false, &[MEMORY, Renderer { same: false, ..CARD }]), Some(0));
        assert_eq!(compatible(false, &[Renderer { same: false, platform: true, ..CARD }]), None);
        assert_eq!(compatible(true, &[CARD, Renderer { same: false, platform: true, ..CARD }]), Some(1));
    }

    #[test]
    fn the_best_of_several() {
        let phone = Renderer { platform: true, ..CARD };
        let better = [
            (Renderer { id: 6, ..phone }, Renderer { software: true, ..phone }),
            (Renderer { id: 6, ..phone }, Renderer { has_vulkan: false, ..phone }),
            (Renderer { id: 6, ..phone }, Renderer { vulkan_software: true, ..phone }),
            (Renderer { vulkan_software: true, ..MEMORY }, Renderer { software: true, vulkan_software: true, ..phone }),
            (Renderer { id: 6, shows: true, ..phone }, Renderer { same: false, ..phone }),
            (Renderer { id: 6, ..phone }, Renderer { shows: true, ..phone }),
            (Renderer { id: 4, ..phone }, phone),
            // Without Vulkan, nobody can say who does the work for it
            (Renderer { has_vulkan: false, vulkan_software: true, id: 4, ..phone }, Renderer { has_vulkan: false, ..phone }),
        ];
        for (good, bad) in better {
            assert_eq!([compatible(true, &[good, bad]), compatible(true, &[bad, good])], [Some(0), Some(1)], "{good:?} {bad:?}");
        }
    }

    #[test]
    fn names() {
        assert_eq!(pretty("Intel(R) UHD Graphics 620 (KBL GT2)"), "Intel\u{ae} UHD Graphics 620");
        assert_eq!(pretty("AMD Radeon(TM) Graphics (radeonsi, renoir)"), "AMD Radeon\u{2122} Graphics");
        assert_eq!(pretty("llvmpipe"), "llvmpipe");
        assert_eq!(pretty(" (LLVM)"), "");
        assert_eq!(pretty(""), "");
    }
}
