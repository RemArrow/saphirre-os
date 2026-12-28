// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::text::integer;
use crate::*;

fn version(major: u32, minor: u32, patch: u32) -> Version { Version { major, minor, patch } }
fn detect(version: &str, renderer: &str, vendor: &str) -> Gpu { Gpu::detect(version.as_bytes(), renderer.as_bytes(), vendor.as_bytes()) }

#[test]
fn versions() {
    for (text, expected) in [
        ("4.6", version(4, 6, 0)),
        ("26.3.2-arch1", version(26, 3, 2)),
        ("OpenGL ES 3.2 Mesa", version(3, 2, 0)),
        ("7.3.8-zen1-1-zen", version(7, 3, 8)),
        ("1.2.3.4", version(1, 2, 3)),
        ("5..7", version(5, 0, 7)),
        ("99999999999.1", version(0, 1, 0)),
        ("none", version(0, 0, 0)),
        ("", version(0, 0, 0)),
    ] {
        assert_eq!(Version::parse(text.as_bytes()), expected, "{text}");
    }
}

#[test]
fn whole_numbers() {
    assert_eq!(integer(b" 330 ", 10), Some(330));
    assert_eq!(integer(b"-0x34", 16), Some(-0x34));
    for text in ["", " ", "+", "0x", "+-3", "3 4", "2147483648", "33a"] {
        assert_eq!(integer(text.as_bytes(), 10), None, "{text}");
    }
}

#[test]
fn intel_laptop() {
    let gpu = detect("4.6 (Compatibility Profile) Mesa 26.3.2-arch1.1", "Mesa Intel(R) UHD Graphics 620 (KBL GT2)", "Intel");
    assert_eq!((gpu.driver, gpu.class, gpu.mesa, gpu.compositor), (Driver::Intel, Class::KabyLake, version(26, 3, 2), Compositor::OpenGl));
    assert!(gpu.loose_binding && !gpu.virtual_machine && !gpu.prefer_buffer_sub_data);
}

#[test]
fn nvidia() {
    let gpu = detect("4.6.0 NVIDIA 620.85.02", "GeForce GTX 970M/PCIe/SSE2", "NVIDIA Corporation");
    assert_eq!((gpu.driver, gpu.class, gpu.driver_version), (Driver::Nvidia, Class::UnknownNvidia, version(620, 85, 2)));
    assert!(gpu.loose_binding && gpu.prefer_buffer_sub_data);
    for (name, class) in [
        ("GeForce GTX 560/PCIe/SSE2", Class::Gf100),
        ("GeForce GTS 250", Class::G80),
        ("GeForce 9800M GT", Class::G80),
        ("GeForce Go 7300", Class::Nv40),
        ("GeForce FX 5200", Class::Nv30),
        ("GeForce4 MX 440SE", Class::Nv10),
        ("GeForce4 Ti", Class::Nv20),
        ("GeForce RTX 5090", Class::UnknownNvidia),
        ("GeForce 88001", Class::UnknownNvidia),
        ("NV4B", Class::Nv40),
        ("NV117", Class::UnknownNvidia),
    ] {
        assert_eq!(class::nvidia(name.as_bytes()), class, "{name}");
    }
    assert_eq!(detect("4.6", "GeForce 256", "NVIDIA Corporation").compositor, Compositor::None);
}

#[test]
fn radeon() {
    for (name, class) in [
        ("HAWAII DRM 3.26.0", Class::SeaIslands),
        ("RAVEN2", Class::Vega),
        ("HD 6310", Class::Evergreen),
        ("HD 6950", Class::NorthernIslands),
        ("HD 7700M", Class::UnknownRadeon),
        ("X1300", Class::R500),
        ("X1200", Class::R400),
        ("X600", Class::R300),
        ("X200", Class::UnknownRadeon),
        ("Radeon 9200 SE", Class::R200),
        ("Radeon 92000", Class::UnknownRadeon),
        ("", Class::UnknownRadeon),
    ] {
        assert_eq!(class::radeon(name.as_bytes()), class, "{name}");
    }
    let gpu = detect("4.6 Mesa 20.3.3", "AMD Radeon RX 5700 XT (NAVI10, DRM 3.40.0)", "AMD");
    assert_eq!((gpu.driver, gpu.class), (Driver::RadeonSI, Class::Navi));
    let gpu = detect("2.1 Mesa 7.9", "Mesa DRI R600 (RV740 94B3) 20090101 x86/MMX/SSE2 TCL DRI2", "Advanced Micro Devices, Inc.");
    assert_eq!((gpu.driver, gpu.class), (Driver::R600C, Class::R700));
}

#[test]
fn virtual_machines_and_small_boards() {
    let gpu = detect("4.3 Mesa 26.3.2", "virgl", "Mesa/X.org");
    assert!(gpu.driver == Driver::Virgl && gpu.virtual_machine);
    assert_eq!(detect("2.1 Mesa 19.1", "VC4 V3D 2.1", "Broadcom").compositor, Compositor::Painter);
    assert_eq!(detect("3.3 Mesa 11.2.2", "Gallium 0.4 on llvmpipe (LLVM 3.8, 256 bits)", "VMware, Inc.").driver, Driver::Llvmpipe);
}

/// KWin reads past the end of its list of words here.
#[test]
fn texts_that_are_too_short() {
    let nothing = detect("", "", "");
    assert_eq!((nothing.driver, nothing.class, nothing.compositor), (Driver::Unknown, Class::Unknown, Compositor::OpenGl));
    assert_eq!(detect("4.6 Mesa", "Gallium", "X.Org").mesa, Version::default());
    assert_eq!(detect("4.6 Mesa", "Gallium 0.4 on AMD", "nouveau").class, Class::UnknownNvidia);
    assert_eq!(detect("4.6 NVIDIA", "", "NVIDIA Corporation").driver_version, Version::default());
    assert_eq!(detect("4.6 x", "", "ATI Technologies Inc.").driver_version, version(4, 6, 0));
    assert_eq!(detect("1", "Mesa DRI R", "").class, Class::UnknownRadeon);
}

#[test]
fn names() {
    assert_eq!((names::driver(8), names::driver(22), names::driver(77)), ("NVIDIA", "Unknown", "Unknown"));
    assert_eq!((names::class(14), names::class(2012), names::class(999), names::class(99999)), ("Navi", "Kaby Lake", "Unknown", "Unknown"));
    assert_eq!([0x500, 0x505, 0x8d56, 0x506].map(names::trouble), ["GL_INVALID_ENUM", "GL_OUT_OF_MEMORY", "GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE", ""]);
}
