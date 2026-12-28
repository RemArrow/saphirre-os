/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What to tell the driver about a screen and about a picture, as rust/ffi/src/modeset.rs offers it. Both files must say
    the same.
*/
#pragma once

#include "core/colorspace.h"

#include <cstddef>
#include <cstdint>
#include <drm_mode.h>
#include <span>

namespace KWin::Facet
{

// What the driver offers for one property.
struct Offer
{
    bool there = false;
    bool fixed = false; // it can only be read
    bool bits = false; // its values are sets of bits
    uint64_t names = 0; // which of our names for its values the driver knows, one bit for each
    uint64_t min = -1;
    uint64_t max = -1;
};

// Which number the driver has for each of our names for values, see rust/card/src/offer.rs. Only Rust changes what is in here.
struct PropertyNames
{
    uint64_t values[8];
    uint64_t known; // one bit for each of our names
    bool bits;
};

struct DriverStep
{
    uint32_t property; // one of those below
    bool named; // the value is one of our own numbers, for which the driver has another one
    uint64_t value;
};

enum class Refusal : int {
    None,
    Hdr,
    WideColor,
    Rotation,
    LimitedRgb,
    Yuv,
};

// What to tell the driver, in this order. A refusal comes after the steps.
struct DriverPlan
{
    DriverStep all[16];
    size_t len;
    Refusal refusal;

    std::span<const DriverStep> steps() const
    {
        return std::span(all, len);
    }
};

// Properties of the connector and the CRTC. The last one isn't a property: whatever changes colours before the planes are
// put together gets switched off.
namespace OfScreen
{
enum : uint32_t { Crtc, RgbRange, LinkStatus, Overscan, Underscan, UnderscanVertical, UnderscanHorizontal, MaxBits, HdrMetadata, BacklightSaving, Colorspace, Scaling, Sharpness, Active, Mode, PlainColors };
}

struct Wishes
{
    uint32_t crtc;
    uint32_t rgbRange; // as BackendOutput::RgbRange
    uint32_t overscan;
    uint32_t maxBits;
    int32_t width;
    int32_t height;
    bool hdr;
    bool wideColor;
    bool accurate; // correct colours are more important than power
    bool internal;
    bool madeUp; // the mode is not one of the screen, and the user didn't ask for it by its numbers
    uint32_t backlightSaving; // from 0 to 4
    int32_t forcedScaling; // below 0 if there is none
    double sharpness;
};

// Properties of a plane. The last two aren't properties: the picture itself with its place, and finding out which of the
// ways in which the plane can change colours fits.
namespace OfPlane
{
enum : uint32_t { Rotation, Crtc, HotspotX, HotspotY, Alpha, Blending, Height, Damage, ColorSteps, YuvEncoding, YuvRange, Buffer, MatchColors };
}

struct Picture
{
    uint32_t crtc;
    uint32_t transform; // as OutputTransform::Kind
    double hotspotX;
    double hotspotY;
    int32_t height;
    bool plain; // the plane doesn't have to change colours
    bool fullRange;
    bool nvidia;
    uint32_t yuv; // as YUVMatrixCoefficients
};

static_assert(sizeof(hdr_metadata_infoframe) == 26);
static_assert(int(YUVMatrixCoefficients::Identity) == 0 && int(YUVMatrixCoefficients::BT601) == 1 && int(YUVMatrixCoefficients::BT709) == 2 && int(YUVMatrixCoefficients::BT2020) == 3);

extern "C" {
PropertyNames facet_property_names(bool bits);
void facet_property_learn(PropertyNames &names, size_t ours, uint64_t driver);
bool facet_property_has(const PropertyNames &names, uint64_t ours);
uint64_t facet_property_to_driver(const PropertyNames &names, uint64_t ours);
// Returns false if we have no name for it.
bool facet_property_from_driver(const PropertyNames &names, uint64_t driver, uint64_t &ours);

// Both need one offer for each property, except for those which aren't properties. The overscan in wishes becomes the one
// that the driver gets.
DriverPlan facet_modeset_plan(const Offer *offers, Wishes &wishes);
DriverPlan facet_picture_plan(const Offer *offers, const Picture &picture);

// How wide the border is on the left and right, for a height that may get smaller for it.
uint32_t facet_modeset_underscan(int width, int height, uint32_t &overscan);
hdr_metadata_infoframe facet_modeset_metadata(const Colorimetry &colors, double averageLuminance, double minLuminance);
// The kernel's bits for a transform, which it turns the other way around.
uint64_t facet_picture_turned(uint32_t transform);
}

}
