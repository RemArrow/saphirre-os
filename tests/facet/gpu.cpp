// Shows made-up and recorded graphics cards to KWin's original detection and to ours. The names and
// limits that the original looks for are read out of its source, so none is forgotten.
//
// Not compared, because the original reads past the end of a list there: a version that ends with "Mesa" or the name of
// the driver, one of two words or with an empty third word from ATI, and a renderer with "Gallium" or "Mesa DRI R" that has too few words. With
// "Mesa DRI R" it also looks at memory that it has given back, which tests/facet/compare.sh puts right.
#include <QtCore>
#include <set>

#include "compare.h"

#include "opengl/glplatform.h"
// Both have the same names, so the original is declared here in a namespace of its own.
#define KWin Original
#include "original/opengl/glplatform.h"
#undef KWin

static QByteArray pick(const QList<QByteArray> &list) { return list[roll(list.size())]; }

// Everything in the original's source that fits.
static QList<QByteArray> inSource(const char *pattern)
{
    QFile source("original/opengl/glplatform.cpp");
    if (!source.open(QIODevice::ReadOnly)) {
        qFatal("no original");
    }
    const QString text = QString::fromUtf8(source.readAll());
    QList<QByteArray> result;
    for (auto match = QRegularExpression(pattern).globalMatch(text); match.hasNext();) {
        result << match.next().captured(1).toLatin1();
    }
    return result;
}
static const QList<QByteArray> names = inSource("(?:contains|QStringLiteral|QLatin1StringView|== |startsWith)\\(?\"([^\"]+)\"");
static const QList<QByteArray> limits = inSource("(?:[<>]=?|==) (\\d{3,4})\\b");

static QList<QByteArray> recorded(const QByteArray &key)
{
    QList<QByteArray> result;
    const QDir folder("/src/facet/autotests/effect/data/glplatform");
    for (const QString &name : folder.entryList(QDir::Files)) {
        QFile file(folder.filePath(name));
        if (file.open(QIODevice::ReadOnly)) {
            for (const QByteArray &line : file.readAll().split('\n')) {
                if (line.startsWith(key + '=')) {
                    result << line.mid(key.size() + 1);
                }
            }
        }
    }
    return result;
}

static QByteArray number()
{
    return QByteArray::number(roll(2) ? pick(limits).toInt() + roll(3) - 1 : roll(roll(3) ? 10000 : 1000)) + pick({"", "", "", "M", " M", "0", "/PCIe/SSE2", "_", "GS"});
}

static QByteArray renderer(const QList<QByteArray> &known)
{
    const auto words = [&](int count) {
        QByteArray text;
        for (int i = 0; i < count; ++i) {
            text += (i ? pick({" ", " ", " ", "", "(", "/"}) : QByteArray()) + (roll(4) ? pick(names) : number());
        }
        return text;
    };
    switch (roll(10)) {
    case 0:
        return pick(known);
    case 1:
        return "Gallium 0.4 on " + pick({"AMD ", "ATI ", ""}) + words(1) + " (DRM 2.43.0, LLVM 3.8.0)";
    case 2:
        return "Mesa DRI " + pick({"R100", "R200", "R300", "R600", "R500"}) + " (" + words(1) + " 94B3) 20090101" + pick({"", " DRI2"});
    case 3:
        return pick({"", "NVIDIA "}) + "GeForce" + pick({" ", " ", "", "2 ", "3 ", "4 "}) + pick({"", "FX ", "PCX ", "Go ", "G ", "GT ", "GTX ", "GTS ", "RTX ", "MX "}) + number() + pick({"", " GeForce 8800"});
    case 4: {
        QByteArray code = pick({"", "", "", " ", "x", "0x", "-", "nv "}) + "NV";
        for (int i = roll(8) ? 2 : roll(5); i > 0; --i) {
            code += "0123456789ABCDEF,Gx"[roll(roll(8) ? 16 : 19)];
        }
        return code + pick({"", "", "", " ", "_", "a", " NV40"});
    }
    case 5:
        return pick({"Radeon ", "ATI Radeon ", "Mobility", ""}) + pick({"HD ", "X", "", "R9 ", "HD"}) + number() + pick({"", " X600", " 9200", " HD 4850"});
    case 6:
        return "Adreno" + pick({" (TM) ", " ", "", " (TM)  ", " TM +", " TM -"}) + number();
    case 7:
        return pick({"virgl", "Software Rasterizer", "Chromium", "llvmpipe (LLVM 10.0.1, 256 bits)", "softpipe", "SVGA3D; build: RELEASE", "VC4 V3D 2.1", "VC4 V3D 2.6", "V3D 4.2", "V3D 7.1", "Mali 400", "Mali-G57 (Panfrost)"});
    default:
        return words(1 + roll(4));
    }
}

static QByteArray version(const QList<QByteArray> &known)
{
    if (roll(3) == 0) {
        return pick(known);
    }
    QList<QByteArray> words;
    for (int i = roll(6); i >= 0; --i) {
        words << pick({"4.6", "3.1.13399", "(Core", "Profile)", "Mesa", "Mesa", "NVIDIA", "Chromium", "20.3.3", "26.3.2-arch1.1", "620.85.02", "", "OpenGL", "ES", "99999999999.3", "5..7", "0.0", "1.2.3.4", "v7", "."});
    }
    return words.join(' ');
}

// Whether the original finds every word that it looks for.
static bool isLongEnough(const QByteArray &version, const QByteArray &renderer, const QByteArray &vendor)
{
    const auto words = version.split(' ');
    for (const char *name : {"Mesa", "NVIDIA", "Chromium"}) {
        if (words.indexOf(name) == words.size() - 1) {
            return false;
        }
    }
    if ((renderer.startsWith("Mesa DRI R") || renderer.contains("Gallium")) && renderer.count(' ') < 4) {
        return false;
    }
    return vendor != "ATI Technologies Inc." || words.size() == 1 || (words.size() > 2 && !words[2].isEmpty());
}

template<typename Platform>
static auto everything(const Platform &gl)
{
    const auto version = [](const auto &version) { return std::tuple(version.majorVersion(), version.minorVersion(), version.patchVersion(), version.toByteArray()); };
    return std::tuple(int(gl.driver()), int(gl.chipClass()), version(gl.glVersion()), version(gl.glslVersion()), version(gl.mesaVersion()), version(gl.driverVersion()),
                      int(gl.recommendedCompositor()), gl.isLooseBinding(), gl.isVirtualMachine(), gl.preferBufferSubData(), gl.isMesaDriver());
}

int main()
{
    const QList<QByteArray> renderers = recorded("Renderer"), versions = recorded("Version");
    const QList<QByteArray> vendors{"ATI Technologies Inc.", "NVIDIA Corporation", "Qualcomm", "Humper", "X.Org R300 Project", "X.Org", "AMD", "nouveau", "VMware, Inc.", "Intel", "Panfrost", "Mesa/X.org", ""};
    if (names.size() < 200 || limits.size() < 30 || renderers.size() < 30 || versions.size() < 30) {
        qFatal("too few examples: %lld names, %lld limits, %lld renderers, %lld versions", names.size(), limits.size(), renderers.size(), versions.size());
    }
    std::set<int> drivers, classes;
    int cards = 0;
    while (cards < 1000000) {
        const QByteArray gl = version(versions), glsl = version(versions), card = renderer(renderers);
        const bool match = roll(3), nvidia = card.contains("GeForce") || card.contains("NV");
        const QByteArray vendor = match && nvidia ? "NVIDIA Corporation" : match && card.contains("Adreno") ? "Qualcomm" : match && card.contains("Radeon") ? "ATI Technologies Inc." : pick(vendors);
        if (!isLongEnough(gl, card, vendor)) {
            continue;
        }
        ++cards;
        const auto before = everything(Original::GLPlatform(gl, glsl, card, vendor));
        const auto after = everything(KWin::GLPlatform(gl, glsl, card, vendor));
        drivers.insert(std::get<0>(before));
        classes.insert(std::get<1>(before));
        if (before != after && ++differences <= 10) {
            printf("differs: \"%s\" \"%s\" \"%s\": driver %d %d, class %d %d\n", gl.constData(), card.constData(), vendor.constData(),
                   std::get<0>(before), std::get<0>(after), std::get<1>(before), std::get<1>(after));
        }
    }
    for (int i = 0; i < 100001; ++i) {
        differences += Original::GLPlatform::driverToString8(Original::Driver(i % 64)) != KWin::GLPlatform::driverToString8(KWin::Driver(i % 64));
        differences += Original::GLPlatform::chipClassToString8(Original::ChipClass(i)) != KWin::GLPlatform::chipClassToString8(KWin::ChipClass(i));
    }
    printf("%d cards, %zu drivers, %zu generations: %d differ\n\n", cards, drivers.size(), classes.size(), differences);

    printTimesHeader();
    const auto time = [](const char *name, const char *version, const char *renderer, const char *vendor) {
        printTimes(name, nanoseconds([&] { keep(Original::GLPlatform(version, "4.60", renderer, vendor)); }),
                   nanoseconds([&] { keep(KWin::GLPlatform(version, "4.60", renderer, vendor)); }));
    };
    time("Intel", "4.6 (Compatibility Profile) Mesa 26.3.2", "Mesa Intel(R) UHD Graphics 620 (KBL GT2)", "Intel");
    time("NVIDIA", "4.6.0 NVIDIA 620.85.02", "GeForce GTX 970/PCIe/SSE2", "NVIDIA Corporation");
    time("AMD", "4.6 (Core Profile) Mesa 26.3.2", "AMD Radeon RX 5700 XT (NAVI10, DRM 3.40.0)", "AMD");
    return differences != 0;
}
