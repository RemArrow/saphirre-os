// Runs KWin's original color calculations and ours on the same input, and times both. See tests/facet/compare.sh.
//
// The curves have to be exactly the same, because shaders calculate them, too. Everything else may differ in the last
// digits: the original rounds to single precision at every step. Its BT.1886 also turns light just below 0 into "not a
// number", where ours says 0.
#include <QtCore>
#include <QtGui>

#define KWin Original
#include "original/core/colorspace.h"
#undef KWin
#include "core/colorspace.h"

#include "compare.h"

namespace Old = Original;
namespace New = KWin;

static double largest = 0;
static void same(const QString &what, double a, double b, double scale, double tolerance)
{
    if (std::isnan(a)) { // ours has a number in more places
        return;
    }
    const double error = std::abs(a - b) / std::max(scale, 1e-3);
    if (error <= tolerance) {
        largest = std::max(largest, error);
    } else if (++differences <= 12) {
        qWarning().noquote() << what << "original" << a << "ours" << b;
    }
}
static void same(const QString &what, const QVector3D &a, const QVector3D &b, double scale, double tolerance)
{
    for (int i = 0; i < 3; ++i) {
        same(what, a[i], b[i], scale, tolerance);
    }
}
static void same(const QString &what, const QMatrix4x4 &a, const QMatrix4x4 &b, double tolerance)
{
    double scale = 0;
    for (int i = 0; i < 16; ++i) {
        scale = std::max<double>(scale, std::abs(a.constData()[i]));
    }
    for (int i = 0; i < 16; ++i) {
        same(what, a.constData()[i], b.constData()[i], scale, tolerance);
    }
}
static void same(const QString &what, bool a, bool b)
{
    if (a != b && ++differences <= 12) {
        qWarning().noquote() << what << "original" << a << "ours" << b;
    }
}

static const char *const kinds[] = {"sRGB", "linear", "PQ", "gamma22", "BT1886", "HLG"};
static const char *const intents[] = {"perceptual", "relative", "absolute", "relative with black"};

#define BOTH(name) {#name, &Old::Colorimetry::name, &New::Colorimetry::name}
static const struct
{
    const char *name;
    const Old::Colorimetry *old;
    const New::Colorimetry *ours;
} spaces[] = {BOTH(BT709), BOTH(PAL_M), BOTH(PAL), BOTH(NTSC), BOTH(GenericFilm), BOTH(BT2020), BOTH(CIEXYZ), BOTH(DCIP3), BOTH(DisplayP3), BOTH(AdobeRGB)};

static void compareCurves()
{
    for (int kind = 0; kind < 6; ++kind) {
        same("default min", Old::TransferFunction::defaultMinLuminanceFor(Old::TransferFunction::Type(kind)), New::TransferFunction::defaultMinLuminanceFor(New::TransferFunction::Type(kind)), 1, 0);
        same("default max", Old::TransferFunction::defaultMaxLuminanceFor(Old::TransferFunction::Type(kind)), New::TransferFunction::defaultMaxLuminanceFor(New::TransferFunction::Type(kind)), 1, 0);
        same("default reference", Old::TransferFunction::defaultReferenceLuminanceFor(Old::TransferFunction::Type(kind)), New::TransferFunction::defaultReferenceLuminanceFor(New::TransferFunction::Type(kind)), 1, 0);
        for (int i = 0; i < 40; ++i) {
            const double min = i ? roll(0.0, 0.5) : 0, max = i % 4 ? roll(50.0, 2000.0) : 10000;
            const Old::TransferFunction old(Old::TransferFunction::Type(kind), min, max);
            const New::TransferFunction ours(New::TransferFunction::Type(kind), min, max);
            const QString name = QStringLiteral("%1 [%2, %3] ").arg(kinds[kind]).arg(min).arg(max);
            same(name + "linear min", old.hasLinearMinLuminance(), ours.hasLinearMinLuminance());
            same(name + "bt1886A", old.bt1886A(), ours.bt1886A(), max, 1e-12);
            same(name + "bt1886B", old.bt1886B(), ours.bt1886B(), 1, 1e-12);
            same(name + "hlgBeta", old.hlgBeta(), ours.hlgBeta(), 1, 1e-12);
            for (int j = 0; j < 200; ++j) {
                const QVector3D encoded(roll(0.0, 1.0), roll(0.0, 1.0), roll(0.0, 1.0));
                const QVector3D nits = encoded * max * 1.1;
                same(name + "decode", old.encodedToNits(encoded), ours.encodedToNits(encoded), max, 0);
                same(name + "encode", old.nitsToEncoded(nits), ours.nitsToEncoded(nits), 1, 0);
                same(name + "decode white", old.whiteEncodedToNits(encoded.x()), ours.whiteEncodedToNits(encoded.x()), max, 3e-6);
                same(name + "encode white", old.whiteNitsToEncoded(nits.x()), ours.whiteNitsToEncoded(nits.x()), 1, 3e-6);
            }
        }
    }
}

template<typename Side, typename Colorimetry, typename TransferFunction>
static Side describe(const Colorimetry &container, const Colorimetry &sdr, int kind, const std::array<double, 4> &numbers)
{
    const TransferFunction curve(typename TransferFunction::Type(kind), numbers[0], numbers[1]);
    return Side(container, curve, numbers[2], numbers[3], numbers[1], numbers[1], container, sdr);
}

static void compareSpaces()
{
    for (const auto &a : spaces) {
        same(QString(a.name) + " to XYZ", a.old->toXYZ(), a.ours->toXYZ(), 2e-6);
        same(QString(a.name) + " from XYZ", a.old->fromXYZ(), a.ours->fromXYZ(), 2e-6);
        same(QString(a.name) + " to LMS", a.old->toLMS(), a.ours->toLMS(), 2e-6);
        same(QString(a.name) + " from LMS", a.old->fromLMS(), a.ours->fromLMS(), 2e-6);
        for (const auto &b : spaces) {
            const QString name = QString(a.name) + " and " + b.name;
            same(name + " same", *a.old == *b.old, *a.ours == *b.ours);
            const auto oldWhite = b.old->white().toxyY();
            const auto ourWhite = b.ours->white().toxyY();
            same(name + " relative", a.old->relativeColorimetricTo(*b.old), a.ours->relativeColorimetricTo(*b.ours), 5e-6);
            same(name + " absolute", a.old->absoluteColorimetricTo(*b.old), a.ours->absoluteColorimetricTo(*b.ours), 5e-6);
            same(name + " adapted", a.old->adaptedTo(oldWhite).toXYZ(), a.ours->adaptedTo(ourWhite).toXYZ(), 5e-6);
            same(name + " with white", a.old->withWhitepoint(oldWhite).toXYZ(), a.ours->withWhitepoint(ourWhite).toXYZ(), 5e-6);
            same(name + " between", a.old->interpolateGamutTo(*b.old, 0.3).toXYZ(), a.ours->interpolateGamutTo(*b.ours, 0.3).toXYZ(), 5e-6);
            for (int i = 0; i < 60; ++i) {
                const int from = roll(6), to = roll(6), sdr = roll(10), intent = i % 4;
                const auto numbers = [] { return std::array{roll(0.0, 0.3), roll(100.0, 2000.0), roll(60.0, 300.0), roll(0.0, 0.3)}; };
                const auto n1 = numbers(), n2 = numbers();
                const auto old1 = describe<Old::ColorDescription, Old::Colorimetry, Old::TransferFunction>(*a.old, Old::Colorimetry::BT709, from, n1);
                const auto old2 = describe<Old::ColorDescription, Old::Colorimetry, Old::TransferFunction>(*b.old, *spaces[sdr].old, to, n2);
                const auto new1 = describe<New::ColorDescription, New::Colorimetry, New::TransferFunction>(*a.ours, New::Colorimetry::BT709, from, n1);
                const auto new2 = describe<New::ColorDescription, New::Colorimetry, New::TransferFunction>(*b.ours, *spaces[sdr].ours, to, n2);
                same(name + " converted, " + intents[intent], old1.toOther(old2, Old::RenderingIntent(intent)), new1.toOther(new2, New::RenderingIntent(intent)), 1e-5);
            }
        }
    }
    for (int coefficients = 1; coefficients < 4; ++coefficients) {
        for (int range = 0; range < 2; ++range) {
            same("video", Old::ColorDescription::yuvMatrix(Old::YUVMatrixCoefficients(coefficients), Old::EncodingRange(range)), New::ColorDescription::yuvMatrix(New::YUVMatrixCoefficients(coefficients), New::EncodingRange(range)), 1e-6);
        }
    }
    int valid = 0;
    for (int i = 0; i < 100000; ++i) {
        double n[8];
        std::ranges::generate(n, [] { return roll(-0.05, 1.05); });
        const bool ours = New::Colorimetry::isValid({n[0], n[1]}, {n[2], n[3]}, {n[4], n[5]}, {n[6], n[7]});
        valid += ours;
        same("valid", Old::Colorimetry::isValid({n[0], n[1]}, {n[2], n[3]}, {n[4], n[5]}, {n[6], n[7]}), ours);
        same("real", Old::Colorimetry::isReal({n[0], n[1]}, {n[2], n[3]}, {n[4], n[5]}, {n[6], n[7]}), New::Colorimetry::isReal({n[0], n[1]}, {n[2], n[3]}, {n[4], n[5]}, {n[6], n[7]}));
    }
    printf("%d of 100000 random color spaces are usable\n", valid);
}

#define TIME(name, expression) \
    printTimes(name, [&] { namespace Side = Old; return nanoseconds([&] { keep(expression); }); }(), [&] { namespace Side = New; return nanoseconds([&] { keep(expression); }); }())

int main()
{
    compareCurves();
    compareSpaces();
    printf("%d differences, largest error %.1e\n", differences, largest);
    printTimesHeader();
    volatile float level = 0.4;
    for (int kind = 0; kind < 6; ++kind) {
        TIME(qPrintable(QString("decode ") + kinds[kind]), Side::TransferFunction(Side::TransferFunction::Type(kind)).encodedToNits(QVector3D(level, level, level)));
        TIME(qPrintable(QString("encode ") + kinds[kind]), Side::TransferFunction(Side::TransferFunction::Type(kind)).nitsToEncoded(QVector3D(level, level, level)));
    }
    TIME("make a color space", Side::Colorimetry(Side::xy{0.64, 0.33}, Side::xy{0.30, 0.60}, Side::xy{0.15, 0.06}, Side::xy{0.3127, level}));
    TIME("convert, perceptual", Side::ColorDescription::sRGB->toOther(*Side::ColorDescription::BT2020PQ, Side::RenderingIntent::Perceptual));
    TIME("convert, relative", Side::ColorDescription::sRGB->toOther(*Side::ColorDescription::BT2020PQ, Side::RenderingIntent::RelativeColorimetric));
    return differences != 0;
}
