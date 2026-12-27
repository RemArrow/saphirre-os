/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What a program may change about the screens, as rust/ffi/src/outputs.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// Settings that are one of a few numbers. The numbers are the same in the protocol and in the compositor.
enum class OutputSetting : uint32_t {
    Overscan, // in percent
    AdaptiveSync,
    RgbRange,
    AutoRotation,
    ColorPowerTradeoff,
    Edr,
    PowerSaving, // how much the panel may save by making the picture darker
};

// Why a configuration is refused as a whole.
enum class OutputFault : uint32_t {
    None,
    AllDisabled,
    MirrorsItself,
    EmptyMode,
    ModeWithoutRefresh,
    TooNegative,
    Negative,
    TooLarge,
};

// A screen the way it would be, as far as somebody could be wrong about it.
struct OutputWish
{
    bool enabled = false;
    bool mirrorsItself = false;
    bool moved = false;
    OutputFault mode = OutputFault::None; // of the first of its new modes that isn't right
    int32_t x = 0;
    int32_t y = 0;
};

struct OutputVerdict
{
    OutputFault fault;
    size_t screen; // which one it's about
};

extern "C" {
// The scale that comes out of a wish, or 0 if there is no such scale.
double facet_outputs_scale(double wish);
bool facet_outputs_allows(OutputSetting setting, uint32_t value);
// BackendOutput::ColorProfileSource and OutputTransform::Kind for a number of the protocol
uint32_t facet_outputs_color_source(uint32_t number);
uint32_t facet_outputs_transform(int32_t number);
// Whether no screen can be meant to be that bright. -1 leaves it to the screen.
bool facet_outputs_brightness_is_wrong(int32_t wish);
// What the protocol calls BackendOutput::Capabilities.
uint32_t facet_outputs_abilities(uint32_t flags);
OutputFault facet_outputs_mode_fault(int32_t width, int32_t height, uint32_t refresh);
OutputVerdict facet_outputs_check(const OutputWish *wishes, size_t len);
}

}
