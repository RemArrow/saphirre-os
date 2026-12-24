// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "facet/color.h"
#include "core/colorpipeline.h"

namespace KWin::Facet
{
using Columns = std::array<float, 16>;

struct Conversion
{
    Description from;
    Description to;
    Primaries mastering;
    Columns fromXYZ;
    double sourcePeak;
    double destinationPeak;
    YUVMatrixCoefficients coefficients;
    EncodingRange range;
    RenderingIntent intent;
    bool floatingPoint;
    bool disableTonemapping;
};

// Matches the tagged union in rust/color/src/pipeline.rs.
struct Operation
{
    enum Kind : uint32_t { Decode, Encode, Matrix, Scale, Tone, Clamp, Yuv, External, Cube } kind;
    union {
        TransferFunction curve;
        Columns matrix;
        std::array<float, 3> factors;
        ColorTonemapper tone;
        ValueRange bounds;
        ColorYuvConversion yuv;
    };
};

struct Step
{
    ValueRange input;
    ValueRange output;
    ColorspaceType inputSpace;
    ColorspaceType outputSpace;
    Operation op;
};

static_assert(sizeof(Conversion) == 656 && sizeof(Operation) == 72);
static_assert(sizeof(Step) == 112 && std::is_trivially_copyable_v<Step>);

struct PipelineView
{
    ColorPipeline *context;
    ValueRange input;
    ColorspaceType space;
    size_t len;
    Step (*read)(const ColorPipeline *, size_t);
    void (*write)(ColorPipeline *, ValueRange, ColorspaceType, const Step *, size_t);
};

// A part of the graphics card that can change colours, as in rust/color/src/hardware.rs.
struct Block
{
    enum Kind : uint32_t { Unknown, Table, SmallMatrix, Matrix, Cube, Factor, Curve, Yuv } kind;
    uint32_t size;
    bool canSkip;
    bool many;
};

// Defined in core/colorpipeline.cpp. Lookup tables stay with the step they come from.
// Exported because KWin's test with a pretend graphics card compiles the DRM backend a second time.
KWIN_EXPORT Step pack(const ColorOp &op);
KWIN_EXPORT ColorOp::Operation unpack(const Operation &op);

extern "C" {
bool facet_blocks_assign(const Block *blocks, size_t blockCount, const Step *steps, size_t stepCount, void *context, void (*add)(void *context, size_t block, size_t step, const Operation &op));
void facet_pipeline_create(const PipelineView &view, const Conversion &conversion);
void facet_pipeline_add(const PipelineView &view, const Operation &op, ValueRange output, ColorspaceType space);
void facet_pipeline_tonemap(const PipelineView &view, const Primaries &colors, double reference, double source, double destination);
bool facet_matrix_identity(const float *matrix);
void facet_clamp_apply(ValueRange range, float *color);
ValueRange facet_range_scale(ValueRange range, double factor);
ValueRange facet_lut_range(const float *low, const float *high);
void facet_tone_new(double reference, double source, double destination, ColorTonemapper &out);
double facet_tone_map(const ColorTonemapper &tone, double encoded);
}
}
