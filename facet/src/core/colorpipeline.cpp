/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2024 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later
*/
#include "colorpipeline.h"
#include "facet/pipeline.h"

namespace KWin
{

using Facet::Operation;

ValueRange ValueRange::operator*(double mult) const
{
    return Facet::facet_range_scale(*this, mult);
}

static Facet::Columns columns(const QMatrix4x4 &m)
{
    Facet::Columns data;
    std::copy_n(m.constData(), data.size(), data.begin());
    return data;
}

static Operation operation(const ColorOp::Operation &op)
{
    if (auto tf = std::get_if<ColorTransferFunction>(&op)) {
        return {.kind = Operation::Decode, .curve = tf->tf};
    } else if (auto tf = std::get_if<InverseColorTransferFunction>(&op)) {
        return {.kind = Operation::Encode, .curve = tf->tf};
    } else if (auto mat = std::get_if<ColorMatrix>(&op)) {
        return {.kind = Operation::Matrix, .matrix = columns(mat->mat)};
    } else if (auto scale = std::get_if<ColorMultiplier>(&op)) {
        const auto v = scale->factors;
        return {.kind = Operation::Scale, .factors = {v.x(), v.y(), v.z()}};
    } else if (auto clamp = std::get_if<ColorClamp>(&op)) {
        return {.kind = Operation::Clamp, .bounds = {clamp->m_minValue, clamp->m_maxValue}};
    }
    // These operations stay in place, including the shared pointers to lookup tables.
    return {.kind = Operation::External, .factors = {}};
}

ColorOp::Operation Facet::unpack(const Operation &op)
{
    switch (op.kind) {
    case Operation::Decode:
        return ColorTransferFunction(op.curve);
    case Operation::Encode:
        return InverseColorTransferFunction(op.curve);
    case Operation::Matrix: {
        QMatrix4x4 m(Qt::Uninitialized);
        std::copy(op.matrix.begin(), op.matrix.end(), m.data());
        m.optimize();
        return ColorMatrix(m);
    }
    case Operation::Scale:
        return ColorMultiplier(QVector3D(op.factors[0], op.factors[1], op.factors[2]));
    case Operation::Tone:
        return op.tone;
    case Operation::Clamp:
        return ColorClamp(op.bounds);
    case Operation::Yuv:
        return op.yuv;
    case Operation::External:
    case Operation::Cube:
        Q_UNREACHABLE();
    }
    Q_UNREACHABLE();
}

Facet::Step Facet::pack(const ColorOp &op)
{
    Step step{op.input, op.output, op.inputSpace, op.outputSpace, operation(op.operation)};
    if (auto tone = std::get_if<ColorTonemapper>(&op.operation)) {
        step.op = {.kind = Operation::Tone, .tone = *tone};
    } else if (auto yuv = std::get_if<ColorYuvConversion>(&op.operation)) {
        step.op = {.kind = Operation::Yuv, .yuv = *yuv};
    } else if (std::holds_alternative<std::shared_ptr<ColorLUT3D>>(op.operation)) {
        step.op.kind = Operation::Cube;
    }
    return step;
}

static Facet::PipelineView view(ColorPipeline *pipeline)
{
    return {
        pipeline, pipeline->inputRange, pipeline->inputSpace, pipeline->ops.size(),
        [](const ColorPipeline *p, size_t i) {
            const auto &op = p->ops[i];
            return Facet::Step{op.input, op.output, op.inputSpace, op.outputSpace, operation(op.operation)};
        },
        [](ColorPipeline *p, ValueRange input, ColorspaceType space, const Facet::Step *steps, size_t count) {
            p->inputRange = input;
            p->inputSpace = space;
            p->ops.reserve(count);
            for (size_t i = 0; i < count; ++i) {
                const auto &s = steps[i];
                if (s.op.kind == Operation::External) {
                    p->ops[i].output = s.output;
                    continue;
                }
                ColorOp op{s.input, s.inputSpace, Facet::unpack(s.op), s.output, s.outputSpace};
                if (i < p->ops.size()) {
                    p->ops[i] = std::move(op);
                } else {
                    p->ops.push_back(std::move(op));
                }
            }
            p->ops.erase(p->ops.begin() + count, p->ops.end());
        },
    };
}

static Facet::Primaries primaries(const Colorimetry &c)
{
    return {c.red(), c.green(), c.blue(), c.white()};
}

static Facet::Description describe(const ColorDescription &d)
{
    return {primaries(d.containerColorimetry()), primaries(d.sdrColorimetry()), d.transferFunction(), d.referenceLuminance(), d.minLuminance()};
}

static const bool s_disableTonemapping = qEnvironmentVariableIntValue("KWIN_DISABLE_TONEMAPPING") == 1;

ColorPipeline ColorPipeline::create(const std::shared_ptr<ColorDescription> &from, const std::shared_ptr<ColorDescription> &to, RenderingIntent intent, InputType inputType)
{
    ColorPipeline ret;
    Facet::facet_pipeline_create(view(&ret), {
        describe(*from), describe(*to), primaries(from->masteringColorimetry()), columns(from->containerColorimetry().fromXYZ()),
        from->maxHdrLuminance().value_or(from->referenceLuminance()), to->maxHdrLuminance().value_or(to->referenceLuminance()),
        from->yuvCoefficients(), from->range(), intent, inputType == InputType::FloatingPoint, s_disableTonemapping,
    });
    return ret;
}

ColorPipeline::ColorPipeline()
    : inputRange(ValueRange{
          .min = 0,
          .max = 1,
      })
    , inputSpace(ColorspaceType::AnyNonRGB)
{
}

ColorPipeline::ColorPipeline(const ValueRange &inputRange, ColorspaceType inputSpace)
    : inputRange(inputRange)
    , inputSpace(inputSpace)
{
}

const ValueRange &ColorPipeline::currentOutputRange() const
{
    return ops.empty() ? inputRange : ops.back().output;
}

ColorspaceType ColorPipeline::currentOutputSpace() const
{
    return ops.empty() ? inputSpace : ops.back().outputSpace;
}

void ColorPipeline::addMultiplier(double factor)
{
    addMultiplier(QVector3D(factor, factor, factor));
}

void ColorPipeline::addMultiplier(const QVector3D &factors)
{
    Facet::facet_pipeline_add(view(this), {.kind = Operation::Scale, .factors = {factors.x(), factors.y(), factors.z()}}, {}, currentOutputSpace());
}

void ColorPipeline::addTransferFunction(TransferFunction tf, ColorspaceType outputType)
{
    Facet::facet_pipeline_add(view(this), {.kind = Operation::Decode, .curve = tf}, {}, outputType);
}

void ColorPipeline::addInverseTransferFunction(TransferFunction tf, ColorspaceType outputType)
{
    Facet::facet_pipeline_add(view(this), {.kind = Operation::Encode, .curve = tf}, {}, outputType);
}

bool isFuzzyIdentity(const QMatrix4x4 &mat)
{
    return Facet::facet_matrix_identity(mat.constData());
}

void ColorPipeline::addMatrix(const QMatrix4x4 &mat, const ValueRange &output, ColorspaceType outputType)
{
    Facet::facet_pipeline_add(view(this), {.kind = Operation::Matrix, .matrix = columns(mat)}, output, outputType);
}

void ColorPipeline::addTonemapper(const Colorimetry &containerColorimetry, double referenceLuminance, double maxInputLuminance, double maxOutputLuminance)
{
    Q_ASSERT(currentOutputSpace() == ColorspaceType::LinearRGB);
    Facet::facet_pipeline_tonemap(view(this), primaries(containerColorimetry), referenceLuminance, maxInputLuminance, maxOutputLuminance);
}

void ColorPipeline::add1DLUT(const std::shared_ptr<ColorTransformation> &transform, ColorspaceType outputType)
{
    auto min = transform->transform(QVector3D(currentOutputRange().min, currentOutputRange().min, currentOutputRange().min));
    auto max = transform->transform(QVector3D(currentOutputRange().max, currentOutputRange().max, currentOutputRange().max));
    ops.push_back(ColorOp{
        .input = currentOutputRange(),
        .inputSpace = currentOutputSpace(),
        .operation = transform,
        .output = Facet::facet_lut_range(&min[0], &max[0]),
        .outputSpace = outputType,
    });
}

void ColorPipeline::addClamp(const ValueRange &range)
{
    Facet::facet_pipeline_add(view(this), {.kind = Operation::Clamp, .bounds = range}, {}, currentOutputSpace());
}

bool ColorPipeline::isIdentity() const
{
    return ops.empty();
}

void ColorPipeline::add(const ColorOp &op)
{
    const auto data = operation(op.operation);
    if (data.kind == Operation::External || data.kind == Operation::Clamp) {
        ops.push_back(op);
    } else {
        Facet::facet_pipeline_add(view(this), data, op.output, op.outputSpace);
    }
}

void ColorPipeline::add(const ColorPipeline &pipeline)
{
    for (const auto &op : pipeline.ops) {
        add(op);
    }
}

ColorPipeline ColorPipeline::merged(const ColorPipeline &onTop) const
{
    ColorPipeline ret{inputRange, inputSpace};
    ret.ops = ops;
    ret.add(onTop);
    return ret;
}

QVector3D ColorPipeline::evaluate(const QVector3D &input) const
{
    QVector3D ret = input;
    for (const auto &op : ops) {
        ret = op.apply(ret);
    }
    return ret;
}

bool ColorPipeline::operator==(const ColorPipeline &other) const
{
    // NOTE that this can't just use the default compiler-generated
    // comparison, as identity transformations may have different
    // input ranges, which we want to ignore here!
    return ops == other.ops;
}

QVector3D ColorOp::apply(const QVector3D input) const
{
    return applyOperation(operation, input);
}

QVector3D ColorOp::applyOperation(const ColorOp::Operation &operation, const QVector3D &input)
{
    if (const auto mat = std::get_if<ColorMatrix>(&operation)) {
        return mat->mat.map(input);
    } else if (const auto mult = std::get_if<ColorMultiplier>(&operation)) {
        return input * mult->factors;
    } else if (const auto tf = std::get_if<ColorTransferFunction>(&operation)) {
        return tf->tf.encodedToNits(input);
    } else if (const auto tf = std::get_if<InverseColorTransferFunction>(&operation)) {
        return tf->tf.nitsToEncoded(input);
    } else if (const auto tonemap = std::get_if<ColorTonemapper>(&operation)) {
        return QVector3D(tonemap->map(input.x()), input.y(), input.z());
    } else if (const auto transform1D = std::get_if<std::shared_ptr<ColorTransformation>>(&operation)) {
        return (*transform1D)->transform(input);
    } else if (const auto transform3D = std::get_if<std::shared_ptr<ColorLUT3D>>(&operation)) {
        return (*transform3D)->sample(input);
    } else if (auto clamp = std::get_if<KWin::ColorClamp>(&operation)) {
        QVector3D result = input;
        Facet::facet_clamp_apply({clamp->m_minValue, clamp->m_maxValue}, &result[0]);
        return result;
    } else if (auto yuv = std::get_if<ColorYuvConversion>(&operation)) {
        return ColorDescription::yuvMatrix(yuv->m_coefficients, yuv->m_range).map(input);
    } else {
        Q_UNREACHABLE();
    }
}

ColorTransferFunction::ColorTransferFunction(TransferFunction tf)
    : tf(tf)
{
}

InverseColorTransferFunction::InverseColorTransferFunction(TransferFunction tf)
    : tf(tf)
{
}

ColorMatrix::ColorMatrix(const QMatrix4x4 &mat)
    : mat(mat)
{
}

ColorMultiplier::ColorMultiplier(const QVector3D &factors)
    : factors(factors)
{
}

ColorMultiplier::ColorMultiplier(double factor)
    : factors(factor, factor, factor)
{
}

ColorTonemapper::ColorTonemapper(double referenceLuminance, double maxInputLuminance, double maxOutputLuminance)
{
    Facet::facet_tone_new(referenceLuminance, maxInputLuminance, maxOutputLuminance, *this);
}

double ColorTonemapper::map(double pqEncodedLuminance) const
{
    return Facet::facet_tone_map(*this, pqEncodedLuminance);
}

ColorClamp::ColorClamp(ValueRange range)
    : m_minValue(range.min)
    , m_maxValue(range.max)
{
}

ColorClamp::ColorClamp(double minValue, double maxValue)
    : m_minValue(minValue)
    , m_maxValue(maxValue)
{
}

ColorYuvConversion::ColorYuvConversion(YUVMatrixCoefficients coefficients, EncodingRange range)
    : m_coefficients(coefficients)
    , m_range(range)
{
}

}

QDebug operator<<(QDebug debug, const KWin::ColorOp &op)
{
    if (auto tf = std::get_if<KWin::ColorTransferFunction>(&op.operation)) {
        debug << tf->tf;
    } else if (auto tf = std::get_if<KWin::InverseColorTransferFunction>(&op.operation)) {
        debug << "inverse" << tf->tf;
    } else if (auto mat = std::get_if<KWin::ColorMatrix>(&op.operation)) {
        debug << mat->mat;
    } else if (auto mult = std::get_if<KWin::ColorMultiplier>(&op.operation)) {
        debug << mult->factors;
    } else if (auto tonemap = std::get_if<KWin::ColorTonemapper>(&op.operation)) {
        debug << "tonemapper(" << tonemap->m_inputRange << tonemap->m_outputRange << ")";
    } else if (std::holds_alternative<std::shared_ptr<KWin::ColorTransformation>>(op.operation)) {
        debug << "lut1d";
    } else if (std::holds_alternative<std::shared_ptr<KWin::ColorLUT3D>>(op.operation)) {
        debug << "lut3d";
    } else if (auto clip = std::get_if<KWin::ColorClamp>(&op.operation)) {
        debug << "clamp(" << clip->m_minValue << clip->m_maxValue << ")";
    } else if (std::holds_alternative<KWin::ColorYuvConversion>(op.operation)) {
        debug << "yuv conversion";
    }
    return debug;
}

QDebug operator<<(QDebug debug, const KWin::ColorPipeline &pipeline)
{
    debug << "ColorPipeline(";
    for (const auto &op : pipeline.ops) {
        debug << op;
    }
    debug << ")";
    return debug;
}

QDebug operator<<(QDebug debug, const KWin::ValueRange &range)
{
    debug << "[" << range.min << "," << range.max << "]";
    return debug;
}
