/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2024 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "drm_colorop.h"
#include "drm_blob.h"
#include "drm_commit.h"
#include "drm_gpu.h"
#include "drm_object.h"
#include "utils/envvar.h"

#include <ranges>

namespace KWin
{

DrmAbstractColorOp::DrmAbstractColorOp(DrmAbstractColorOp *next, const Facet::Block &block, const QString &name)
    : m_next(next)
    , m_block(block)
    , m_name(name)
{
}

DrmAbstractColorOp::~DrmAbstractColorOp()
{
}

DrmAbstractColorOp *DrmAbstractColorOp::next() const
{
    return m_next;
}

QString DrmAbstractColorOp::name() const
{
    return m_name;
}

bool DrmAbstractColorOp::matchPipeline(DrmAtomicCommit *commit, const ColorPipeline &pipeline)
{
    if (pipeline.isIdentity()) {
        // Applying this config is very simple and cheap, so do it directly
        // and avoid invalidating the cache
        DrmAbstractColorOp *currentOp = this;
        while (currentOp) {
            currentOp->bypass(commit);
            currentOp = currentOp->next();
        }
        return true;
    }
    if (m_cachedPipeline && *m_cachedPipeline == pipeline) {
        commit->merge(m_cache.get());
        return true;
    }
    if (!matchPipeline(commit->gpu(), pipeline)) {
        return false;
    }
    commit->merge(m_cache.get());
    return true;
}

bool DrmAbstractColorOp::matchPipeline(DrmGpu *gpu, const ColorPipeline &pipeline)
{
    if (pipeline.isIdentity()) {
        return true;
    }
    if (m_cachedPipeline && *m_cachedPipeline == pipeline) {
        return true;
    }
    if (m_cachedPipelineFail && *m_cachedPipelineFail == pipeline) {
        return false;
    }

    // first, search for the most optimal pipeline, without calculating LUTs
    std::vector<Facet::Block> blocks;
    for (const DrmAbstractColorOp *op = this; op; op = op->next()) {
        blocks.push_back(op->m_block);
    }
    std::vector<Facet::Step> steps;
    std::ranges::transform(pipeline.ops, std::back_inserter(steps), Facet::pack);
    struct Context
    {
        const ColorPipeline &pipeline;
        std::vector<std::deque<ColorOp::Operation>> assignments;
    } context{pipeline, std::vector<std::deque<ColorOp::Operation>>(blocks.size())};
    const bool matches = Facet::facet_blocks_assign(blocks.data(), blocks.size(), steps.data(), steps.size(), &context, [](void *data, size_t block, size_t step, const Facet::Operation &op) {
        auto &[pipeline, assignments] = *static_cast<Context *>(data);
        assignments[block].push_back(step < pipeline.ops.size() ? pipeline.ops[step].operation : Facet::unpack(op));
    });
    if (!matches) {
        m_cachedPipelineFail = pipeline;
        return false;
    }

    // now actually program the properties
    m_cache = std::make_unique<DrmAtomicCommit>(gpu);
    DrmAbstractColorOp *currentOp = this;
    for (const auto &operations : context.assignments) {
        if (operations.empty()) {
            currentOp->bypass(m_cache.get());
        } else {
            currentOp->program(m_cache.get(), operations);
        }
        currentOp = currentOp->next();
    }
    m_cachedPipeline = pipeline;
    return true;
}

DrmLutColorOp16::DrmLutColorOp16(DrmAbstractColorOp *next, DrmProperty *prop, DrmEnumProperty<Lut1DInterpolation> *interpolation, uint32_t maxSize, DrmProperty *bypass)
    : DrmAbstractColorOp(next, Facet::Block{Facet::Block::Table, maxSize, true, true}, QStringLiteral("1D LUT"))
    , m_prop(prop)
    , m_bypass(bypass)
    , m_interpolationMode(interpolation)
    , m_maxSize(maxSize)
    , m_components(m_maxSize)
{
}

void DrmLutColorOp16::program(DrmAtomicCommit *commit, const std::deque<ColorOp::Operation> &operations)
{
    for (uint32_t i = 0; i < m_maxSize; i++) {
        const double input = i / double(m_maxSize - 1);
        QVector3D output(input, input, input);
        for (const auto &op : operations) {
            output = ColorOp::applyOperation(op, output);
        }
        m_components[i] = {
            .red = uint16_t(std::round(std::clamp(output.x(), 0.0f, 1.0f) * std::numeric_limits<uint16_t>::max())),
            .green = uint16_t(std::round(std::clamp(output.y(), 0.0f, 1.0f) * std::numeric_limits<uint16_t>::max())),
            .blue = uint16_t(std::round(std::clamp(output.z(), 0.0f, 1.0f) * std::numeric_limits<uint16_t>::max())),
            .reserved = 0,
        };
    }
    commit->addBlob(*m_prop, DrmBlob::create(m_prop->drmObject()->gpu(), m_components.data(), sizeof(drm_color_lut) * m_maxSize));
    if (m_interpolationMode) {
        commit->addEnum(*m_interpolationMode, Lut1DInterpolation::Linear);
    }
    if (m_bypass) {
        commit->addProperty(*m_bypass, 0);
    }
}

void DrmLutColorOp16::bypass(DrmAtomicCommit *commit)
{
    commit->addBlob(*m_prop, nullptr);
    if (m_bypass) {
        commit->addProperty(*m_bypass, 1);
    }
}

DrmLutColorOp32::DrmLutColorOp32(DrmAbstractColorOp *next, DrmProperty *prop, DrmEnumProperty<Lut1DInterpolation> *interpolation, uint32_t maxSize, DrmProperty *bypass)
    : DrmAbstractColorOp(next, Facet::Block{Facet::Block::Table, maxSize, true, true}, QStringLiteral("1D LUT"))
    , m_prop(prop)
    , m_bypass(bypass)
    , m_interpolationMode(interpolation)
    , m_maxSize(maxSize)
    , m_components(m_maxSize)
{
}

void DrmLutColorOp32::program(DrmAtomicCommit *commit, const std::deque<ColorOp::Operation> &operations)
{
    for (uint32_t i = 0; i < m_maxSize; i++) {
        const double input = i / double(m_maxSize - 1);
        QVector3D output(input, input, input);
        for (const auto &op : operations) {
            output = ColorOp::applyOperation(op, output);
        }
        m_components[i] = {
            .red = uint32_t(std::round(std::clamp<double>(output.x(), 0.0, 1.0) * std::numeric_limits<uint32_t>::max())),
            .green = uint32_t(std::round(std::clamp<double>(output.y(), 0.0, 1.0) * std::numeric_limits<uint32_t>::max())),
            .blue = uint32_t(std::round(std::clamp<double>(output.z(), 0.0, 1.0) * std::numeric_limits<uint32_t>::max())),
            .reserved = 0,
        };
    }
    commit->addBlob(*m_prop, DrmBlob::create(m_prop->drmObject()->gpu(), m_components.data(), sizeof(LutComponent32) * m_maxSize));
    if (m_interpolationMode) {
        commit->addEnum(*m_interpolationMode, Lut1DInterpolation::Linear);
    }
    if (m_bypass) {
        commit->addProperty(*m_bypass, 0);
    }
}

void DrmLutColorOp32::bypass(DrmAtomicCommit *commit)
{
    commit->addBlob(*m_prop, nullptr);
    if (m_bypass) {
        commit->addProperty(*m_bypass, 1);
    }
}

LegacyMatrixColorOp::LegacyMatrixColorOp(DrmAbstractColorOp *next, DrmProperty *prop)
    : DrmAbstractColorOp(next, Facet::Block{Facet::Block::SmallMatrix, 0, true, true}, QStringLiteral("legacy matrix"))
    , m_prop(prop)
{
}

static uint64_t doubleToFixed(double value)
{
    // ctm values are in S31.32 sign-magnitude format
    uint64_t ret = std::abs(value) * (1ull << 32);
    if (value < 0) {
        ret |= 1ull << 63;
    }
    return ret;
}

void LegacyMatrixColorOp::program(DrmAtomicCommit *commit, const std::deque<ColorOp::Operation> &operations)
{
    // NOTE that matrix operations have to be added in reverse order to get the correct result!
    QMatrix4x4 result;
    for (const auto &op : operations | std::views::reverse) {
        if (auto matrix = std::get_if<ColorMatrix>(&op)) {
            result *= matrix->mat;
        } else if (auto mult = std::get_if<ColorMultiplier>(&op)) {
            result.scale(mult->factors.x(), mult->factors.y(), mult->factors.z());
        } else {
            Q_UNREACHABLE();
        }
    }
    drm_color_ctm data = {
        .matrix = {
            doubleToFixed(result(0, 0)), doubleToFixed(result(0, 1)), doubleToFixed(result(0, 2)), //
            doubleToFixed(result(1, 0)), doubleToFixed(result(1, 1)), doubleToFixed(result(1, 2)), //
            doubleToFixed(result(2, 0)), doubleToFixed(result(2, 1)), doubleToFixed(result(2, 2)), //
        },
    };
    commit->addBlob(*m_prop, DrmBlob::create(m_prop->drmObject()->gpu(), &data, sizeof(data)));
}

void LegacyMatrixColorOp::bypass(DrmAtomicCommit *commit)
{
    commit->addBlob(*m_prop, nullptr);
}

Matrix3x4ColorOp::Matrix3x4ColorOp(DrmAbstractColorOp *next, DrmProperty *prop, DrmProperty *bypass)
    : DrmAbstractColorOp(next, Facet::Block{Facet::Block::Matrix, 0, bypass != nullptr, true}, QStringLiteral("3x4 matrix"))
    , m_prop(prop)
    , m_bypass(bypass)
{
}

void Matrix3x4ColorOp::program(DrmAtomicCommit *commit, const std::deque<ColorOp::Operation> &operations)
{
    // NOTE that matrix operations have to be added in reverse order to get the correct result!
    QMatrix4x4 result;
    for (const auto &op : operations | std::views::reverse) {
        if (auto matrix = std::get_if<ColorMatrix>(&op)) {
            result *= matrix->mat;
        } else if (auto mult = std::get_if<ColorMultiplier>(&op)) {
            result.scale(mult->factors.x(), mult->factors.y(), mult->factors.z());
        } else {
            Q_UNREACHABLE();
        }
    }
    std::array<uint64_t, 12> data = {
        doubleToFixed(result(0, 0)), doubleToFixed(result(0, 1)), doubleToFixed(result(0, 2)), doubleToFixed(result(0, 3)), //
        doubleToFixed(result(1, 0)), doubleToFixed(result(1, 1)), doubleToFixed(result(1, 2)), doubleToFixed(result(1, 3)), //
        doubleToFixed(result(2, 0)), doubleToFixed(result(2, 1)), doubleToFixed(result(2, 2)), doubleToFixed(result(2, 3)), //
    };
    commit->addBlob(*m_prop, DrmBlob::create(m_prop->drmObject()->gpu(), data.data(), sizeof(uint64_t) * data.size()));
    if (m_bypass) {
        commit->addProperty(*m_bypass, 0);
    }
}

void Matrix3x4ColorOp::bypass(DrmAtomicCommit *commit)
{
    commit->addProperty(*m_bypass, 1);
}

UnknownColorOp::UnknownColorOp(DrmAbstractColorOp *next, DrmProperty *bypass)
    : DrmAbstractColorOp(next, Facet::Block{Facet::Block::Unknown, 0, bypass != nullptr, false}, "unknown")
    , m_bypass(bypass)
{
}

void UnknownColorOp::program(DrmAtomicCommit *commit, const std::deque<ColorOp::Operation> &operations)
{
    Q_UNREACHABLE();
}

void UnknownColorOp::bypass(DrmAtomicCommit *commit)
{
    commit->addProperty(*m_bypass, 1);
}

DrmLut3DColorOp::DrmLut3DColorOp(DrmAbstractColorOp *next, DrmProperty *value, DrmProperty *bypass, size_t size, DrmEnumProperty<Lut3DInterpolation> *interpolation)
    : DrmAbstractColorOp(next, Facet::Block{Facet::Block::Cube, 0, bypass != nullptr, true}, QStringLiteral("3D LUT"))
    , m_value(value)
    , m_bypass(bypass)
    , m_size(size)
    , m_interpolation(interpolation)
    , m_components(m_size * m_size * m_size)
{
}

void DrmLut3DColorOp::program(DrmAtomicCommit *commit, const std::deque<ColorOp::Operation> &operations)
{
    for (size_t r = 0; r < m_size; r++) {
        for (size_t g = 0; g < m_size; g++) {
            for (size_t b = 0; b < m_size; b++) {
                QVector3D output = QVector3D(r, g, b) / float(m_size - 1);
                for (const auto &op : operations) {
                    output = ColorOp::applyOperation(op, output);
                }
                const size_t index = b * m_size * m_size + g * m_size + r;
                m_components[index] = LutComponent32{
                    .red = uint32_t(std::round(std::clamp<double>(output.x(), 0.0, 1.0) * std::numeric_limits<uint32_t>::max())),
                    .green = uint32_t(std::round(std::clamp<double>(output.y(), 0.0, 1.0) * std::numeric_limits<uint32_t>::max())),
                    .blue = uint32_t(std::round(std::clamp<double>(output.z(), 0.0, 1.0) * std::numeric_limits<uint32_t>::max())),
                    .reserved = 0,
                };
            }
        }
    }
    commit->addBlob(*m_value, DrmBlob::create(m_value->drmObject()->gpu(), m_components.data(), m_components.size() * sizeof(LutComponent32)));
    if (m_interpolation) {
        commit->addEnum(*m_interpolation, Lut3DInterpolation::Tetrahedral);
    }
    if (m_bypass) {
        commit->addProperty(*m_bypass, 0);
    }
}

void DrmLut3DColorOp::bypass(DrmAtomicCommit *commit)
{
    commit->addProperty(*m_bypass, 1);
}

DrmMultiplier::DrmMultiplier(DrmAbstractColorOp *next, DrmProperty *value, DrmProperty *bypass)
    : DrmAbstractColorOp(next, Facet::Block{Facet::Block::Factor, 0, bypass != nullptr, false}, QStringLiteral("multiplier"))
    , m_value(value)
    , m_bypass(bypass)
{
}

static float commonScaling(const QMatrix4x4 &mat)
{
    return std::min({mat(0, 0), mat(1, 1), mat(2, 2)});
}

void DrmMultiplier::program(DrmAtomicCommit *commit, const std::deque<ColorOp::Operation> &operations)
{
    double factor = 1;
    // only the first op matters, output scaling should be ignored
    const auto &op = operations.front();
    if (const auto mult = std::get_if<ColorMultiplier>(&op)) {
        factor = mult->factors.x();
    } else if (const auto mat = std::get_if<ColorMatrix>(&op)) {
        factor = commonScaling(mat->mat);
    }
    commit->addProperty(*m_value, doubleToFixed(factor));
    if (m_bypass) {
        commit->addProperty(*m_bypass, 0);
    }
}

void DrmMultiplier::bypass(DrmAtomicCommit *commit)
{
    commit->addProperty(*m_bypass, 1);
}

// The kinds that the hardware offers, a bit for each. Both kinds of block have six.
template<typename Enum>
static uint32_t known(const DrmEnumProperty<Enum> &property)
{
    uint32_t bits = 0;
    for (int i = 0; i < 6; ++i) {
        bits |= property.hasEnum(Enum(i)) << i;
    }
    return bits;
}

DrmNamed1DLut::DrmNamed1DLut(DrmAbstractColorOp *next, DrmEnumProperty<Named1DLutType> *value, DrmProperty *bypass)
    : DrmAbstractColorOp(next, Facet::Block{Facet::Block::Curve, known(*value), bypass != nullptr, false}, QStringLiteral("1D curve"))
    , m_value(value)
    , m_bypass(bypass)
{
}

std::optional<Named1DLutType> DrmNamed1DLut::getType(const ColorOp::Operation &op) const
{
    if (const auto tf = std::get_if<ColorTransferFunction>(&op)) {
        switch (tf->tf.type) {
        case TransferFunction::sRGB:
            return Named1DLutType::sRGB;
        case TransferFunction::PerceptualQuantizer:
            return Named1DLutType::PQ_125;
        case TransferFunction::gamma22:
            return Named1DLutType::gamma22;
        default:
            return std::nullopt;
        }
    } else if (const auto invTf = std::get_if<InverseColorTransferFunction>(&op)) {
        switch (invTf->tf.type) {
        case TransferFunction::sRGB:
            return Named1DLutType::sRGB_Inverse;
        case TransferFunction::PerceptualQuantizer:
            return Named1DLutType::PQ_125_Inverse;
        case TransferFunction::gamma22:
            return Named1DLutType::gamma22_Inverse;
        default:
            return std::nullopt;
        }
    } else {
        return std::nullopt;
    }
}

void DrmNamed1DLut::program(DrmAtomicCommit *commit, const std::deque<ColorOp::Operation> &operations)
{
    // there may be the input / output scaling matrix in here, ignore it
    const auto curve = std::ranges::find_if(operations, [](const ColorOp::Operation &op) {
        return std::holds_alternative<ColorTransferFunction>(op)
            || std::holds_alternative<InverseColorTransferFunction>(op);
    });
    Q_ASSERT(curve != operations.end());
    commit->addEnum(*m_value, *getType(*curve));
    if (m_bypass) {
        commit->addProperty(*m_bypass, 0);
    }
}

void DrmNamed1DLut::bypass(DrmAtomicCommit *commit)
{
    commit->addProperty(*m_bypass, 1);
}

FixedMatrix::FixedMatrix(DrmAbstractColorOp *next, DrmEnumProperty<FixedMatrixType> *value, DrmProperty *bypass)
    : DrmAbstractColorOp(next, Facet::Block{Facet::Block::Yuv, known(*value), bypass != nullptr, false}, QStringLiteral("Fixed Matrix"))
    , m_value(value)
    , m_bypass(bypass)
{
}

static std::optional<FixedMatrixType> yuvToFixed(YUVMatrixCoefficients coefficients, EncodingRange range)
{
    switch (coefficients) {
    case YUVMatrixCoefficients::Identity:
        return std::nullopt;
    case YUVMatrixCoefficients::BT601:
        return range == EncodingRange::Limited ? FixedMatrixType::YCbCr601Limited : FixedMatrixType::YCbCr601Full;
    case YUVMatrixCoefficients::BT709:
        return range == EncodingRange::Limited ? FixedMatrixType::YCbCr709Limited : FixedMatrixType::YCbCr709Full;
    case YUVMatrixCoefficients::BT2020:
        return range == EncodingRange::Limited ? FixedMatrixType::YCbCr2020Limited : FixedMatrixType::YCbCr2020Full;
    }
    Q_UNREACHABLE();
}

void FixedMatrix::program(DrmAtomicCommit *commit, const std::deque<ColorOp::Operation> &operations)
{
    Q_ASSERT(operations.size() == 1);
    const auto &yuv = std::get<ColorYuvConversion>(operations[0]);
    commit->addEnum(*m_value, *yuvToFixed(yuv.m_coefficients, yuv.m_range));
    if (m_bypass) {
        commit->addProperty(*m_bypass, 0);
    }
}

void FixedMatrix::bypass(DrmAtomicCommit *commit)
{
    commit->addProperty(*m_bypass, 1);
}

DrmColorOp::DrmColorOp(DrmGpu *gpu, uint32_t objectId)
    : DrmObject(gpu, objectId, DRM_MODE_OBJECT_ANY)
    , m_next(this, QByteArrayLiteral("NEXT"))
    , m_type(this, QByteArrayLiteral("TYPE"), {
                                                  QByteArrayLiteral("1D LUT"),
                                                  QByteArrayLiteral("3x4 Matrix"),
                                                  QByteArrayLiteral("3D LUT"),
                                                  QByteArrayLiteral("Multiplier"),
                                                  QByteArrayLiteral("1D Curve"),
                                                  QByteArrayLiteral("Fixed Matrix"),
                                              })
    , m_data(this, QByteArrayLiteral("DATA"))
    , m_size(this, QByteArrayLiteral("SIZE"))
    , m_bypass(this, QByteArrayLiteral("BYPASS"))
    , m_multiplier(this, QByteArrayLiteral("MULTIPLIER"))
    , m_1dNamedLutType(this, QByteArrayLiteral("CURVE_1D_TYPE"), {
                                                                     QByteArrayLiteral("sRGB EOTF"),
                                                                     QByteArrayLiteral("sRGB Inverse EOTF"),
                                                                     QByteArrayLiteral("PQ 125 EOTF"),
                                                                     QByteArrayLiteral("PQ 125 Inverse EOTF"),
                                                                     QByteArrayLiteral("Gamma 2.2"),
                                                                     QByteArrayLiteral("Gamma 2.2 Inverse"),
                                                                 })
    , m_lut1dInterpolation(this, QByteArrayLiteral("LUT1D_INTERPOLATION"), {QByteArrayLiteral("Linear")})
    , m_lut3dInterpolation(this, QByteArrayLiteral("LUT3D_INTERPOLATION"), {QByteArrayLiteral("Tetrahedral")})
    , m_fixedMatrixType(this, QByteArrayLiteral("FIXED_MATRIX_TYPE"), {
                                                                          QByteArrayLiteral("YCbCr 601 Full to RGB"),
                                                                          QByteArrayLiteral("YCbCr 601 Limited to RGB"),
                                                                          QByteArrayLiteral("YCbCr 709 Full to RGB"),
                                                                          QByteArrayLiteral("YCbCr 709 Limited to RGB"),
                                                                          QByteArrayLiteral("YCbCr 2020 NC Full to RGB"),
                                                                          QByteArrayLiteral("YCbCr 2020 NC Limited to RGB"),
                                                                      })
{
}

bool DrmColorOp::init()
{
    return updateProperties();
}

DrmAbstractColorOp *DrmColorOp::colorOp() const
{
    return m_op.get();
}

void DrmColorOp::disable(DrmAtomicCommit *commit)
{
    Q_UNREACHABLE();
}

bool DrmColorOp::updateProperties()
{
    DrmPropertyList props = queryProperties();
    m_next.update(props);
    m_type.update(props);
    m_data.update(props);
    m_size.update(props);
    m_bypass.update(props);
    m_multiplier.update(props);
    m_1dNamedLutType.update(props);
    m_lut1dInterpolation.update(props);
    m_lut3dInterpolation.update(props);
    m_fixedMatrixType.update(props);

    if (!m_type.isValid()) {
        return false;
    }
    if (m_next.value() != 0) {
        if (!m_nextOp) {
            m_nextOp = std::make_unique<DrmColorOp>(gpu(), m_next.value());
            if (!m_nextOp->init()) {
                return false;
            }
        } else if (!m_nextOp->updateProperties()) {
            return false;
        }
    }

    if (m_op) {
        return true;
    }
    const auto next = m_nextOp ? m_nextOp->colorOp() : nullptr;
    const auto bypassProp = m_bypass.isValid() ? &m_bypass : nullptr;
    if (!m_type.hasEnumForValue(m_type.value())) {
        // we don't know this color operation type (yet)
        // but we have a bypass, so it's fine
        m_op = std::make_unique<UnknownColorOp>(next, bypassProp);
        qCDebug(KWIN_DRM, "skipping unknown color op %lu", m_type.value());
        return true;
    }
    switch (m_type.enumValue()) {
    case Type::Lut1D:
        if (!m_size.isValid() || !m_size.value()) {
            qCWarning(KWIN_DRM, "skipping 1D lut with invalid size property");
            m_op = std::make_unique<UnknownColorOp>(next, bypassProp);
            return true;
        }
        m_op = std::make_unique<DrmLutColorOp32>(next, &m_data, &m_lut1dInterpolation, m_size.value(), bypassProp);
        return true;
    case Type::Matrix3x4:
        m_op = std::make_unique<Matrix3x4ColorOp>(next, &m_data, bypassProp);
        return true;
    case Type::Lut3D: {
        if (!m_size.isValid() || !m_size.value()) {
            qCDebug(KWIN_DRM, "skipping 3D lut with invalid mode index, mode blob or exclusively unsupported modes");
            m_op = std::make_unique<UnknownColorOp>(next, bypassProp);
            return true;
        }
        m_op = std::make_unique<DrmLut3DColorOp>(next, &m_data, bypassProp, m_size.value(), &m_lut3dInterpolation);
        return true;
    }
    case Type::Multiplier:
        if (!m_multiplier.isValid()) {
            qCWarning(KWIN_DRM, "Skipping multiplier with invalid multiplier property");
            m_op = std::make_unique<UnknownColorOp>(next, bypassProp);
            return true;
        }
        m_op = std::make_unique<DrmMultiplier>(next, &m_multiplier, bypassProp);
        return true;
    case Type::NamedLut1D:
        if (!m_1dNamedLutType.isValid()) {
            qCWarning(KWIN_DRM, "Skipping 1D lut with invalid type property");
            m_op = std::make_unique<UnknownColorOp>(next, bypassProp);
            return true;
        }
        m_op = std::make_unique<DrmNamed1DLut>(next, &m_1dNamedLutType, bypassProp);
        return true;
    case Type::FixedMatrix:
        if (!m_fixedMatrixType.isValid()) {
            qCWarning(KWIN_DRM, "Skipping fixed matrix with invalid type property");
            m_op = std::make_unique<UnknownColorOp>(next, bypassProp);
            return true;
        }
        m_op = std::make_unique<FixedMatrix>(next, &m_fixedMatrixType, bypassProp);
        return true;
    }
    Q_UNREACHABLE();
}

}
