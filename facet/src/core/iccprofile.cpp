/*
    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "iccprofile.h"
#include "colorlut3d.h"
#include "colorpipelinestage.h"
#include "colortransformation.h"
#include "facet/profile.h"
#include "utils/common.h"

#include <KLocalizedString>
#include <QFileInfo>
#include <QScopeGuard>
#include <lcms2.h>

namespace KWin
{

static cmsTagSignature stringToSignature(std::string_view str)
{
    return cmsTagSignature((uint32_t(str[3]) << 0) | (uint32_t(str[2]) << 8) | (uint32_t(str[1]) << 16) | (uint32_t(str[0]) << 24));
}

static const Colorimetry CIEXYZD50 = Colorimetry{
    XYZ{1.0, 0.0, 0.0},
    XYZ{0.0, 1.0, 0.0},
    XYZ{0.0, 0.0, 1.0},
    XYZ(0.9642, 1.0, 0.8249),
};

const ColorDescription IccProfile::s_connectionSpace = ColorDescription(CIEXYZD50, TransferFunction(TransferFunction::linear, 0, 1), 1, 0, 1, 1);

IccProfile::IccProfile(cmsHPROFILE handle, const Colorimetry &colorimetry,
                       std::optional<ColorPipeline> &&bToA0Tag, std::optional<ColorPipeline> &&bToA1Tag,
                       const std::shared_ptr<ColorTransformation> &inverseEOTF,
                       const QMatrix4x4 &xyzMatrix, const std::shared_ptr<ColorTransformation> &vcgt,
                       std::optional<double> relativeBlackPoint, std::optional<double> maxFALL, std::optional<double> maxCLL)
    : m_handle(handle)
    , m_colorimetry(colorimetry)
    , m_bToA0Tag(std::move(bToA0Tag))
    , m_bToA1Tag(std::move(bToA1Tag))
    , m_inverseEOTF(inverseEOTF)
    , m_xyzMatrix(xyzMatrix)
    , m_vcgt(vcgt)
    , m_relativeBlackPoint(relativeBlackPoint)
    , m_maxFALL(maxFALL)
    , m_maxCLL(maxCLL)
    , m_hasMHC2(cmsIsTag(m_handle, stringToSignature("MHC2")))
{
}

IccProfile::~IccProfile()
{
    cmsCloseProfile(m_handle);
}

std::optional<double> IccProfile::relativeBlackPoint() const
{
    return m_relativeBlackPoint;
}

std::optional<double> IccProfile::maxFALL() const
{
    return m_maxFALL;
}

std::optional<double> IccProfile::maxCLL() const
{
    return m_maxCLL;
}

const Colorimetry &IccProfile::colorimetry() const
{
    return m_colorimetry;
}

std::shared_ptr<ColorTransformation> IccProfile::inverseTransferFunction() const
{
    return m_inverseEOTF;
}

std::shared_ptr<ColorTransformation> IccProfile::vcgt() const
{
    return m_vcgt;
}

const QMatrix4x4 &IccProfile::mhc2Matrix() const
{
    return m_xyzMatrix;
}

bool IccProfile::hasMHC2Tag() const
{
    return m_hasMHC2;
}

const ColorPipeline *IccProfile::BToATag(RenderingIntent intent) const
{
    switch (intent) {
    case RenderingIntent::Perceptual:
        return m_bToA0Tag ? &*m_bToA0Tag : nullptr;
    case RenderingIntent::RelativeColorimetric:
        // these two are different from relative colorimetric
        // but that has to be handled before the tag is applied
    case RenderingIntent::RelativeColorimetricWithBPC:
    case RenderingIntent::AbsoluteColorimetricNoAdaptation:
        if (m_bToA1Tag) {
            return &*m_bToA1Tag;
        } else if (m_bToA0Tag) {
            return &*m_bToA0Tag;
        } else {
            return nullptr;
        }
    }
    Q_UNREACHABLE();
}

static std::vector<uint8_t> readTagRaw(cmsHPROFILE profile, cmsTagSignature tag)
{
    const auto numBytes = cmsReadRawTag(profile, tag, nullptr, 0);
    std::vector<uint8_t> data(numBytes);
    cmsReadRawTag(profile, tag, data.data(), numBytes);
    return data;
}

static QMatrix4x4 matrix(const std::array<float, 16> &columns)
{
    QMatrix4x4 ret(Qt::Uninitialized);
    std::ranges::copy(columns, ret.data());
    return ret;
}

static std::optional<ColorPipeline> parseBToATag(cmsHPROFILE profile, cmsTagSignature tag)
{
    cmsPipeline *bToAPipeline = static_cast<cmsPipeline *>(cmsReadTag(profile, tag));
    if (!bToAPipeline) {
        return std::nullopt;
    }
    ColorPipeline ret;
    // ICC profiles assume you're working in their encoding of XYZ
    // this multiplier converts from our [0, 1] encoding to the ICC one
    ret.addMultiplier(65536.0 / (2 * 65535.0));
    auto data = readTagRaw(profile, tag);
    Facet::ProfileTable table{};
    if (!Facet::facet_profile_table(data.data(), data.size(), table)) {
        qCWarning(KWIN_CORE) << "ICC profile tag is too small or of an unknown type" << data.size() << QByteArrayView(data).first(std::min<size_t>(data.size(), 4));
        return std::nullopt;
    }
    for (auto stage = cmsPipelineGetPtrToFirstStage(bToAPipeline); stage != nullptr; stage = cmsStageNext(stage)) {
        switch (const cmsStageSignature stageType = cmsStageType(stage)) {
        case cmsStageSignature::cmsSigCurveSetElemType: {
            // TODO read the actual functions and apply them in the shader instead
            // of using LUTs for more accuracy
            std::vector<std::unique_ptr<ColorPipelineStage>> stages;
            stages.push_back(std::make_unique<ColorPipelineStage>(cmsStageDup(stage)));
            auto transformation = std::make_shared<ColorTransformation>(std::move(stages));
            ret.add(ColorOp{
                .input = ValueRange(),
                .operation = transformation,
                .output = ValueRange(),
            });
        } break;
        case cmsStageSignature::cmsSigMatrixElemType: {
            if (!table.hasMatrix) {
                qCWarning(KWIN_CORE, "matrix offset points to invalid position");
                return std::nullopt;
            }
            ret.add(ColorOp{
                .input = ValueRange{},
                .operation = ColorMatrix(matrix(table.matrix)),
                .output = ValueRange{},
            });
        }; break;
        case cmsStageSignature::cmsSigCLutElemType: {
            if (!table.hasSize) {
                qCWarning(KWIN_CORE, "CLut offset points to invalid position");
                return std::nullopt;
            }
            const auto [x, y, z] = table.size;
            std::vector<std::unique_ptr<ColorPipelineStage>> stages;
            stages.push_back(std::make_unique<ColorPipelineStage>(cmsStageDup(stage)));
            ret.add(ColorOp{
                .input = ValueRange{},
                .operation = std::make_shared<ColorLUT3D>(std::make_unique<ColorTransformation>(std::move(stages)), x, y, z),
                .output = ValueRange{},
            });
        } break;
        default:
            qCWarning(KWIN_CORE, "unknown stage type %u", stageType);
            return std::nullopt;
        }
    }
    return ret;
}

static constexpr size_t trcSize = Facet::profileSteps;

/**
 * NOTE this is different from cmsReverseToneCurve, which does not handle
 *      100% segments at the end in the way we require
 */
static cmsToneCurve *inverseToneCurve(cmsToneCurve *curve)
{
    if (!cmsIsToneCurveMonotonic(curve) || cmsIsToneCurveDescending(curve)) {
        return nullptr;
    }
    const auto values = std::make_unique<std::array<uint16_t, 65536>>();
    for (size_t i = 0; i < values->size(); i++) {
        (*values)[i] = cmsEvalToneCurve16(curve, i);
    }
    std::array<uint16_t, trcSize> inverted;
    return Facet::facet_profile_invert(*values, inverted) ? cmsBuildTabulatedToneCurve16(nullptr, inverted.size(), inverted.data()) : nullptr;
}

static std::shared_ptr<ColorTransformation> toTransformation(const std::array<cmsToneCurve *, 3> &curves)
{
    std::vector<std::unique_ptr<ColorPipelineStage>> stages;
    stages.push_back(std::make_unique<ColorPipelineStage>(cmsStageAllocToneCurves(nullptr, curves.size(), curves.data())));
    for (auto curve : curves) {
        cmsFreeToneCurve(curve);
    }
    return std::make_shared<ColorTransformation>(std::move(stages));
}

static constexpr XYZ D50{
    .X = 0.9642,
    .Y = 1.0,
    .Z = 0.8249,
};

std::expected<std::unique_ptr<IccProfile>, QString> IccProfile::load(const QString &path)
{
    if (path.isEmpty()) {
        return nullptr;
    }
    cmsHPROFILE handle = cmsOpenProfileFromFile(path.toUtf8(), "r");
    if (!handle) {
        if (QFileInfo::exists(path)) {
            return std::unexpected(i18n("Failed to open ICC profile \"%1\"", path));
        } else {
            return std::unexpected(i18n("ICC profile \"%1\" doesn't exist", path));
        }
    }
    // It keeps the file open, also if it turns out to be useless.
    auto closing = qScopeGuard([handle] {
        cmsCloseProfile(handle);
    });
    if (cmsGetDeviceClass(handle) != cmsSigDisplayClass) {
        return std::unexpected(i18n("ICC profile \"%1\" is not usable for displays", path));
    }
    if (cmsGetPCS(handle) != cmsColorSpaceSignature::cmsSigXYZData) {
        return std::unexpected(i18n("ICC profile \"%1\" has unsupported connection space, only XYZ is supported", path));
    }
    if (cmsGetColorSpace(handle) != cmsColorSpaceSignature::cmsSigRgbData) {
        return std::unexpected(i18n("ICC profile \"%1\" is broken, input/output color space isn't RGB", path));
    }

    std::shared_ptr<ColorTransformation> vcgt;
    cmsToneCurve **vcgtTag = static_cast<cmsToneCurve **>(cmsReadTag(handle, cmsSigVcgtTag));
    if (vcgtTag && vcgtTag[0]) {
        std::vector<std::unique_ptr<ColorPipelineStage>> stages;
        stages.push_back(std::make_unique<ColorPipelineStage>(cmsStageAllocToneCurves(nullptr, 3, vcgtTag)));
        vcgt = std::make_shared<ColorTransformation>(std::move(stages));
    }

    const cmsCIEXYZ *whitepoint = static_cast<cmsCIEXYZ *>(cmsReadTag(handle, cmsSigMediaWhitePointTag));
    if (!whitepoint) {
        return std::unexpected(i18n("ICC profile \"%1\" is broken, it has no whitepoint", path));
    }
    if (whitepoint->Y == 0) {
        return std::unexpected(i18n("ICC profile \"%1\" is broken, its whitepoint is invalid", path));
    }

    Colorimetry colorimetry = Colorimetry::BT709;
    XYZ white = XYZ{whitepoint->X, whitepoint->Y, whitepoint->Z};
    std::optional<QMatrix4x4> chromaticAdaptationMatrix;
    if (cmsIsTag(handle, cmsSigChromaticAdaptationTag)) {
        // the chromatic adaptation tag is a 3x3 matrix that converts from the actual whitepoint to D50
        const auto data = readTagRaw(handle, cmsSigChromaticAdaptationTag);
        std::array<float, 16> toD50;
        if (!Facet::facet_profile_adaptation(data.data(), data.size(), toD50.data())) {
            return std::unexpected(i18n("ICC profile \"%1\" is broken, parsing chromatic adaptation matrix failed", path));
        }
        bool invertable = false;
        chromaticAdaptationMatrix = matrix(toD50).inverted(&invertable);
        if (!invertable) {
            return std::unexpected(i18n("ICC profile \"%1\" is broken, inverting chromatic adaptation matrix failed", path));
        }
        white = XYZ::fromVector(*chromaticAdaptationMatrix * D50.asVector());
    }
    if (cmsCIExyYTRIPLE *chrmTag = static_cast<cmsCIExyYTRIPLE *>(cmsReadTag(handle, cmsSigChromaticityTag))) {
        const xy red{chrmTag->Red.x, chrmTag->Red.y};
        const xy green{chrmTag->Green.x, chrmTag->Green.y};
        const xy blue{chrmTag->Blue.x, chrmTag->Blue.y};
        if (!Colorimetry::isValid(red, green, blue, white.toxy())) {
            return std::unexpected(i18n("ICC profile \"%1\" is broken, its primaries are invalid", path));
        }
        colorimetry = Colorimetry{red, green, blue, white.toxy()};
    } else {
        const cmsCIEXYZ *r = static_cast<cmsCIEXYZ *>(cmsReadTag(handle, cmsSigRedColorantTag));
        const cmsCIEXYZ *g = static_cast<cmsCIEXYZ *>(cmsReadTag(handle, cmsSigGreenColorantTag));
        const cmsCIEXYZ *b = static_cast<cmsCIEXYZ *>(cmsReadTag(handle, cmsSigBlueColorantTag));
        if (!r || !g || !b) {
            return std::unexpected(i18n("ICC profile \"%1\" is broken, it has no primaries", path));
        }
        XYZ red, green, blue;
        if (chromaticAdaptationMatrix) {
            red = XYZ::fromVector(*chromaticAdaptationMatrix * QVector3D(r->X, r->Y, r->Z));
            green = XYZ::fromVector(*chromaticAdaptationMatrix * QVector3D(g->X, g->Y, g->Z));
            blue = XYZ::fromVector(*chromaticAdaptationMatrix * QVector3D(b->X, b->Y, b->Z));
        } else {
            // if the chromatic adaptation tag isn't available, fall back to using the media whitepoint instead
            cmsCIEXYZ adaptedR{};
            cmsCIEXYZ adaptedG{};
            cmsCIEXYZ adaptedB{};
            bool success = cmsAdaptToIlluminant(&adaptedR, cmsD50_XYZ(), whitepoint, r);
            success &= cmsAdaptToIlluminant(&adaptedG, cmsD50_XYZ(), whitepoint, g);
            success &= cmsAdaptToIlluminant(&adaptedB, cmsD50_XYZ(), whitepoint, b);
            if (!success) {
                return std::unexpected(i18n("ICC profile \"%1\" is broken, couldn't calculate its primaries", path));
            }
            red = XYZ(adaptedR.X, adaptedR.Y, adaptedR.Z);
            green = XYZ(adaptedG.X, adaptedG.Y, adaptedG.Z);
            blue = XYZ(adaptedB.X, adaptedB.Y, adaptedB.Z);
        }
        if (red.Y == 0 || green.Y == 0 || blue.Y == 0 || !Colorimetry::isValid(red.toxy(), green.toxy(), blue.toxy(), white.toxy())) {
            return std::unexpected(i18n("ICC profile \"%1\" is broken, its primaries are invalid", path));
        }
        colorimetry = Colorimetry{red.toxy(), green.toxy(), blue.toxy(), white.toxy()};
    }

    std::optional<double> maxFALL;
    if (cmsCIEXYZ *luminance = static_cast<cmsCIEXYZ *>(cmsReadTag(handle, cmsSigLuminanceTag))) {
        // for some reason, lcms exposes the luminance as a XYZ triple...
        // only Y is non-zero, and it's the brightness in nits
        maxFALL = luminance->Y;
    }
    std::optional<double> relativeBlackPoint;
    cmsCIEXYZ blackPoint;
    if (cmsDetectDestinationBlackPoint(&blackPoint, handle, INTENT_RELATIVE_COLORIMETRIC, 0)) {
        relativeBlackPoint = blackPoint.Y;
    }

    if (cmsIsTag(handle, cmsSigBToD1Tag) && !cmsIsTag(handle, cmsSigBToA1Tag) && !cmsIsTag(handle, cmsSigBToA0Tag)) {
        return std::unexpected(i18n("ICC profile \"%1\" with only BToD tags isn't supported", path));
    }
    std::optional<ColorPipeline> bToA0;
    std::optional<ColorPipeline> bToA1;
    if (cmsIsTag(handle, cmsSigBToA0Tag)) {
        bToA0 = parseBToATag(handle, cmsSigBToA0Tag);
    }
    if (cmsIsTag(handle, cmsSigBToA1Tag)) {
        bToA1 = parseBToATag(handle, cmsSigBToA1Tag);
    }
    std::array<cmsToneCurve *, 3> toneCurves;
    if (bToA0 || bToA1) {
        // the TRC tags are often nonsense when the BToA tag exists, so this estimates the
        // inverse transfer function by doing a grayscale transform on the BToA tag instead
        const QMatrix4x4 toXYZD50 = Colorimetry::chromaticAdaptationMatrix(white, D50) * colorimetry.toXYZ();
        ColorPipeline pipeline;
        pipeline.addMatrix(toXYZD50, ValueRange{}, ColorspaceType::AnyNonRGB);
        pipeline.add(bToA1 ? *bToA1 : *bToA0);
        std::array<float, trcSize> red;
        std::array<float, trcSize> green;
        std::array<float, trcSize> blue;
        for (size_t i = 0; i < trcSize; i++) {
            const float relativeI = i / float(trcSize - 1);
            const QVector3D result = pipeline.evaluate(QVector3D{relativeI, relativeI, relativeI});
            red[i] = result.x();
            green[i] = result.y();
            blue[i] = result.z();
        }
        toneCurves = {
            cmsBuildTabulatedToneCurveFloat(nullptr, trcSize, red.data()),
            cmsBuildTabulatedToneCurveFloat(nullptr, trcSize, green.data()),
            cmsBuildTabulatedToneCurveFloat(nullptr, trcSize, blue.data()),
        };
    } else {
        cmsToneCurve *r = static_cast<cmsToneCurve *>(cmsReadTag(handle, cmsSigRedTRCTag));
        cmsToneCurve *g = static_cast<cmsToneCurve *>(cmsReadTag(handle, cmsSigGreenTRCTag));
        cmsToneCurve *b = static_cast<cmsToneCurve *>(cmsReadTag(handle, cmsSigBlueTRCTag));
        if (!r || !g || !b) {
            return std::unexpected(i18n("Color profile is missing TRC tags"));
        }

        toneCurves = {inverseToneCurve(r), inverseToneCurve(g), inverseToneCurve(b)};
        if (std::ranges::contains(toneCurves, nullptr)) {
            std::ranges::for_each(toneCurves, cmsFreeToneCurve);
            return std::unexpected(i18n("Couldn't invert tone curves of ICC profile \"%1\"", qPrintable(path)));
        }
    }
    const auto inverseEOTF = toTransformation(toneCurves);

    QMatrix4x4 xyzMatrix;
    std::optional<double> maxCLL = maxFALL;
    // see https://learn.microsoft.com/en-us/windows/win32/wcs/display-calibration-mhc
    // for documentation of the tag
    // NOTE that cmsTagSignature::cmsSigMHC2Tag isn't used here, because that requires
    // newer LCMS
    const cmsTagSignature mhc2Signature = stringToSignature("MHC2");
    const auto mhc2 = cmsIsTag(handle, mhc2Signature) ? readTagRaw(handle, mhc2Signature) : std::vector<uint8_t>();
    if (Facet::ProfileCalibration calibration{}; Facet::facet_profile_calibration(mhc2.data(), mhc2.size(), calibration)) {
        if (calibration.brightest != 0) {
            maxCLL = calibration.brightest;
        }
        if (calibration.darkest != 0 && maxFALL.has_value()) {
            relativeBlackPoint = calibration.darkest / *maxFALL;
        }
        if (calibration.curveLen > 0) {
            std::array<cmsToneCurve *, 3> curves;
            std::vector<float> values(calibration.curveLen);
            for (uint32_t channel = 0; channel < curves.size(); channel++) {
                Facet::facet_profile_calibration_curve(mhc2.data(), mhc2.size(), channel, values.data());
                curves[channel] = cmsBuildTabulatedToneCurveFloat(nullptr, values.size(), values.data());
            }
            vcgt = toTransformation(curves);
        }
        // NOTE that this matrix is usually used for bad hacks Windows needs
        // like "sRGB clamping", which are completely unnecessary with KWin.
        // Maybe warn the user about this in KScreen?
        if (calibration.hasMatrix) {
            xyzMatrix = matrix(calibration.matrix);
        }
    } else if (!mhc2.empty()) {
        qCWarning(KWIN_CORE, "Parsing MHC2 tag failed");
    }

    closing.dismiss();
    return std::make_unique<IccProfile>(handle, colorimetry, std::move(bToA0), std::move(bToA1), inverseEOTF, xyzMatrix, vcgt, relativeBlackPoint, maxFALL, maxCLL);
}

}
