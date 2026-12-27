// Compares how KWin's original reads the colour profile of a screen with how we do: profiles with all kinds of curves, tables
// and tags, many of them broken, written with the same library that reads them. What comes out has to be the same to the last
// bit, and so do the complaints. The file is whole. See tests/facet/compare.sh.
//
// One kind of mistake is different: the original read past the end of tags that are shorter than they say (the one about the
// white point, tables from XYZ to the screen's colours, and Microsoft's), or that point so far away that the sum doesn't fit
// into 32 bits. compare.sh makes that an exception there, and ours has to say that the profile is broken, or do without.
#include <QtCore>
#include <QtGui>

#include "compare.h"

#include "before/iccprofile.h"
#include "core/iccprofile.h"

#include <QLoggingCategory>

#include <bit>
#include <map>
#include <span>

#include <lcms2.h>

Q_LOGGING_CATEGORY(KWIN_CORE, "core", QtFatalMsg)
using namespace KWin;

struct Outcome
{
    QString complaint;
    QList<quint64> numbers;
    bool past = false; // the end of a tag
};

static quint64 number(double value) { return std::bit_cast<quint64>(std::isnan(value) ? NAN : value); }

template<typename Profile> static Outcome load(const QString &path)
{
    Outcome outcome;
    try {
        const auto profile = Profile::load(path);
        if (!profile) {
            outcome.complaint = profile.error();
            return outcome;
        }
        auto &numbers = outcome.numbers;
        if (!*profile) {
            return outcome;
        }
        const Profile &icc = **profile;
        const auto add = [&](auto... values) { (numbers.append(number(values)), ...); };
        const auto addMaybe = [&](std::optional<double> value) { add(value.has_value(), value.value_or(0)); };
        const auto addColor = [&](const QVector3D &color) { add(color.x(), color.y(), color.z()); };
        for (const XYZ &color : {icc.colorimetry().red(), icc.colorimetry().green(), icc.colorimetry().blue(), icc.colorimetry().white()}) {
            add(color.X, color.Y, color.Z);
        }
        addMaybe(icc.relativeBlackPoint()), addMaybe(icc.maxFALL()), addMaybe(icc.maxCLL());
        add(icc.hasMHC2Tag(), icc.mhc2Matrix().isIdentity());
        for (int i = 0; i < 16; ++i) {
            add(icc.mhc2Matrix().constData()[i]);
        }
        for (const auto &curves : {icc.inverseTransferFunction(), icc.vcgt()}) {
            add(bool(curves), curves && curves->valid());
            for (int i = 0; curves && curves->valid() && i <= 64; ++i) {
                const auto [red, green, blue] = curves->transform(i * 1023, i * 1023, i * 1023);
                add(red, green, blue);
            }
        }
        for (RenderingIntent intent : {RenderingIntent::Perceptual, RenderingIntent::RelativeColorimetric}) {
            const ColorPipeline *table = icc.BToATag(intent);
            add(bool(table));
            if (table) {
                add(table->ops.size());
                for (const ColorOp &op : table->ops) {
                    add(op.operation.index());
                    if (const auto lut = std::get_if<std::shared_ptr<ColorLUT3D>>(&op.operation)) {
                        add((*lut)->xSize(), (*lut)->ySize(), (*lut)->zSize());
                    }
                }
                for (int i = 0; i < 8; ++i) {
                    addColor(table->evaluate(QVector3D(i & 1, i >> 1 & 1, i >> 2) * 0.7f));
                }
            }
        }
    } catch (const std::out_of_range &) {
        outcome = {.past = true};
    }
    return outcome;
}

static cmsToneCurve *curve()
{
    switch (roll(12)) {
    case 0: { // any
        std::array<uint16_t, 9> values;
        std::ranges::generate(values, dice);
        return cmsBuildTabulatedToneCurve16(nullptr, values.size(), values.data());
    }
    case 1: { // falls
        const uint16_t values[] = {65535, 30000, 0};
        return cmsBuildTabulatedToneCurve16(nullptr, 3, values);
    }
    case 2: { // the same everywhere
        const std::array<uint16_t, 5> values{};
        return cmsBuildTabulatedToneCurve16(nullptr, values.size(), values.data());
    }
    case 3 ... 7: { // rises, and may be at its highest long before the end
        std::vector<uint16_t> values(2 + roll(1000));
        const int top = roll(2) ? 65535 : 1 + roll(65535), end = 1 + roll(values.size());
        for (size_t i = 0; i < values.size(); ++i) {
            values[i] = std::min<double>(top, std::pow(i / double(end), 2.2) * top);
        }
        return cmsBuildTabulatedToneCurve16(nullptr, values.size(), values.data());
    }
    default:
        return cmsBuildGamma(nullptr, roll(0.4, 3.0));
    }
}
static std::array<cmsToneCurve *, 3> curves() { return {curve(), curve(), curve()}; }
static void release(std::span<cmsToneCurve *> curves) { std::ranges::for_each(curves, cmsFreeToneCurve); }

// From XYZ to the colours of the screen
static cmsPipeline *table(bool old)
{
    cmsPipeline *all = cmsPipelineAlloc(nullptr, 3, 3);
    const auto addCurves = [&](bool smooth) {
        std::array<cmsToneCurve *, 3> three;
        for (auto &one : three) {
            one = smooth ? cmsBuildGamma(nullptr, roll(0.4, 3.0)) : cmsBuildGamma(nullptr, 1);
        }
        cmsPipelineInsertStage(all, cmsAT_END, cmsStageAllocToneCurves(nullptr, 3, three.data()));
        release(three);
    };
    const auto addMatrix = [&] {
        double matrix[9], offset[3];
        for (double &value : matrix) {
            value = roll(-1.0, 2.0);
        }
        for (double &value : offset) {
            value = roll(-0.2, 0.2);
        }
        cmsPipelineInsertStage(all, cmsAT_END, cmsStageAllocMatrix(nullptr, 3, 3, matrix, old ? nullptr : offset));
    };
    const auto addTable = [&] {
        const int same = 2 + roll(4);
        const uint32_t sizes[] = {uint32_t(same), uint32_t(old ? same : 2 + roll(4)), uint32_t(old ? same : 2 + roll(4))};
        std::vector<uint16_t> values(3 * sizes[0] * sizes[1] * sizes[2]);
        std::ranges::generate(values, dice);
        cmsPipelineInsertStage(all, cmsAT_END, cmsStageAllocCLut16bitGranular(nullptr, sizes, 3, 3, values.data()));
    };
    if (old) {
        addMatrix(), addCurves(true), addTable(), addCurves(true);
        return all;
    }
    const int kind = roll(4);
    addCurves(kind & 1);
    if (kind & 1) {
        addMatrix(), addCurves(true);
    }
    if (kind & 2) {
        addTable(), addCurves(true);
    }
    return all;
}

static void append(QByteArray &to, uint32_t number) { number = qToBigEndian(number), to.append(reinterpret_cast<const char *>(&number), 4); }
static uint32_t fixedPoint(double value) { return int32_t(value * 65536); }

static QByteArray microsoft()
{
    const uint32_t len = roll(3) ? roll(5) : roll(4) ? 256 : dice();
    const bool matrix = roll(3);
    QByteArray tag("MHC2\0\0\0\0", 8);
    append(tag, len);
    append(tag, fixedPoint(roll(4) ? roll(0.0, 2.0) : 0)), append(tag, fixedPoint(roll(4) ? roll(0.0, 4000.0) : 0));
    const uint32_t body = 36, room = matrix ? 48 : 0, curve = std::min(len, 256u) * 4 + 8;
    const bool one = roll(2);
    append(tag, matrix ? roll(20) ? body : dice() : 0);
    for (uint32_t i = 0; i < 3; ++i) {
        append(tag, roll(40) ? body + room + (one ? 0 : i * curve) : roll(2) ? dice() : ~roll(16));
    }
    for (uint32_t i = 0; i < room / 4; ++i) {
        append(tag, fixedPoint(roll(-2.0, 2.0)));
    }
    for (uint32_t i = 0; i < (one ? 1 : 3) * curve / 4; ++i) {
        append(tag, fixedPoint(roll(0.0, 1.0)));
    }
    return roll(8) ? tag : tag.first(roll(tag.size()));
}

static QByteArray profile()
{
    const cmsCIExyY white{roll(0.25, 0.4), roll(0.25, 0.4), 1};
    const bool sane = roll(8);
    const auto near = [&](double value) { return sane ? value + roll(-0.03, 0.03) : roll(0.0, 0.8); };
    const cmsCIExyYTRIPLE primaries{{near(0.64), near(0.33), 1}, {near(0.3), near(0.6), 1}, {near(0.15), near(0.06), 1}};
    auto response = curves();
    if (roll(3)) {
        release(response);
        response.fill(nullptr);
        std::ranges::generate(response, [] { return roll(2) ? cmsBuildGamma(nullptr, roll(1.0, 3.0)) : curve(); });
    }
    cmsHPROFILE made = cmsCreateRGBProfile(&white, &primaries, response.data());
    release(response);
    if (!made) {
        return profile(); // Primaries on a line
    }
    const bool old = roll(2);
    cmsSetProfileVersion(made, old ? 2.1 : 4.3);
    if (!roll(30)) {
        cmsSetDeviceClass(made, cmsSigInputClass);
    } else if (!roll(30)) {
        cmsSetPCS(made, cmsSigLabData);
    } else if (!roll(30)) {
        cmsSetColorSpace(made, cmsSigCmykData);
    }
    if (roll(2)) {
        cmsWriteTag(made, cmsSigChromaticityTag, nullptr);
    }
    for (cmsTagSignature tag : {cmsSigMediaWhitePointTag, cmsSigRedColorantTag, cmsSigRedTRCTag, cmsSigBlueTRCTag}) {
        if (!roll(40)) {
            cmsWriteTag(made, tag, nullptr);
        }
    }
    if (roll(2)) {
        cmsWriteTag(made, cmsSigChromaticAdaptationTag, nullptr);
        if (roll(2)) {
            QByteArray tag("sf32\0\0\0\0", 8);
            for (int i = 0; i < 9; ++i) {
                append(tag, fixedPoint(roll(12) ? (i % 4 == 0) + roll(-0.2, 0.2) : 0));
            }
            tag.truncate(roll(8) ? tag.size() : 1 + roll(tag.size()));
            cmsWriteRawTag(made, cmsSigChromaticAdaptationTag, tag.constData(), tag.size());
        }
    }
    if (roll(2)) {
        const cmsCIEXYZ light{0, roll(3) ? roll(50.0, 1000.0) : 0, 0};
        cmsWriteTag(made, cmsSigLuminanceTag, &light);
    }
    if (!roll(3)) {
        auto calibration = curves();
        cmsWriteTag(made, cmsSigVcgtTag, calibration.data());
        release(calibration);
    }
    for (cmsTagSignature tag : {cmsSigBToA0Tag, cmsSigBToA1Tag}) {
        if (!roll(4)) {
            cmsPipeline *pipeline = table(old);
            cmsWriteTag(made, tag, pipeline);
            cmsPipelineFree(pipeline);
        }
    }
    if (!roll(3)) {
        const QByteArray tag = microsoft();
        if (!tag.isEmpty()) {
            cmsWriteRawTag(made, cmsTagSignature(0x4d484332), tag.constData(), tag.size());
        }
    }
    uint32_t size = 0;
    cmsSaveProfileToMem(made, nullptr, &size);
    QByteArray file(size, 0);
    cmsSaveProfileToMem(made, file.data(), &size);
    cmsCloseProfile(made);
    // The list of tags: how many, and then each with its name, where it is and how long
    if (!roll(4) && file.size() > 132) {
        const uint32_t tags = qFromBigEndian<uint32_t>(file.constData() + 128);
        for (uint32_t i = 0; i < tags && 132 + (i + 1) * 12 <= file.size(); ++i) {
            char *entry = file.data() + 132 + i * 12;
            const uint32_t at = qFromBigEndian<uint32_t>(entry + 4), len = qFromBigEndian<uint32_t>(entry + 8);
            const bool interesting = QByteArrayView(entry, 3) == "B2A" || QByteArrayView(entry, 4) == "chad" || QByteArrayView(entry, 4) == "MHC2";
            if (!interesting || len == 0 || at + len > file.size() || roll(2)) {
                continue;
            }
            if (roll(2)) {
                qToBigEndian(uint32_t(roll(3) ? roll(60) : roll(len)), entry + 8);
            } else {
                file[at + roll(std::min<uint32_t>(len, 60))] = dice();
            }
        }
    }
    return file;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 6000;
    const QString path = QStringLiteral("profile.icc");
    const auto write = [&](const QByteArray &data) {
        QFile file(path);
        if (!file.open(QFile::WriteOnly) || file.write(data) != data.size()) {
            printf("error: no file\n");
            exit(1);
        }
    };
    std::map<QString, int> complaints;
    int whole = 0, past = 0, tables = 0, calibrated = 0;
    const auto compare = [&](const QString &path, int round) {
        const Outcome before = load<OldIccProfile>(path), after = load<IccProfile>(path);
        if (before.past) {
            ++past;
            return;
        }
        ++complaints[before.complaint];
        whole += before.complaint.isEmpty();
        if (before.complaint != after.complaint || before.numbers != after.numbers) {
            if (++differences <= 10) {
                qsizetype i = 0;
                while (i < before.numbers.size() && i < after.numbers.size() && before.numbers[i] == after.numbers[i]) {
                    ++i;
                }
                const auto at = [&](const Outcome &outcome) { return i < outcome.numbers.size() ? std::bit_cast<double>(outcome.numbers[i]) : NAN; };
                printf("profile %d differs: \"%s\" and \"%s\", number %lld of %lld and %lld: %.17g and %.17g\n", round, qPrintable(before.complaint), qPrintable(after.complaint), i, before.numbers.size(), after.numbers.size(), at(before), at(after));
            }
        }
        if (before.numbers.size() > 20) {
            calibrated += std::bit_cast<double>(before.numbers[18]);
            tables += before.numbers.size() > 450;
        }
    };
    compare(QString(), -1), compare(QStringLiteral("not there"), -2);
    for (int round = 0; round < rounds; ++round) {
        dice.seed(round);
        write(profile());
        compare(path, round);
    }
    printf("%d profiles, %d good, %d with a table, %d with Microsoft's tag, %d that made the original read past the end of a tag\n", rounds, whole, tables, calibrated, past);
    for (const auto &[complaint, count] : complaints) {
        printf("  %6d times \"%s\"\n", count, qPrintable(complaint));
    }
    printf("%d differ\n", differences);

    printTimesHeader();
    for (int kind = 0; kind < 3; ++kind) {
        const cmsCIExyY white{0.3127, 0.329, 1};
        const cmsCIExyYTRIPLE primaries{{0.64, 0.33, 1}, {0.3, 0.6, 1}, {0.15, 0.06, 1}};
        cmsToneCurve *gamma = cmsBuildGamma(nullptr, 2.2), *three[] = {gamma, gamma, gamma};
        cmsHPROFILE made = cmsCreateRGBProfile(&white, &primaries, three);
        cmsFreeToneCurve(gamma);
        if (kind == 1) {
            dice.seed(5);
            cmsPipeline *pipeline = table(false);
            cmsWriteTag(made, cmsSigBToA1Tag, pipeline);
            cmsPipelineFree(pipeline);
        } else if (kind == 2) {
            QByteArray tag("MHC2\0\0\0\0", 8);
            for (uint32_t number : {4096u, 0u, 400u << 16, 36u, 84u, 84u, 84u}) {
                append(tag, number);
            }
            for (int i = 0; i < 12 + 2 + 4096; ++i) {
                append(tag, fixedPoint(i < 12 ? i % 5 == 0 : (i - 14) / 4096.0));
            }
            cmsWriteRawTag(made, cmsTagSignature(0x4d484332), tag.constData(), tag.size());
        }
        cmsSaveProfileToFile(made, "profile.icc");
        cmsCloseProfile(made);
        const char *names[] = {"a profile with curves", "with a table", "with Microsoft's tag"};
        printTimes(names[kind], nanoseconds([&] { keep(OldIccProfile::load(path)); }), nanoseconds([&] { keep(IccProfile::load(path)); }));
    }
    return differences != 0;
}
