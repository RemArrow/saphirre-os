/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What draws and into which formats, as rust/ffi/src/render.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/drm_formats.h"

#include <cstddef>
#include <cstdint>
#include <type_traits>

namespace KWin::Facet
{

// Something that can draw, for a device that somebody asks for. See rust/gpu/src/render.rs.
struct Renderer
{
    uint64_t id;
    bool software;
    bool hasVulkan = false;
    bool vulkanSoftware = false;
    // The rest is about the kernel's device behind it.
    bool hasDevice = false;
    bool platform = false;
    bool same = false;
    bool shows = false;
};

static_assert(sizeof(FormatInfo) == 28 && std::is_standard_layout_v<FormatInfo> && std::is_trivially_copyable_v<FormatInfo>);

extern "C" {
// Which one to use, or len if none is good enough. The platform is that of the device that somebody asks for.
size_t facet_render_compatible(bool platform, const Renderer *all, size_t len);
// Makes a driver's name nicer, in the same place. Returns how long it is now.
size_t facet_render_pretty(char *name, size_t len);

const FormatInfo *facet_known_formats(size_t &len);
// Returns how long the name is.
size_t facet_format_name(uint32_t format, char (&name)[40]);
}

}
