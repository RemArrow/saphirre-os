/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Which modes a screen gets, and how it is built in, as rust/ffi/src/modes.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>
#include <xf86drmMode.h>

namespace KWin::Facet
{

struct ModeSize
{
    int32_t width;
    int32_t height;
    uint32_t refresh; // how often in 1000 seconds
};

static_assert(sizeof(drmModeModeInfo) == 68);

extern "C" {
// Without the name, and without the refresh rate, which the kernel rounds differently and which follows from the rest.
bool facet_modes_same(const drmModeModeInfo &one, const drmModeModeInfo &other);
// How long the screen shows nothing new between two pictures, in nanoseconds.
int64_t facet_modes_vblank(const drmModeModeInfo &mode);
// Writes the numbers of the modes to offer, for which chosen needs as much room as there are modes, and returns how many
// there are.
size_t facet_modes_usable(const drmModeModeInfo *modes, size_t len, size_t *chosen);
// What else to try on a screen that can make other sizes fit. Returns how many there are.
size_t facet_modes_common(const ModeSize *sizes, size_t len, ModeSize (&wanted)[30]);
// Whether one of the sizes is the same for people.
bool facet_modes_has(const ModeSize *sizes, size_t len, const ModeSize &size);
// From drmModeSubPixel to BackendOutput::SubPixel, and from DrmConnector::PanelOrientation to OutputTransform::Kind.
uint32_t facet_panel_subpixel(uint32_t kernels);
uint32_t facet_panel_orientation(uint32_t panel);
}

}
