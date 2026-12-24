// Lets KWin's original code and ours decide which part of a graphics card does which step of a colour pipeline, and
// compares everything that the driver would be told, up to the last bit. See tests/facet/compare.sh.
#include <QtCore>
#include <QtGui>
#include <map>

#include "compare.h"

#include "drm_colorop.h"
#include "before/drm_colorop.h"

using namespace KWin;

// Lookup tables that need no colour library.
namespace KWin
{
class ColorPipelineStage
{
};
ColorTransformation::ColorTransformation(std::vector<std::unique_ptr<ColorPipelineStage>> &&stages)
    : m_pipeline(nullptr)
    , m_stages(std::move(stages))
{
}
ColorTransformation::~ColorTransformation() = default;
QVector3D ColorTransformation::transform(QVector3D in) const { return in * 0.7f + QVector3D(0.1f, 0, 0.2f); }
ColorLUT3D::ColorLUT3D(std::unique_ptr<ColorTransformation> &&transformation, size_t x, size_t y, size_t z)
    : m_transformation(std::move(transformation))
    , m_xSize(x)
    , m_ySize(y)
    , m_zSize(z)
{
}
QVector3D ColorLUT3D::sample(const QVector3D &in) { return QVector3D(in.y(), in.z(), in.x()); }
}

enum Kind { Table16, Table32, SmallMatrix, Matrix, Cube, Factor, Curve, Yuv, Unknown };
struct Plan
{
    Kind kind;
    uint32_t size; // or which kinds it knows
    bool bypass;
};

// The same row of blocks for both sides. Properties have the same numbers.
template<typename Op, typename T16, typename T32, typename Small, typename Big, typename Lut3D, typename Multiplier, typename Named, typename Fixed, typename Other, typename Line, typename Mix, typename Names, typename Yuvs>
struct Row
{
    struct Properties
    {
        DrmProperty value, bypass;
        DrmEnumProperty<Line> line;
        DrmEnumProperty<Mix> mix;
        DrmEnumProperty<Names> names;
        DrmEnumProperty<Yuvs> yuvs;
    };
    std::vector<std::unique_ptr<Properties>> properties;
    std::vector<std::unique_ptr<Op>> ops;

    explicit Row(const std::vector<Plan> &plans)
    {
        Op *next = nullptr;
        int id = 0;
        for (const Plan &plan : plans | std::views::reverse) {
            auto &p = *properties.emplace_back(std::make_unique<Properties>());
            for (DrmProperty *property : std::initializer_list<DrmProperty *>{&p.value, &p.bypass, &p.line, &p.mix, &p.names, &p.yuvs}) {
                property->id = ++id;
            }
            p.names.known = p.yuvs.known = plan.size;
            DrmProperty *const bypass = plan.bypass ? &p.bypass : nullptr;
            const auto add = [&](auto op) { next = ops.emplace_back(std::move(op)).get(); };
            switch (plan.kind) {
            case Table16: add(std::make_unique<T16>(next, &p.value, nullptr, plan.size, bypass)); break;
            case Table32: add(std::make_unique<T32>(next, &p.value, &p.line, plan.size, bypass)); break;
            case SmallMatrix: add(std::make_unique<Small>(next, &p.value)); break;
            case Matrix: add(std::make_unique<Big>(next, &p.value, bypass)); break;
            case Cube: add(std::make_unique<Lut3D>(next, &p.value, bypass, 3, &p.mix)); break;
            case Factor: add(std::make_unique<Multiplier>(next, &p.value, bypass)); break;
            case Curve: add(std::make_unique<Named>(next, &p.names, bypass)); break;
            case Yuv: add(std::make_unique<Fixed>(next, &p.yuvs, bypass)); break;
            case Unknown: add(std::make_unique<Other>(next, bypass)); break;
            }
        }
    }
    Op *first() const { return ops.back().get(); }
};
#define ROW(side) Row<side DrmAbstractColorOp, side DrmLutColorOp16, side DrmLutColorOp32, side LegacyMatrixColorOp, side Matrix3x4ColorOp, side DrmLut3DColorOp, side DrmMultiplier, side DrmNamed1DLut, side FixedMatrix, side UnknownColorOp, side Lut1DInterpolation, side Lut3DInterpolation, side Named1DLutType, side FixedMatrixType>
using Before = ROW(KWin::Original::);
using After = ROW(KWin::);

static std::vector<Plan> plan()
{
    const auto bits = [] { return roll(4) ? 63u : uint32_t(roll(64)); };
    const auto size = [] { return QList<uint32_t>{1024, 4096, 256, 128, 64, 1023}[roll(6)]; };
    switch (roll(6)) {
    case 0: // what every driver has had for years
        return {{Table16, size(), false}, {SmallMatrix, 0, false}, {Table16, size(), false}};
    case 1: // as on AMD's
        return {{Curve, bits(), true}, {Factor, 0, true}, {Matrix, 0, true}, {Curve, bits(), true}, {Table32, size(), true}, {Cube, 0, true}, {Curve, bits(), true}, {Table32, size(), true}};
    case 2: // as on Intel's
        return {{Yuv, bits(), roll(2) == 0}, {Table32, size(), true}, {Matrix, 0, roll(2) == 0}, {Table32, size(), true}, {Cube, 0, roll(2) == 0}};
    default:
        std::vector<Plan> plans(1 + roll(7));
        for (Plan &p : plans) {
            p = {Kind(roll(20) ? roll(8) : 8), 0, roll(5) != 0};
            p.size = p.kind == Curve || p.kind == Yuv ? bits() : size();
        }
        return plans;
    }
}

static TransferFunction curve()
{
    const auto kind = TransferFunction::Type(roll(6));
    if (roll(3) == 0) {
        return TransferFunction(kind, 0, kind == TransferFunction::PerceptualQuantizer ? 125 : 1); // what the hardware does by itself
    }
    return TransferFunction(kind, roll(2) ? 0 : roll(0.0, 0.5), QList<double>{1, 125, 10000, roll(50.0, 1000.0)}[roll(4)]);
}
static double factor() { return QList<double>{1.0, 1.0 + 5e-7, 0.0, 0.01, -0.5, roll(0.1, 3.0), roll(0.1, 3.0), roll(0.1, 3.0)}[roll(8)]; }
static QMatrix4x4 matrix()
{
    QMatrix4x4 m;
    switch (roll(6)) {
    case 0:
        m.scale(factor());
        break;
    case 1:
        m.scale(factor(), factor(), factor());
        break;
    case 2:
        m.translate(roll(-0.5, 0.5), roll(-0.5, 0.5), roll(-0.5, 0.5));
        m.scale(roll(0.2, 3.0));
        break;
    default: {
        const bool offset = roll(3) == 0;
        for (int i = 0; i < 12; ++i) {
            m(i / 4, i % 4) = i % 4 == 3 ? (offset ? roll(-0.3, 0.3) : 0) : roll(-0.5, 1.5);
        }
        if (roll(10) == 0) {
            m(roll(3), 3) = 0.2; // moves one colour only
        }
        if (roll(20) == 0) {
            m(3, roll(4)) += roll(2) ? 5e-6 : 0.5;
        }
    }
    }
    return m;
}
static ColorOp::Operation operation()
{
    static const auto table = std::make_shared<ColorTransformation>(std::vector<std::unique_ptr<ColorPipelineStage>>());
    static const auto cube = std::make_shared<ColorLUT3D>(nullptr, 3, 3, 3);
    switch (roll(12)) {
    case 0: case 1: return ColorTransferFunction(curve());
    case 2: case 3: return InverseColorTransferFunction(curve());
    case 4: case 5: return ColorMatrix(matrix());
    case 6: return ColorMultiplier(factor());
    case 7: return ColorMultiplier(QVector3D(1, 1, 1) * factor() + QVector3D(roll(3) * 6e-6, 0, 0));
    case 8: return ColorTonemapper(roll(80.0, 300.0), roll(300.0, 4000.0), roll(100.0, 600.0));
    case 9: return roll(4) ? ColorOp::Operation(table) : ColorOp::Operation(cube);
    case 10: return ColorClamp(roll(0.0, 0.2), roll(0.3, 100.0));
    default: {
        const auto coefficients = YUVMatrixCoefficients(roll(4));
        return ColorYuvConversion(coefficients, coefficients == YUVMatrixCoefficients::Identity ? EncodingRange::Full : EncodingRange(roll(2)));
    }
    }
}
static ValueRange range()
{
    return {QList<double>{0, 0, 0, -0.0005, -0.002, roll(-0.5, 0.0), roll(0.0, 0.2)}[roll(7)], QList<double>{1, 1, 1.0005, 1.002, 125, 125.002, 10000, roll(0.3, 300.0)}[roll(8)]};
}
static ColorPipeline byHand()
{
    const auto space = [] { return ColorspaceType(roll(4) ? roll(2) : roll(4)); };
    ColorPipeline pipeline(range(), space());
    for (int steps = 1 + roll(roll(2) ? 4 : 7); steps > 0; --steps) {
        ColorOp op{pipeline.currentOutputRange(), pipeline.currentOutputSpace(), operation(), range(), space()};
        if (roll(30) == 0) {
            op.input = range();
        }
        pipeline.ops.push_back(op);
    }
    return pipeline;
}

static std::shared_ptr<ColorDescription> look()
{
    static const Colorimetry *const spaces[]{&Colorimetry::BT709, &Colorimetry::BT2020, &Colorimetry::DCIP3, &Colorimetry::DisplayP3, &Colorimetry::AdobeRGB};
    const Colorimetry container = *spaces[roll(5)], mastering = roll(3) ? container : *spaces[roll(5)];
    const auto kind = TransferFunction::Type(roll(6));
    const double max = kind == TransferFunction::PerceptualQuantizer && roll(3) ? 10000 : roll(100.0, 1000.0);
    const auto peak = roll(4) ? std::optional(roll(80.0, 4000.0)) : std::nullopt;
    const auto yuv = YUVMatrixCoefficients(roll(3) ? 0 : 1 + roll(3));
    return std::make_shared<ColorDescription>(container, TransferFunction(kind, roll(2) ? 0 : roll(0.0, 0.3), max), roll(60.0, 300.0), 0, peak, peak, mastering, Colorimetry::BT709, yuv,
                                              yuv == YUVMatrixCoefficients::Identity ? EncodingRange::Full : EncodingRange(roll(2)));
}

int main()
{
    int pipelines = 0, fit = 0, real = 0, parts = 0;
    std::map<int, int> busy;
    for (int round = 0; round < 250000; ++round) {
        const auto plans = plan();
        const Before before(plans);
        const After after(plans);
        std::vector<ColorPipeline> list;
        for (int i = 0; i < 4; ++i) {
            // The last one is there for the second time, and then comes from the cache.
            const bool made = roll(2);
            list.push_back(i == 3 ? list[roll(3)] : made ? ColorPipeline::create(look(), look(), RenderingIntent(roll(4)), ColorPipeline::InputType(roll(2))) : byHand());
            const ColorPipeline &pipeline = list.back();
            if (pipeline.isIdentity() && std::ranges::any_of(plans, [](const Plan &p) { return !p.bypass && p.kind >= Matrix; })) {
                continue; // nobody asks that
            }
            DrmAtomicCommit commitBefore(nullptr), commitAfter(nullptr);
            const bool fits = before.first()->matchPipeline(&commitBefore, pipeline);
            const bool same = fits == after.first()->matchPipeline(&commitAfter, pipeline) && commitBefore.entries == commitAfter.entries;
            ++pipelines;
            fit += fits;
            real += fits && made && i < 3;
            parts += commitBefore.entries.size();
            if (!same && ++differences <= 10) {
                qWarning() << "differs, fits" << fits << "into" << plans.size() << "blocks, steps" << pipeline;
                for (const Plan &p : plans) {
                    printf("  block %d size %u bypass %d\n", p.kind, p.size, p.bypass);
                }
            }
        }
    }
    printf("%d pipelines, %d of them fit (%d of these from real colour descriptions), %d messages to the driver: %d differ\n\n", pipelines, fit, real, parts, differences);

    printTimesHeader();
    // From light to a screen with curves, without tables, because filling those takes much longer than anything else.
    const std::vector<Plan> amd{{Curve, 63, true}, {Factor, 0, true}, {Matrix, 0, true}, {Curve, 63, true}, {Unknown, 0, true}, {Cube, 0, true}, {Curve, 63, true}, {Unknown, 0, true}};
    const auto pq = std::make_shared<ColorDescription>(Colorimetry::BT2020, TransferFunction(TransferFunction::PerceptualQuantizer, 0, 10000), 203, 0, 400, 400);
    const auto srgb = std::make_shared<ColorDescription>(Colorimetry::BT709, TransferFunction(TransferFunction::gamma22, 0, 600), 203, 0, 600, 600);
    const auto pipeline = ColorPipeline::create(pq, srgb, RenderingIntent::RelativeColorimetric, ColorPipeline::InputType::FixedPoint);
    const auto time = [&](auto &&row) {
        DrmAtomicCommit commit(nullptr);
        keep(row.first()->matchPipeline(&commit, pipeline));
    };
    printTimes("HDR film in a window", nanoseconds([&] { time(Before(amd)); }), nanoseconds([&] { time(After(amd)); }));
    return differences != 0;
}
