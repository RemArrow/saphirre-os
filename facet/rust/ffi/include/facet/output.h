/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What a screen can do, how bright it is, and which colours it gets, as rust/ffi/src/output.rs offers it. Both files must
    say the same.
*/
#pragma once

#include "core/colorspace.h"
#include "effect/globals.h"
#include "utils/version.h"

#include <cstddef>
#include <cstdint>
#include <optional>

namespace KWin::Facet
{

// What is known about a screen and what it hangs on
struct Facts
{
    bool overscan; // the driver can make the picture smaller
    bool vrr;
    bool tearing;
    bool rgbRange;
    bool wideColor; // the screen and the driver know BT.2020
    bool insists; // the user wants that, even with a driver that is known to do it wrong
    bool hdr; // the screen knows the perceptual quantizer, and the driver can tell it about that
    bool internal;
    bool canTurn; // there is a sensor for how it is held
    bool canAdapt; // there is a sensor for how bright the room is
    bool hdrOn;
    bool backlight; // its brightness can be set
    bool ddc; // but only with DDC/CI
    bool ddcFound;
    bool softwareBrightness;
    bool ownColors; // it says which colours it has
    bool maxBits;
    bool sharpness;
    bool backlightSaving;
    enum Maker : int { Other, Intel, Nvidia } maker;
    Version version; // that of the kernel for Intel, and that of the driver for NVIDIA
};
static_assert(sizeof(Version) == 3 * sizeof(uint32_t) && std::is_trivially_copyable_v<Version> && std::is_standard_layout_v<Version>);
static_assert(int(PresentationMode::VSync) == 0 && int(PresentationMode::AdaptiveSync) == 1 && int(PresentationMode::Async) == 2 && int(PresentationMode::AdaptiveAsync) == 3);

struct MaybeLight
{
    bool there;
    double value;

    MaybeLight(const std::optional<double> &from = std::nullopt)
        : there(from.has_value())
        , value(from.value_or(0))
    {
    }
};

enum class ColorSource : int { // where the colours of a screen come from
    Srgb,
    Profile,
    Screen,
};

// What the user wants, and what a profile and the screen say about how bright it is
struct Wanted
{
    bool hdr;
    bool wideColor;
    bool backlight;
    bool ddc;
    bool softwareBrightness;
    bool profile; // there is one
    ColorSource source;
    double brightness;
    double dimming;
    double headroom;
    double possibleHeadroom;
    double reference; // how bright white should be with HDR
    MaybeLight min;
    MaybeLight average;
    MaybeLight max;
    MaybeLight profileBlack;
    MaybeLight profileAverage;
    MaybeLight profileMax;
    MaybeLight screenAverage;
    MaybeLight screenMax;
};

// What the colours for a screen mean. The colours that it can show are those of its source.
struct Look
{
    ColorSource source;
    enum Container : int { Bt709, Native, Bt2020 } container;
    TransferFunction curve;
    double reference;
    double min;
    double average;
    double max;
};

extern "C" {
uint32_t facet_output_capabilities(const Facts &facts); // as BackendOutput::Capabilities
// Which ways to present to try, one after the other, until something works. Others means that there is more to show than the
// primary plane. Returns how many there are.
size_t facet_output_attempts(PresentationMode wanted, bool others, PresentationMode (&attempts)[3]);
// How much brighter than white something can get when the backlight goes up for it, and where that has to be then.
double facet_output_headroom(double brightness);
double facet_output_backlight(double brightness, double headroom);
Look facet_output_look(const Wanted &wanted);
}

}
