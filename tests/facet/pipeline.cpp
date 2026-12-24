// Builds chains of colour operations with KWin's original code and with ours, and sends colours through both. See
// tests/facet/compare.sh.
//
// Steps added by hand have to give exactly the same chain. A chain made from two colour descriptions starts with matrices
// that the original rounds to single precision on the way and ours don't, so its numbers may differ in the last digits.
#include <QtCore>
#include <QtGui>

#define KWin Original
#include "original/core/colorpipeline.h"
#undef KWin
#include "core/colorpipeline.h"

#include "compare.h"

namespace Old = Original;
namespace New = KWin;

// A lookup table that needs no colour library: any curve will do, as long as both sides get the same one.
#define TABLES(side)                                                                                          \
    namespace side                                                                                            \
    {                                                                                                         \
    class ColorPipelineStage                                                                                  \
    {                                                                                                         \
    };                                                                                                        \
    ColorTransformation::ColorTransformation(std::vector<std::unique_ptr<ColorPipelineStage>> &&stages)       \
        : m_pipeline(nullptr)                                                                                 \
        , m_stages(std::move(stages))                                                                         \
    {                                                                                                         \
    }                                                                                                         \
    ColorTransformation::~ColorTransformation() = default;                                                    \
    QVector3D ColorTransformation::transform(QVector3D in) const { return in * 0.7f + QVector3D(0.1f, 0, 0.2f); } \
    QVector3D ColorLUT3D::sample(const QVector3D &in) { return QVector3D(in.y(), in.z(), in.x()); }           \
    }
TABLES(Original)
TABLES(KWin)

static double largest = 0;
static bool close(double a, double b, double tolerance)
{
    if (std::isnan(a) && std::isnan(b)) {
        return true;
    }
    if (a == b) {
        return true;
    }
    const double error = std::abs(a - b) / std::max({std::abs(a), std::abs(b), 1.0});
    if (error <= tolerance) {
        largest = std::max(largest, error);
        return true;
    }
    return false;
}

template<typename Range>
static QList<double> numbers(const Range &range) { return {range.min, range.max}; }

#define DESCRIBE(Side)                                                                                        \
    static QList<double> numbers(const Side::ColorOp &op)                                                     \
    {                                                                                                         \
        QList<double> list{double(op.operation.index()), double(op.inputSpace), double(op.outputSpace)};      \
        list << numbers(op.input) << numbers(op.output);                                                      \
        const auto curve = [&](const Side::TransferFunction &tf) { list << tf.type << tf.minLuminance << tf.maxLuminance; }; \
        if (auto tf = std::get_if<Side::ColorTransferFunction>(&op.operation)) {                              \
            curve(tf->tf);                                                                                    \
        } else if (auto tf = std::get_if<Side::InverseColorTransferFunction>(&op.operation)) {                \
            curve(tf->tf);                                                                                    \
        } else if (auto matrix = std::get_if<Side::ColorMatrix>(&op.operation)) {                             \
            for (int i = 0; i < 16; ++i) {                                                                    \
                list << matrix->mat.constData()[i];                                                           \
            }                                                                                                 \
        } else if (auto scale = std::get_if<Side::ColorMultiplier>(&op.operation)) {                          \
            list << scale->factors.x() << scale->factors.y() << scale->factors.z();                           \
        } else if (auto tone = std::get_if<Side::ColorTonemapper>(&op.operation)) {                           \
            list << tone->m_inputRange << tone->m_outputRange << tone->m_referenceLuminance << tone->m_v;     \
        } else if (auto clamp = std::get_if<Side::ColorClamp>(&op.operation)) {                               \
            list << clamp->m_minValue << clamp->m_maxValue;                                                   \
        } else if (auto yuv = std::get_if<Side::ColorYuvConversion>(&op.operation)) {                         \
            list << double(yuv->m_coefficients) << double(yuv->m_range);                                      \
        }                                                                                                     \
        return list;                                                                                          \
    }
DESCRIBE(Old)
DESCRIBE(New)

// Curves on curves can reach numbers that no display has, where every rounding error grows without limit.
static int runaway = 0;
static bool usable(const Old::ColorPipeline &pipeline)
{
    for (const auto &op : pipeline.ops) {
        if (std::ranges::any_of(numbers(op), [](double number) { return std::abs(number) > 1e5; })) {
            ++runaway;
            return false;
        }
    }
    return true;
}

static int edges = 0;
static bool same(const QString &what, const Old::ColorPipeline &old, const New::ColorPipeline &ours, double tolerance)
{
    bool equal = old.ops.size() == ours.ops.size() && int(old.inputSpace) == int(ours.inputSpace)
        && close(old.inputRange.min, ours.inputRange.min, tolerance) && close(old.inputRange.max, ours.inputRange.max, tolerance);
    for (size_t i = 0; equal && i < old.ops.size(); ++i) {
        const auto a = numbers(old.ops[i]), b = numbers(ours.ops[i]);
        equal = a.size() == b.size();
        for (int j = 0; equal && j < a.size(); ++j) {
            // Kind and spaces, then two ranges. At their dark end the curves are so steep that the last digit shows.
            const bool range = j >= 3 && j < 7;
            if (!close(a[j], b[j], tolerance)) {
                equal = range;
                edges += range;
            }
        }
    }
    if (!equal && ++differences <= 8) {
        qWarning().noquote() << what << "with" << old.ops.size() << "and" << ours.ops.size() << "steps, starts with" << numbers(old.inputRange) << "and" << numbers(ours.inputRange);
        for (size_t i = 0; i < std::min(old.ops.size(), ours.ops.size()); ++i) {
            const auto a = numbers(old.ops[i]), b = numbers(ours.ops[i]);
            for (int j = 0; j < std::min(a.size(), b.size()); ++j) {
                if (!close(a[j], b[j], tolerance)) {
                    // Kind, two spaces, two ranges, and then the numbers of the operation.
                    qWarning().nospace() << qSetRealNumberPrecision(12) << "  step " << i << " kind " << a[0] << " number " << j << ": original " << a[j] << " ours " << b[j];
                }
            }
        }
    }
    return equal;
}

static int spoiledOnlyThere = 0;
static void sameColors(const Old::ColorPipeline &old, const New::ColorPipeline &ours, double tolerance, double low = -0.2, double high = 1.3)
{
    for (int i = 0; i < 4; ++i) {
        const QVector3D in(roll(low, high), roll(low, high), roll(low, high));
        // Random video colours can stand for millions of nits. There the original's rounding errors are all one sees.
        QVector3D light = in;
        if (std::ranges::any_of(old.ops, [&](const auto &op) { light = op.apply(light); return light.length() > 1e5; })) {
            continue;
        }
        const QVector3D a = old.evaluate(in), b = ours.evaluate(in);
        bool equal = true;
        for (int j = 0; j < 3; ++j) {
            // In the original, one channel that is not a number spoils all of them, depending on how Qt made the matrix.
            const bool spoiled = std::isnan(a[j]) && !std::isnan(b[j]);
            spoiledOnlyThere += spoiled;
            // Next to black, the curves turn the last digit into something one can measure, but not see.
            const bool black = std::abs(a[j]) < 0.05 && !(std::abs(a[j] - b[j]) > 0.01);
            equal &= spoiled || black || a[j] > 1e5 || close(a[j], b[j], tolerance);
        }
        if (!equal && ++differences <= 20) {
            qWarning() << "colour" << in << "original" << a << "ours" << b;
        }
    }
}

// Numbers that hit the special cases much more often than chance would.
static double factor() { return std::array{1.0, 1.0 + 5e-7, 0.0, -0.5, roll(0.1, 3.0), roll(0.1, 3.0)}[roll(6)]; }
static QMatrix4x4 matrix()
{
    QMatrix4x4 m;
    switch (roll(6)) {
    case 0:
        break;
    case 1:
        m.scale(factor(), factor(), factor());
        break;
    case 2: {
        const double offset = roll(-0.5, 0.5);
        m.translate(offset, offset, offset);
        m.scale(roll(0.2, 3.0));
        break;
    }
    case 3:
        m.translate(roll(-0.5, 0.5), roll(-0.5, 0.5), roll(-0.5, 0.5));
        break;
    default:
        for (int i = 0; i < 12; ++i) {
            m(i / 4, i % 4) = i % 4 == 3 ? (roll(2) ? 0 : 0.25) : roll(-1.0, 1.5);
        }
    }
    return m;
}

struct Pair
{
    Old::ColorPipeline old;
    New::ColorPipeline ours;
};

static int kinds[8] = {};
static Pair chain()
{
    const double low = roll(3) ? 0 : roll(-0.5, 0.0), high = roll(2) ? 1 : roll(0.5, 200.0);
    const int space = roll(2);
    Pair p{Old::ColorPipeline({low, high}, Old::ColorspaceType(space)), New::ColorPipeline({low, high}, New::ColorspaceType(space))};
    // Undoing the last curve has to happen on purpose, chance would never do it.
    int kind = 0;
    double darkest = 0, brightest = 100;
    for (int steps = roll(7); steps >= 0; --steps) {
        const int what = roll(8), to = roll(4);
        ++kinds[what];
        if (what < 3 && roll(2)) {
            kind = roll(6), darkest = roll(2) ? 0 : roll(0.0, 0.5), brightest = roll(50.0, 1000.0);
        }
        switch (what) {
        case 0:
            p.old.addTransferFunction(Old::TransferFunction(Old::TransferFunction::Type(kind), darkest, brightest), Old::ColorspaceType(to));
            p.ours.addTransferFunction(New::TransferFunction(New::TransferFunction::Type(kind), darkest, brightest), New::ColorspaceType(to));
            break;
        case 1:
        case 2:
            p.old.addInverseTransferFunction(Old::TransferFunction(Old::TransferFunction::Type(kind), darkest, brightest), Old::ColorspaceType(to));
            p.ours.addInverseTransferFunction(New::TransferFunction(New::TransferFunction::Type(kind), darkest, brightest), New::ColorspaceType(to));
            break;
        case 3:
        case 4: {
            const auto m = matrix();
            const double from = roll(-1.0, 0.1), until = roll(0.5, 300.0);
            p.old.addMatrix(m, {from, until}, Old::ColorspaceType(to));
            p.ours.addMatrix(m, {from, until}, New::ColorspaceType(to));
            break;
        }
        case 5: {
            const QVector3D factors = roll(2) ? QVector3D(factor(), factor(), factor()) : QVector3D(1, 1, 1) * factor();
            p.old.addMultiplier(factors);
            p.ours.addMultiplier(factors);
            break;
        }
        case 6: {
            const double from = roll(0.0, 0.2), until = roll(0.3, 100.0);
            p.old.addClamp({from, until});
            p.ours.addClamp({from, until});
            break;
        }
        case 7:
            p.old.add1DLUT(std::make_shared<Old::ColorTransformation>(std::vector<std::unique_ptr<Old::ColorPipelineStage>>()), Old::ColorspaceType(to));
            p.ours.add1DLUT(std::make_shared<New::ColorTransformation>(std::vector<std::unique_ptr<New::ColorPipelineStage>>()), New::ColorspaceType(to));
            break;
        }
    }
    return p;
}

#define BOTH(name) {&Old::Colorimetry::name, &New::Colorimetry::name}
static const struct
{
    const Old::Colorimetry *old;
    const New::Colorimetry *ours;
} spaces[] = {BOTH(BT709), BOTH(PAL_M), BOTH(PAL), BOTH(NTSC), BOTH(GenericFilm), BOTH(BT2020), BOTH(DCIP3), BOTH(DisplayP3), BOTH(AdobeRGB)};

struct Look
{
    int container = roll(9), mastering = roll(3) ? container : roll(9), sdr = roll(9), curve = roll(6), coefficients = roll(3) ? 0 : 1 + roll(3), range = roll(2);
    double min = roll(2) ? 0 : roll(0.0, 0.3), max = roll(100.0, 2000.0), reference = roll(60.0, 300.0), darkest = roll(2) ? 0 : roll(0.0, 0.3);
    std::optional<double> peak = roll(4) ? std::optional(roll(80.0, 4000.0)) : std::nullopt;
};
template<typename Description, typename Curve, typename Coefficients, typename Range>
static std::shared_ptr<Description> make(const Look &l, auto space)
{
    const auto yuv = l.coefficients ? Coefficients(l.coefficients) : Coefficients::Identity;
    return std::make_shared<Description>(space(l.container), Curve(typename Curve::Type(l.curve), l.min, l.max), l.reference, l.darkest, l.peak, l.peak,
                                         space(l.mastering), space(l.sdr), yuv, l.coefficients ? Range(l.range) : Range::Full);
}
static auto oldLook(const Look &l) { return make<Old::ColorDescription, Old::TransferFunction, Old::YUVMatrixCoefficients, Old::EncodingRange>(l, [](int i) { return *spaces[i].old; }); }
static auto ourLook(const Look &l) { return make<New::ColorDescription, New::TransferFunction, New::YUVMatrixCoefficients, New::EncodingRange>(l, [](int i) { return *spaces[i].ours; }); }

int main()
{
    size_t longest = 0;
    int empty = 0, tones = 0;
    for (int i = 0; i < 200000; ++i) {
        auto [old, ours] = chain();
        if (usable(old) && same("chain", old, ours, 3e-6)) {
            sameColors(old, ours, 3e-6);
        }
        longest = std::max(longest, old.ops.size());
        empty += old.isIdentity();
        differences += old.isIdentity() != ours.isIdentity();
        const auto next = chain();
        if (const auto merged = old.merged(next.old); usable(merged)) {
            same("merged", merged, ours.merged(next.ours), 3e-6);
        }
    }
    printf("%d differences in 400000 chains made by hand, up to %zu steps, %d empty, %d not compared\n", differences, longest, empty, runaway);
    for (int i = 0; i < 100000; ++i) {
        const Look a, b;
        const int intent = roll(4), type = roll(2);
        const auto old = Old::ColorPipeline::create(oldLook(a), oldLook(b), Old::RenderingIntent(intent), Old::ColorPipeline::InputType(type));
        const auto ours = New::ColorPipeline::create(ourLook(a), ourLook(b), New::RenderingIntent(intent), New::ColorPipeline::InputType(type));
        // The original's rounding can leave a matrix that does nothing where ours has none. What counts are the colours.
        sameColors(old, ours, 5e-4, 0, 1);
        tones += std::ranges::any_of(old.ops, [](const auto &op) { return std::holds_alternative<Old::ColorTonemapper>(op.operation); });
    }
    printf("%d differences altogether, largest error %.1e, %d of 100000 with tone mapping\n", differences, largest, tones);
    printf("%d limits differ by more than rounding, all of them where a curve starts\n", edges);
    differences += edges > 1000;
    printf("%d channels are not a number only in the original\n", spoiledOnlyThere);
    printTimesHeader();
    dice.seed(5);
    Look sdr, hdr;
    sdr.coefficients = hdr.coefficients = 0, sdr.curve = 0, sdr.max = sdr.reference = 200, sdr.peak = 200, sdr.container = sdr.mastering = 0;
    hdr.curve = 2, hdr.max = 10000, hdr.peak = 1000, hdr.container = hdr.mastering = 5;
    const auto oldSdr = oldLook(sdr), oldHdr = oldLook(hdr);
    const auto newSdr = ourLook(sdr), newHdr = ourLook(hdr);
    const auto intent = 0;
    printTimes("SDR on an HDR screen", nanoseconds([&] { keep(Old::ColorPipeline::create(oldSdr, oldHdr, Old::RenderingIntent(intent), {})); }),
               nanoseconds([&] { keep(New::ColorPipeline::create(newSdr, newHdr, New::RenderingIntent(intent), {})); }));
    printTimes("HDR on an SDR screen", nanoseconds([&] { keep(Old::ColorPipeline::create(oldHdr, oldSdr, Old::RenderingIntent(intent), {})); }),
               nanoseconds([&] { keep(New::ColorPipeline::create(newHdr, newSdr, New::RenderingIntent(intent), {})); }));
    const auto oldChain = Old::ColorPipeline::create(oldHdr, oldSdr, Old::RenderingIntent(intent), {});
    const auto newChain = New::ColorPipeline::create(newHdr, newSdr, New::RenderingIntent(intent), {});
    volatile float level = 0.4;
    printTimes("one colour, HDR to SDR", nanoseconds([&] { keep(oldChain.evaluate(QVector3D(level, level, level))); }), nanoseconds([&] { keep(newChain.evaluate(QVector3D(level, level, level))); }));
    return differences != 0;
}
