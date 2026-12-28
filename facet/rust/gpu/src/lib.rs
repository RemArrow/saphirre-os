// SPDX-FileCopyrightText: 2010 Fredrik Höglund <fredrik@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Finds out from OpenGL's texts which graphics card and driver this is, and whether that needs special care.
#![forbid(unsafe_code)]
pub mod choice;
mod class;
pub mod context;
pub mod copy;
pub mod format;
pub mod import;
pub mod memory;
pub mod names;
pub mod render;
pub mod shader;
#[cfg(test)]
mod tests;
mod text;
pub mod texture;
pub mod vertices;

pub use names::{Class, Driver};
use text::has;
pub use text::Version;

/// What windows should be drawn with, numbered as KWin's CompositingType.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compositor {
    None = 0,
    OpenGl = 1,
    Painter = 4,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gpu {
    pub driver: Driver,
    pub class: Class,
    /// Not valid if the driver isn't one of Mesa's.
    pub mesa: Version,
    /// Of drivers that aren't Mesa's.
    pub driver_version: Version,
    pub compositor: Compositor,
    pub loose_binding: bool,
    pub virtual_machine: bool,
    pub prefer_buffer_sub_data: bool,
}

impl Gpu {
    /// Takes GL_VERSION, GL_RENDERER and GL_VENDOR.
    pub fn detect(version: &[u8], renderer: &[u8], vendor: &[u8]) -> Gpu {
        let words: Vec<&[u8]> = version.split(|byte| *byte == b' ').collect();
        let word = |index: usize| words.get(index).copied().unwrap_or_default();
        let place = |name: &str| words.iter().position(|word| *word == name.as_bytes());
        // Without the name it is the first word.
        let version_after = |name| Version::parse(word(place(name).map_or(0, |index| index + 1)));

        let mesa = place("Mesa").map_or(Version::default(), |index| Version::parse(word(index + 1)));
        let (driver, class) = identify(renderer, vendor);
        let driver_version = match driver {
            // Such as "3.1.13399 Compatibility Profile Context", or "4.5 (Core Profile)"?
            Driver::Catalyst => Version::parse(word(usize::from(word(2).starts_with(b"(")))),
            Driver::Nvidia => version_after("NVIDIA"),
            Driver::VirtualBox => version_after("Chromium"),
            _ => Version::default(),
        };
        let compositor = match class {
            // Without programs for the graphics card, or without pictures of any size
            _ if class < Class::R600 || (Class::Nv10..Class::Nv40).contains(&class) => Compositor::None,
            Class::I8xx | Class::Adreno1xx => Compositor::None,
            // OpenGL works there, but is much slower.
            Class::Vc4 | Class::UnknownVideoCore4 | Class::V3d | Class::UnknownVideoCore3d => Compositor::Painter,
            // That includes hardware we don't know.
            _ => Compositor::OpenGl,
        };
        Gpu {
            driver,
            class,
            mesa,
            driver_version,
            compositor,
            loose_binding: mesa.is_valid() || matches!(driver, Driver::R600G | Driver::Nvidia) || (driver == Driver::R600C && has(renderer, "DRI2")),
            virtual_machine: matches!(driver, Driver::VirtualBox | Driver::VMware | Driver::Virgl),
            prefer_buffer_sub_data: driver == Driver::Nvidia,
        }
    }
}

fn identify(renderer: &[u8], vendor: &[u8]) -> (Driver, Class) {
    let words: Vec<&[u8]> = renderer.split(|byte| *byte == b' ').collect();
    let word = |index: usize| words.get(index).copied().unwrap_or_default();

    // Mesa's old drivers, such as "Mesa DRI R600 (RV740 94B3) 20090101 x86/MMX/SSE2 TCL DRI2"
    if renderer.starts_with(b"Mesa DRI R") {
        let driver = match word(2) {
            b"R100" => Driver::R100,
            b"R200" => Driver::R200,
            b"R300" => Driver::R300C,
            b"R600" => Driver::R600C,
            _ => Driver::Unknown,
        };
        return (driver, class::radeon(word(3).get(1..).unwrap_or_default()));
    }
    if has(renderer, "Intel") {
        let old = renderer.starts_with(b"Intel(R) Integrated Graphics Device");
        return (Driver::Intel, class::intel(if old { b"IGD" } else { renderer }));
    }

    match vendor {
        b"ATI Technologies Inc." => return (Driver::Catalyst, class::radeon(renderer)),
        b"NVIDIA Corporation" => return (Driver::Nvidia, class::nvidia(renderer)),
        b"Qualcomm" => return (Driver::Qualcomm, class::adreno(renderer)),
        _ => {}
    }
    if has(renderer, "Panfrost") {
        return (Driver::Panfrost, class::panfrost(renderer));
    }
    if has(renderer, "Mali") {
        return (Driver::Lima, class::lima(renderer));
    }
    if renderer.starts_with(b"VC4 ") {
        return (Driver::Vc4, if has(renderer, "2.1") { Class::Vc4 } else { Class::UnknownVideoCore4 });
    }
    if renderer.starts_with(b"V3D ") {
        return (Driver::V3d, if has(renderer, "4.2") { Class::V3d } else { Class::UnknownVideoCore3d });
    }
    if renderer == b"Software Rasterizer" {
        return (Driver::Swrast, Class::Unknown);
    }
    if vendor == b"Humper" && renderer == b"Chromium" {
        return (Driver::VirtualBox, Class::Unknown);
    }

    // Mesa's drivers of today. Older versions say "Gallium 0.4 on AMD RV740", newer ones begin with the name.
    let chipset = match word(3) {
        _ if !has(renderer, "Gallium") => word(0),
        b"AMD" | b"ATI" => word(4),
        name => name,
    };
    match vendor {
        b"X.Org R300 Project" => (Driver::R300G, class::radeon(chipset)),
        b"X.Org" if class::is_r600(renderer) => (Driver::R600G, class::radeon(chipset)),
        b"X.Org" | b"AMD" if class::is_radeon_si(renderer) => (Driver::RadeonSI, class::radeon(renderer)),
        b"nouveau" => (Driver::Nouveau, class::nvidia(chipset)),
        _ if chipset == b"softpipe" => (Driver::Softpipe, Class::Unknown),
        _ if chipset == b"llvmpipe" => (Driver::Llvmpipe, Class::Unknown),
        b"VMware, Inc." if has(chipset, "SVGA3D") => (Driver::VMware, Class::Unknown),
        _ if renderer == b"virgl" => (Driver::Virgl, Class::Unknown),
        _ => (Driver::Unknown, Class::Unknown),
    }
}
