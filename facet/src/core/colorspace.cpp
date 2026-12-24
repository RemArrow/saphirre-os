/*
    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

// The calculations are in Rust, in rust/color. What is left here holds the values and knows the Qt types.

#include "colorspace.h"

#include "facet/color.h"

#include <QtAssert>

namespace KWin
{

template<typename Function, typename... Arguments>
static QMatrix4x4 matrix(Function function, Arguments &&...arguments)
{
    QMatrix4x4 ret(Qt::Uninitialized);
    function(std::forward<Arguments>(arguments)..., ret.data());
    return ret;
}

static Facet::Primaries primaries(const Colorimetry &colorimetry)
{
    return Facet::Primaries{colorimetry.red(), colorimetry.green(), colorimetry.blue(), colorimetry.white()};
}

static Colorimetry fromPrimaries(const Facet::Primaries &primaries)
{
    return Colorimetry(primaries.red, primaries.green, primaries.blue, primaries.white);
}

XYZ xy::toXYZ() const
{
    return xyY{x, y, 1.0}.toXYZ();
}

QVector2D xy::asVector() const
{
    return QVector2D(x, y);
}

bool xy::operator==(const xy &other) const
{
    return qFuzzyCompare(x, other.x)
        && qFuzzyCompare(y, other.y);
}

XYZ xyY::toXYZ() const
{
    return Facet::facet_xyy_to_xyz(*this);
}

bool xyY::operator==(const xyY &other) const
{
    return qFuzzyCompare(x, other.x)
        && qFuzzyCompare(y, other.y)
        && qFuzzyCompare(Y, other.Y);
}

xyY XYZ::toxyY() const
{
    return Facet::facet_xyz_to_xyy(*this);
}

xy XYZ::toxy() const
{
    const xyY color = toxyY();
    return xy{color.x, color.y};
}

XYZ XYZ::operator*(double factor) const
{
    return XYZ{
        .X = X * factor,
        .Y = Y * factor,
        .Z = Z * factor,
    };
}

XYZ XYZ::operator/(double divisor) const
{
    return XYZ{
        .X = X / divisor,
        .Y = Y / divisor,
        .Z = Z / divisor,
    };
}

XYZ XYZ::operator+(const XYZ &other) const
{
    return XYZ{
        .X = X + other.X,
        .Y = Y + other.Y,
        .Z = Z + other.Z,
    };
}

QVector3D XYZ::asVector() const
{
    return QVector3D(X, Y, Z);
}

XYZ XYZ::fromVector(const QVector3D &vector)
{
    return XYZ{
        .X = vector.x(),
        .Y = vector.y(),
        .Z = vector.z(),
    };
}

bool XYZ::operator==(const XYZ &other) const
{
    return qFuzzyCompare(X, other.X)
        && qFuzzyCompare(Y, other.Y)
        && qFuzzyCompare(Z, other.Z);
}

QMatrix4x4 Colorimetry::chromaticAdaptationMatrix(XYZ sourceWhitepoint, XYZ destinationWhitepoint)
{
    return matrix(Facet::facet_chromatic_adaptation, sourceWhitepoint, destinationWhitepoint);
}

QMatrix4x4 Colorimetry::calculateToXYZMatrix(XYZ red, XYZ green, XYZ blue, XYZ white)
{
    return matrix(Facet::facet_colorimetry_to_xyz, Facet::Primaries{red, green, blue, white});
}

Colorimetry Colorimetry::interpolateGamutTo(const Colorimetry &one, double factor) const
{
    return fromPrimaries(Facet::facet_colorimetry_towards(primaries(*this), primaries(one), factor));
}

bool Colorimetry::isValid(xy red, xy green, xy blue, xy white)
{
    return Facet::facet_colorimetry_is_valid(red, green, blue, white);
}

bool Colorimetry::isReal(xy red, xy green, xy blue, xy white)
{
    return Facet::facet_colorimetry_is_real(red, green, blue, white);
}

Colorimetry::Colorimetry(XYZ red, XYZ green, XYZ blue, XYZ white)
    : m_red(red)
    , m_green(green)
    , m_blue(blue)
    , m_white(white)
    , m_toXYZ(matrix(Facet::facet_colorimetry_to_xyz, primaries(*this)))
    , m_fromXYZ(matrix(Facet::facet_colorimetry_from_xyz, primaries(*this)))
{
}

Colorimetry::Colorimetry(xyY red, xyY green, xyY blue, xyY white)
    : Colorimetry(red.toXYZ(), green.toXYZ(), blue.toXYZ(), white.toXYZ())
{
}

Colorimetry::Colorimetry(xy red, xy green, xy blue, xy white)
    : Colorimetry(fromPrimaries(Facet::facet_colorimetry_from_chromaticities(red, green, blue, white)))
{
}

const QMatrix4x4 &Colorimetry::toXYZ() const
{
    return m_toXYZ;
}

const QMatrix4x4 &Colorimetry::fromXYZ() const
{
    return m_fromXYZ;
}

QMatrix4x4 Colorimetry::toLMS() const
{
    return matrix(Facet::facet_colorimetry_to_lms, primaries(*this));
}

QMatrix4x4 Colorimetry::fromLMS() const
{
    return matrix(Facet::facet_colorimetry_from_lms, primaries(*this));
}

Colorimetry Colorimetry::adaptedTo(xyY newWhitepoint) const
{
    return fromPrimaries(Facet::facet_colorimetry_adapted_to(primaries(*this), newWhitepoint));
}

Colorimetry Colorimetry::withWhitepoint(xyY newWhitePoint) const
{
    return fromPrimaries(Facet::facet_colorimetry_with_white(primaries(*this), newWhitePoint));
}

QMatrix4x4 Colorimetry::relativeColorimetricTo(const Colorimetry &other) const
{
    return matrix(Facet::facet_colorimetry_relative_to, primaries(*this), primaries(other));
}

QMatrix4x4 Colorimetry::absoluteColorimetricTo(const Colorimetry &other) const
{
    return matrix(Facet::facet_colorimetry_absolute_to, primaries(*this), primaries(other));
}

bool Colorimetry::operator==(const Colorimetry &other) const
{
    return red() == other.red() && green() == other.green() && blue() == other.blue() && white() == other.white();
}

const XYZ &Colorimetry::red() const
{
    return m_red;
}

const XYZ &Colorimetry::green() const
{
    return m_green;
}

const XYZ &Colorimetry::blue() const
{
    return m_blue;
}

const XYZ &Colorimetry::white() const
{
    return m_white;
}

const Colorimetry Colorimetry::BT709 = Colorimetry{
    xy{0.64, 0.33},
    xy{0.30, 0.60},
    xy{0.15, 0.06},
    xy{0.3127, 0.3290},
};
const Colorimetry Colorimetry::PAL_M = Colorimetry{
    xy{0.67, 0.33},
    xy{0.21, 0.71},
    xy{0.14, 0.08},
    xy{0.310, 0.316},
};
const Colorimetry Colorimetry::PAL = Colorimetry{
    xy{0.640, 0.330},
    xy{0.290, 0.600},
    xy{0.150, 0.060},
    xy{0.3127, 0.3290},
};
const Colorimetry Colorimetry::NTSC = Colorimetry{
    xy{0.630, 0.340},
    xy{0.310, 0.595},
    xy{0.155, 0.070},
    xy{0.3127, 0.3290},
};
const Colorimetry Colorimetry::GenericFilm = Colorimetry{
    xy{0.681, 0.319},
    xy{0.243, 0.692},
    xy{0.145, 0.049},
    xy{0.310, 0.316},
};
const Colorimetry Colorimetry::BT2020 = Colorimetry{
    xy{0.708, 0.292},
    xy{0.170, 0.797},
    xy{0.131, 0.046},
    xy{0.3127, 0.3290},
};
const Colorimetry Colorimetry::CIEXYZ = Colorimetry{
    XYZ{1.0, 0.0, 0.0},
    XYZ{0.0, 1.0, 0.0},
    XYZ{0.0, 0.0, 1.0},
    xy{1.0 / 3.0, 1.0 / 3.0}.toXYZ(),
};
const Colorimetry Colorimetry::DCIP3 = Colorimetry{
    xy{0.680, 0.320},
    xy{0.265, 0.690},
    xy{0.150, 0.060},
    xy{0.314, 0.351},
};
const Colorimetry Colorimetry::DisplayP3 = Colorimetry{
    xy{0.680, 0.320},
    xy{0.265, 0.690},
    xy{0.150, 0.060},
    xy{0.3127, 0.3290},
};
const Colorimetry Colorimetry::AdobeRGB = Colorimetry{
    xy{0.6400, 0.3300},
    xy{0.2100, 0.7100},
    xy{0.1500, 0.0600},
    xy{0.3127, 0.3290},
};

const std::shared_ptr<ColorDescription> ColorDescription::sRGB = std::make_shared<ColorDescription>(Colorimetry::BT709, TransferFunction(TransferFunction::gamma22));
const std::shared_ptr<ColorDescription> ColorDescription::BT2020PQ = std::make_shared<ColorDescription>(Colorimetry::BT2020, TransferFunction(TransferFunction::PerceptualQuantizer));

ColorDescription::ColorDescription(const Colorimetry &containerColorimetry, TransferFunction tf,
                                   double referenceLuminance, double minLuminance, std::optional<double> maxAverageLuminance, std::optional<double> maxHdrLuminance,
                                   YUVMatrixCoefficients yuvCoefficients, EncodingRange range)
    : ColorDescription(containerColorimetry, tf, referenceLuminance, minLuminance, maxAverageLuminance, maxHdrLuminance, containerColorimetry, Colorimetry::BT709, yuvCoefficients, range)
{
}

ColorDescription::ColorDescription(const Colorimetry &containerColorimetry, TransferFunction tf,
                                   double referenceLuminance, double minLuminance, std::optional<double> maxAverageLuminance, std::optional<double> maxHdrLuminance,
                                   const Colorimetry &masteringColorimetry, const Colorimetry &sdrColorimetry,
                                   YUVMatrixCoefficients yuvCoefficients, EncodingRange range)
    : m_containerColorimetry(containerColorimetry)
    , m_masteringColorimetry(masteringColorimetry)
    , m_transferFunction(tf)
    , m_sdrColorimetry(sdrColorimetry)
    , m_referenceLuminance(referenceLuminance)
    , m_minLuminance(minLuminance)
    , m_maxAverageLuminance(maxAverageLuminance)
    , m_maxHdrLuminance(maxHdrLuminance)
    , m_yuvCoefficients(yuvCoefficients)
    , m_range(range)
{
}

ColorDescription::ColorDescription(const Colorimetry &containerColorimetry, TransferFunction tf, YUVMatrixCoefficients yuvCoefficients, EncodingRange range)
    : ColorDescription(containerColorimetry, tf, TransferFunction::defaultReferenceLuminanceFor(tf.type), tf.minLuminance, tf.maxLuminance, tf.maxLuminance, yuvCoefficients, range)
{
}

const Colorimetry &ColorDescription::containerColorimetry() const
{
    return m_containerColorimetry;
}

const Colorimetry &ColorDescription::masteringColorimetry() const
{
    return m_masteringColorimetry;
}

const Colorimetry &ColorDescription::sdrColorimetry() const
{
    return m_sdrColorimetry;
}

TransferFunction ColorDescription::transferFunction() const
{
    return m_transferFunction;
}

double ColorDescription::referenceLuminance() const
{
    return m_referenceLuminance;
}

double ColorDescription::minLuminance() const
{
    return m_minLuminance;
}

std::optional<double> ColorDescription::maxAverageLuminance() const
{
    return m_maxAverageLuminance;
}

std::optional<double> ColorDescription::maxHdrLuminance() const
{
    return m_maxHdrLuminance;
}

YUVMatrixCoefficients ColorDescription::yuvCoefficients() const
{
    return m_yuvCoefficients;
}

EncodingRange ColorDescription::range() const
{
    return m_range;
}

const QMatrix4x4 &ColorDescription::yuvMatrix(YUVMatrixCoefficients coefficients, EncodingRange range)
{
    static const auto matrices = []() {
        std::array<std::array<QMatrix4x4, 2>, 4> ret;
        for (int coefficients = 0; coefficients < 4; coefficients++) {
            for (int range = 0; range < 2; range++) {
                ret[coefficients][range] = matrix(Facet::facet_yuv_to_rgb, YUVMatrixCoefficients(coefficients), EncodingRange(range));
            }
        }
        return ret;
    }();
    Q_ASSERT(coefficients != YUVMatrixCoefficients::Identity || range == EncodingRange::Full);
    return matrices[int(coefficients)][int(range)];
}

const QMatrix4x4 &ColorDescription::yuvMatrix() const
{
    return yuvMatrix(m_yuvCoefficients, m_range);
}

QMatrix4x4 ColorDescription::toOther(const ColorDescription &other, RenderingIntent intent) const
{
    const auto description = [](const ColorDescription &color) {
        return Facet::Description{
            .container = primaries(color.m_containerColorimetry),
            .sdr = primaries(color.m_sdrColorimetry),
            .transferFunction = color.m_transferFunction,
            .referenceLuminance = color.m_referenceLuminance,
            .minLuminance = color.m_minLuminance,
        };
    };
    return matrix(Facet::facet_color_conversion, description(*this), description(other), intent);
}

QVector3D ColorDescription::mapTo(QVector3D rgb, const ColorDescription &dst, RenderingIntent intent) const
{
    rgb = m_transferFunction.encodedToNits(rgb);
    rgb = toOther(dst, intent) * rgb;
    return dst.transferFunction().nitsToEncoded(rgb);
}

std::shared_ptr<ColorDescription> ColorDescription::withTransferFunction(const TransferFunction &func) const
{
    return std::make_shared<ColorDescription>(m_containerColorimetry, func, m_referenceLuminance, m_minLuminance, m_maxAverageLuminance, m_maxHdrLuminance, m_masteringColorimetry, m_sdrColorimetry);
}

std::shared_ptr<ColorDescription> ColorDescription::withWhitepoint(xyY newWhitePoint) const
{
    return std::make_shared<ColorDescription>(ColorDescription{
        m_containerColorimetry.withWhitepoint(newWhitePoint),
        m_transferFunction,
        m_referenceLuminance,
        m_minLuminance,
        m_maxAverageLuminance,
        m_maxHdrLuminance,
        m_masteringColorimetry.withWhitepoint(newWhitePoint),
        m_sdrColorimetry,
    });
}

std::shared_ptr<ColorDescription> ColorDescription::dimmed(double brightnessFactor) const
{
    return std::make_shared<ColorDescription>(ColorDescription{
        m_containerColorimetry,
        m_transferFunction,
        m_referenceLuminance * brightnessFactor,
        m_minLuminance,
        m_maxAverageLuminance.transform([&](double value) {
        return value * brightnessFactor;
    }),
        m_maxHdrLuminance.transform([&](double value) {
        return value * brightnessFactor;
    }),
        m_masteringColorimetry,
        m_sdrColorimetry,
    });
}

std::shared_ptr<ColorDescription> ColorDescription::withReference(double referenceLuminance) const
{
    return std::make_shared<ColorDescription>(ColorDescription{
        m_containerColorimetry,
        m_transferFunction,
        referenceLuminance,
        m_minLuminance,
        m_maxAverageLuminance,
        m_maxHdrLuminance,
        m_masteringColorimetry,
        m_sdrColorimetry,
    });
}

std::shared_ptr<ColorDescription> ColorDescription::withHdrMetadata(double maxAverageLuminance, double maxLuminance) const
{
    return std::make_shared<ColorDescription>(ColorDescription{
        m_containerColorimetry,
        m_transferFunction,
        m_referenceLuminance,
        m_minLuminance,
        maxAverageLuminance,
        maxLuminance,
        m_masteringColorimetry,
        m_sdrColorimetry,
    });
}

std::shared_ptr<ColorDescription> ColorDescription::withYuvCoefficients(YUVMatrixCoefficients coefficient, EncodingRange range) const
{
    return std::make_shared<ColorDescription>(ColorDescription{
        m_containerColorimetry,
        m_transferFunction,
        m_referenceLuminance,
        m_minLuminance,
        m_maxAverageLuminance,
        m_maxHdrLuminance,
        m_masteringColorimetry,
        m_sdrColorimetry,
        coefficient,
        range,
    });
}

double TransferFunction::defaultMinLuminanceFor(Type type)
{
    return Facet::facet_curve_default_min(type);
}

double TransferFunction::defaultMaxLuminanceFor(Type type)
{
    return Facet::facet_curve_default_max(type);
}

double TransferFunction::defaultReferenceLuminanceFor(Type type)
{
    return Facet::facet_curve_default_reference(type);
}

bool TransferFunction::operator==(const TransferFunction &other) const
{
    return Facet::facet_curve_same(*this, other);
}

TransferFunction::TransferFunction(Type tf)
    : TransferFunction(tf, defaultMinLuminanceFor(tf), defaultMaxLuminanceFor(tf))
{
}

TransferFunction::TransferFunction(Type tf, double minLuminance, double maxLuminance)
    : type(tf)
    , minLuminance(minLuminance)
    , maxLuminance(maxLuminance)
{
}

double TransferFunction::sRGBEOTF(double encoded) const
{
    return Facet::facet_curve_decode(TransferFunction(sRGB, minLuminance, maxLuminance), encoded);
}

double TransferFunction::sRGBinverseEOTF(double nits) const
{
    return Facet::facet_curve_encode(TransferFunction(sRGB, minLuminance, maxLuminance), nits);
}

double TransferFunction::gamma22EOTF(double encoded) const
{
    return Facet::facet_curve_decode(TransferFunction(gamma22, minLuminance, maxLuminance), encoded);
}

double TransferFunction::gamma22inverseEOTF(double nits) const
{
    return Facet::facet_curve_encode(TransferFunction(gamma22, minLuminance, maxLuminance), nits);
}

double TransferFunction::linearEOTF(double encoded) const
{
    return Facet::facet_curve_decode(TransferFunction(linear, minLuminance, maxLuminance), encoded);
}

double TransferFunction::linearInverseEOTF(double nits) const
{
    return Facet::facet_curve_encode(TransferFunction(linear, minLuminance, maxLuminance), nits);
}

double TransferFunction::pqEOTF(double encoded) const
{
    return Facet::facet_curve_decode(TransferFunction(PerceptualQuantizer, minLuminance, maxLuminance), encoded);
}

double TransferFunction::pqInverseEOTF(double nits) const
{
    return Facet::facet_curve_encode(TransferFunction(PerceptualQuantizer, minLuminance, maxLuminance), nits);
}

double TransferFunction::bt1886EOTF(double encoded) const
{
    return Facet::facet_curve_decode(TransferFunction(BT1886, minLuminance, maxLuminance), encoded);
}

double TransferFunction::bt1886InverseEOTF(double nits) const
{
    return Facet::facet_curve_encode(TransferFunction(BT1886, minLuminance, maxLuminance), nits);
}

QVector3D TransferFunction::encodedToNits(const QVector3D &encoded) const
{
    QVector3D ret = encoded;
    Facet::facet_curve_decode_color(*this, &ret[0]);
    return ret;
}

QVector4D TransferFunction::encodedToNits(const QVector4D &encoded) const
{
    return QVector4D(encodedToNits(encoded.toVector3D()), encoded.w());
}

QVector3D TransferFunction::nitsToEncoded(const QVector3D &nits) const
{
    QVector3D ret = nits;
    Facet::facet_curve_encode_color(*this, &ret[0]);
    return ret;
}

QVector4D TransferFunction::nitsToEncoded(const QVector4D &nits) const
{
    return QVector4D(nitsToEncoded(nits.toVector3D()), nits.w());
}

double TransferFunction::whiteEncodedToNits(double encoded) const
{
    return Facet::facet_curve_decode(*this, encoded);
}

double TransferFunction::whiteNitsToEncoded(double nits) const
{
    return Facet::facet_curve_encode(*this, nits);
}

bool TransferFunction::hasLinearMinLuminance() const
{
    return Facet::facet_curve_has_linear_min(*this);
}

double TransferFunction::bt1886A() const
{
    double scale, offset;
    Facet::facet_curve_bt1886(*this, scale, offset);
    return scale;
}

double TransferFunction::bt1886B() const
{
    double scale, offset;
    Facet::facet_curve_bt1886(*this, scale, offset);
    return offset;
}

double TransferFunction::hlgBeta() const
{
    return Facet::facet_curve_hlg_beta(*this);
}

QVector3D nightLightFactors(int temperature)
{
    QVector3D ret;
    Facet::facet_night_light(temperature, &ret[0]);
    return ret;
}

}

QDebug operator<<(QDebug debug, const KWin::TransferFunction &tf)
{
    QDebugStateSaver state(debug);
    debug.nospace() << "TransferFunction(" << tf.type << ", [" << tf.minLuminance << "," << tf.maxLuminance << "] )";
    return debug;
}

QDebug operator<<(QDebug debug, const KWin::XYZ &xyz)
{
    QDebugStateSaver state(debug);
    debug.nospace() << "XYZ(" << xyz.X << ", " << xyz.Y << ", " << xyz.Z << ")";
    return debug;
}

QDebug operator<<(QDebug debug, const KWin::xyY &xyY)
{
    QDebugStateSaver state(debug);
    debug.nospace() << "xyY(" << xyY.x << ", " << xyY.y << ", " << xyY.Y << ")";
    return debug;
}

QDebug operator<<(QDebug debug, const KWin::xy &xy)
{
    QDebugStateSaver state(debug);
    debug.nospace() << "xy(" << xy.x << ", " << xy.y << ")";
    return debug;
}

QDebug operator<<(QDebug debug, const KWin::Colorimetry &color)
{
    QDebugStateSaver state(debug);
    debug.nospace() << "Colorimetry(" << color.red() << ", " << color.green() << ", " << color.blue() << ", " << color.white() << ")";
    return debug;
}

QDebug operator<<(QDebug debug, const KWin::ColorDescription &color)
{
    QDebugStateSaver state(debug);
    debug << "ColorDescription(" << color.containerColorimetry() << ", " << color.transferFunction() << ", ref" << color.referenceLuminance() << ", min" << color.minLuminance() << ", max. avg" << color.maxAverageLuminance() << ", max" << color.maxHdrLuminance() << ")";
    return debug;
}
