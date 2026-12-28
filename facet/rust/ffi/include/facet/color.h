/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Colors, as rust/ffi/src/color.rs offers them. Both files must say the same.
*/
#pragma once

#include "core/colorspace.h"

#include <QVector2D>
#include <type_traits>

namespace KWin::Facet
{

struct Primaries
{
    XYZ red;
    XYZ green;
    XYZ blue;
    XYZ white;
};

struct Description
{
    Primaries container;
    Primaries sdr;
    TransferFunction transferFunction;
    double referenceLuminance;
    double minLuminance;
};

static_assert(sizeof(TransferFunction::Type) == sizeof(int));
static_assert(sizeof(TransferFunction) == 3 * sizeof(double) && std::is_trivially_copyable_v<TransferFunction> && std::is_standard_layout_v<TransferFunction>);
static_assert(sizeof(Description) == 29 * sizeof(double) && std::is_standard_layout_v<Description>);

// Matrices are written as QMatrix4x4 keeps them: 16 floats, column by column.
extern "C" {
double facet_curve_default_min(TransferFunction::Type kind);
double facet_curve_default_max(TransferFunction::Type kind);
double facet_curve_default_reference(TransferFunction::Type kind);
bool facet_curve_same(const TransferFunction &a, const TransferFunction &b);
bool facet_curve_has_linear_min(const TransferFunction &curve);
double facet_curve_decode(const TransferFunction &curve, double encoded);
double facet_curve_encode(const TransferFunction &curve, double nits);
void facet_curve_decode_color(const TransferFunction &curve, float *color);
void facet_curve_encode_color(const TransferFunction &curve, float *color);
void facet_curve_bt1886(const TransferFunction &curve, double &scale, double &offset);
double facet_curve_hlg_beta(const TransferFunction &curve);
// What the programs of the graphics card need to know about it
QVector2D facet_curve_parameters(const TransferFunction &curve);
double facet_tone_limit(double brightest, double target, bool mayMap);

XYZ facet_xyy_to_xyz(xyY color);
xyY facet_xyz_to_xyy(XYZ color);
void facet_chromatic_adaptation(XYZ from, XYZ to, float *matrix);

bool facet_colorimetry_is_valid(xy red, xy green, xy blue, xy white);
bool facet_colorimetry_is_real(xy red, xy green, xy blue, xy white);
Primaries facet_colorimetry_from_chromaticities(xy red, xy green, xy blue, xy white);
Primaries facet_colorimetry_adapted_to(const Primaries &colorimetry, xyY white);
Primaries facet_colorimetry_with_white(const Primaries &colorimetry, xyY white);
Primaries facet_colorimetry_towards(const Primaries &colorimetry, const Primaries &other, double factor);
void facet_colorimetry_to_xyz(const Primaries &colorimetry, float *matrix);
void facet_colorimetry_from_xyz(const Primaries &colorimetry, float *matrix);
void facet_colorimetry_to_lms(const Primaries &colorimetry, float *matrix);
void facet_colorimetry_from_lms(const Primaries &colorimetry, float *matrix);
void facet_colorimetry_relative_to(const Primaries &from, const Primaries &to, float *matrix);
void facet_colorimetry_absolute_to(const Primaries &from, const Primaries &to, float *matrix);

void facet_color_conversion(const Description &from, const Description &to, RenderingIntent intent, float *matrix);
void facet_yuv_to_rgb(YUVMatrixCoefficients coefficients, EncodingRange range, float *matrix);

void facet_night_light(int temperature, float *factors);
}

}
