// SPDX-FileCopyrightText: 2010 Fredrik Höglund <fredrik@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Drivers and generations of graphics cards, numbered as in KWin's opengl/glplatform.h.

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    R100,
    R200,
    R300C,
    R300G,
    R600C,
    R600G,
    Nouveau,
    Intel,
    Nvidia,
    Catalyst,
    Swrast,
    Softpipe,
    Llvmpipe,
    VirtualBox,
    VMware,
    Qualcomm,
    RadeonSI,
    Virgl,
    Panfrost,
    Lima,
    Vc4,
    V3d,
    Unknown,
}

/// Generations of the same maker are in order, oldest first.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    R100 = 0,
    R200,
    R300,
    R400,
    R500,
    R600,
    R700,
    Evergreen,
    NorthernIslands,
    SouthernIslands,
    SeaIslands,
    VolcanicIslands,
    ArcticIslands,
    Vega,
    Navi,
    UnknownRadeon = 999,

    Nv10 = 1000,
    Nv20,
    Nv30,
    Nv40,
    G80,
    Gf100,
    UnknownNvidia = 1999,

    I8xx = 2000,
    I915,
    I965,
    SandyBridge,
    IvyBridge,
    Haswell,
    BayTrail,
    Cherryview,
    Broadwell,
    ApolloLake,
    Skylake,
    GeminiLake,
    KabyLake,
    CoffeeLake,
    WhiskeyLake,
    CometLake,
    CannonLake,
    IceLake,
    TigerLake,
    UnknownIntel = 2999,

    Adreno1xx = 3000,
    Adreno2xx,
    Adreno3xx,
    Adreno4xx,
    Adreno5xx,
    UnknownAdreno = 3999,

    MaliT7xx = 4000,
    MaliT8xx,
    MaliGxx,
    UnknownPanfrost = 4999,

    Mali400 = 5000,
    Mali450,
    Mali470,
    UnknownLima = 5999,

    /// Raspberry Pi 0 to 3
    Vc4 = 6000,
    UnknownVideoCore4 = 6999,

    /// Raspberry Pi 4
    V3d = 7000,
    UnknownVideoCore3d = 7999,

    Unknown = 99999,
}

const DRIVERS: &[(Driver, &str)] = &[
    (Driver::R100, "Radeon"),
    (Driver::R200, "R200"),
    (Driver::R300C, "R300C"),
    (Driver::R300G, "R300G"),
    (Driver::R600C, "R600C"),
    (Driver::R600G, "R600G"),
    (Driver::Nouveau, "Nouveau"),
    (Driver::Intel, "Intel"),
    (Driver::Nvidia, "NVIDIA"),
    (Driver::Catalyst, "Catalyst"),
    (Driver::Swrast, "Software rasterizer"),
    (Driver::Softpipe, "softpipe"),
    (Driver::Llvmpipe, "LLVMpipe"),
    (Driver::VirtualBox, "VirtualBox (Chromium)"),
    (Driver::VMware, "VMware (SVGA3D)"),
    (Driver::Qualcomm, "Qualcomm"),
    (Driver::RadeonSI, "RadeonSI"),
    (Driver::Virgl, "Virgl (virtio-gpu, Qemu/KVM guest)"),
    (Driver::Panfrost, "Panfrost"),
    (Driver::Lima, "Mali (Lima)"),
    (Driver::Vc4, "VideoCore IV"),
    (Driver::V3d, "VideoCore 3D"),
];

const CLASSES: &[(Class, &str)] = &[
    (Class::R100, "R100"),
    (Class::R200, "R200"),
    (Class::R300, "R300"),
    (Class::R400, "R400"),
    (Class::R500, "R500"),
    (Class::R600, "R600"),
    (Class::R700, "R700"),
    (Class::Evergreen, "EVERGREEN"),
    (Class::NorthernIslands, "Northern Islands"),
    (Class::SouthernIslands, "Southern Islands"),
    (Class::SeaIslands, "Sea Islands"),
    (Class::VolcanicIslands, "Volcanic Islands"),
    (Class::ArcticIslands, "Arctic Islands"),
    (Class::Vega, "Vega"),
    (Class::Navi, "Navi"),
    (Class::Nv10, "NV10"),
    (Class::Nv20, "NV20"),
    (Class::Nv30, "NV30"),
    (Class::Nv40, "NV40/G70"),
    (Class::G80, "G80/G90"),
    (Class::Gf100, "GF100"),
    (Class::I8xx, "i830/i835"),
    (Class::I915, "i915/i945"),
    (Class::I965, "i965"),
    (Class::SandyBridge, "SandyBridge"),
    (Class::IvyBridge, "IvyBridge"),
    (Class::Haswell, "Haswell"),
    (Class::BayTrail, "Bay Trail"),
    (Class::Cherryview, "Cherryview"),
    (Class::Broadwell, "Broadwell"),
    (Class::ApolloLake, "Apollo Lake"),
    (Class::Skylake, "Skylake"),
    (Class::GeminiLake, "Gemini Lake"),
    (Class::KabyLake, "Kaby Lake"),
    (Class::CoffeeLake, "Coffee Lake"),
    (Class::WhiskeyLake, "Whiskey Lake"),
    (Class::CometLake, "Comet Lake"),
    (Class::CannonLake, "Cannon Lake"),
    (Class::IceLake, "Ice Lake"),
    (Class::TigerLake, "Tiger Lake"),
    (Class::Adreno1xx, "Adreno 1xx series"),
    (Class::Adreno2xx, "Adreno 2xx series"),
    (Class::Adreno3xx, "Adreno 3xx series"),
    (Class::Adreno4xx, "Adreno 4xx series"),
    (Class::Adreno5xx, "Adreno 5xx series"),
    (Class::MaliT7xx, "Mali T7xx series"),
    (Class::MaliT8xx, "Mali T8xx series"),
    (Class::MaliGxx, "Mali Gxx series"),
    (Class::Mali400, "Mali 400 series"),
    (Class::Mali450, "Mali 450 series"),
    (Class::Mali470, "Mali 470 series"),
    (Class::Vc4, "VideoCore IV"),
    (Class::V3d, "VideoCore 3D"),
];

/// What OpenGL calls its errors, and what is wrong with a framebuffer.
const TROUBLES: [(u32, &str); 14] = [
    (0x0500, "GL_INVALID_ENUM"),
    (0x0501, "GL_INVALID_VALUE"),
    (0x0502, "GL_INVALID_OPERATION"),
    (0x0503, "GL_STACK_OVERFLOW"),
    (0x0504, "GL_STACK_UNDERFLOW"),
    (0x0505, "GL_OUT_OF_MEMORY"),
    // Something in it is no picture, or a picture without pixels
    (0x8cd6, "GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT"),
    // No pictures in it at all
    (0x8cd7, "GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT"),
    // Pictures of different sizes
    (0x8cd9, "GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS_EXT"),
    // Pictures with different formats
    (0x8cda, "GL_FRAMEBUFFER_INCOMPLETE_FORMATS_EXT"),
    (0x8cdb, "GL_FRAMEBUFFER_INCOMPLETE_DRAW_BUFFER"),
    (0x8cdc, "GL_FRAMEBUFFER_INCOMPLETE_READ_BUFFER"),
    // Formats that don't work, or not together
    (0x8cdd, "GL_FRAMEBUFFER_UNSUPPORTED"),
    // Pictures with different numbers of samples
    (0x8d56, "GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE"),
];

/// The name of an error of OpenGL's or of what is wrong with a framebuffer. Empty if there is none.
pub fn trouble(number: u32) -> &'static str { TROUBLES.iter().find(|(other, _)| *other == number).map_or("", |(_, name)| name) }

/// The name of the driver with this number. Any number is fine.
pub fn driver(number: u32) -> &'static str { DRIVERS.iter().find(|(driver, _)| *driver as u32 == number).map_or("Unknown", |(_, name)| name) }

/// The name of the generation with this number. Any number is fine.
pub fn class(number: u32) -> &'static str { CLASSES.iter().find(|(class, _)| *class as u32 == number).map_or("Unknown", |(_, name)| name) }
