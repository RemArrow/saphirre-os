// Compares KWin's original choice of what draws, its table of pixel formats and a few small answers about screens with ours:
// which renderer fits a graphics card, how paths and names from outside are read, how the brightness follows the light, and
// which size a turned screen has. The table is the whole file core/drm_formats.cpp and has to go through a loop in the same
// order too, since Vulkan's formats are asked for in that order. The rest is cut out. See tests/facet/compare.sh.
#include <epoxy/gl.h> // before Qt's

#include <QtCore>
#include <QtGui>

#include "compare.h"

#define KWin Original
#include "original/core/drm_formats.h"
#include "original/core/region.h"
#undef KWin
#include "core/drm_formats.h"
#include "core/regionbridge.h"
#include "facet/choice.h"
#include "facet/displaystore.h"
#include "facet/render.h"
#include "facet/transform.h"

#include <cmath>
#include <map>
#include <ranges>
#include <span>

// A device of the kernel. Two are the same if their numbers are.
struct Device
{
    int bustype;
    int number;
};
using drmDevicePtr = Device *;
enum {
    DRM_BUS_PCI = 0,
    DRM_BUS_PLATFORM = 2,
};
static int drmDevicesEqual(Device *a, Device *b) { return a->number == b->number; }

struct DrmDevice
{
    Device device;
    bool shows;
    std::optional<int> busType() const { return device.bustype < 0 ? std::nullopt : std::optional(device.bustype); }
    Device *libdrmDevice() const { return const_cast<Device *>(&device); }
    bool isKMS() const { return shows; }
};
struct Drawer
{
    bool software;
    bool isSoftwareRenderer() const { return software; }
};
struct RenderDevice
{
    std::optional<DrmDevice> device;
    Drawer opengl;
    std::optional<Drawer> vulkan;
    dev_t id;
    const DrmDevice *drmDevice() const { return device ? &*device : nullptr; }
    const Drawer *eglDisplay() const { return &opengl; }
    const Drawer *vulkanDevice() const { return vulkan ? &*vulkan : nullptr; }
    dev_t deviceId() const { return id; }
};
struct Monitor
{
    bool valid;
    QByteArray manufacturer, name;
    bool isValid() const { return valid; }
    QByteArray eisaId() const { return manufacturer; }
    QByteArray monitorName() const { return name; }
};

// The classes that the functions belong to
#define CLASSES \
    using RenderDevice = ::RenderDevice; \
    using Edid = ::Monitor; \
    struct GpuManager \
    { \
        std::vector<std::unique_ptr<RenderDevice>> m_renderDevices; \
        static QStringList splitPathList(const QString &input); \
        RenderDevice *findCompatibleRenderDevice(drmDevicePtr device) const; \
    }; \
    struct BackendOutput \
    { \
        struct \
        { \
            OutputTransform transform; \
        } m_state; \
        struct \
        { \
            Edid edid; \
        } m_information; \
        QSize orientateSize(const QSize &size) const; \
        bool isDdcCiKnownBroken() const; \
    }; \
    struct LogicalOutput \
    { \
        OutputTransform m_transform; \
        OutputTransform transform() const { return m_transform; } \
        QSize orientateSize(const QSize &size) const; \
    };

namespace Original
{
#include "OutputTransform.h"
#include "original-transform.inc"
#include "types.inc"
CLASSES
#include "original.inc"
}
namespace KWin
{
#include "ours-transform.inc"
namespace Cut
{
#include "types.inc"
CLASSES
#include "ours.inc"
}
}

template<typename T> static void check(const char *what, const T &before, const T &after)
{
    if (before != after && ++differences <= 20) {
        QString a, b;
        QDebug(&a) << before, QDebug(&b) << after;
        printf("%s: original %s, ours %s\n", what, qPrintable(a), qPrintable(b));
    }
}

template<typename Manager> static void fill(Manager &manager)
{
    for (int i = roll(6); i > 0; --i) {
        auto &one = manager.m_renderDevices.emplace_back(std::make_unique<RenderDevice>());
        if (roll(4)) {
            const int kinds[] = {DRM_BUS_PCI, DRM_BUS_PLATFORM, DRM_BUS_PLATFORM, -1};
            one->device = DrmDevice{{kinds[roll(4)], roll(3)}, roll(2) == 0};
        }
        one->opengl.software = !roll(3);
        if (roll(3)) {
            one->vulkan = Drawer{!roll(3)};
        }
        one->id = roll(3) ? roll(3) : (dev_t(dice()) << 32 | dice());
    }
}

static QString letters(std::initializer_list<const char *> pieces, int most)
{
    QString text;
    for (int i = roll(most); i > 0; --i) {
        text += QString::fromUtf8(pieces.begin()[roll(pieces.size())]);
    }
    return text;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 2000000;

    const auto &before = Original::FormatInfo::s_knownFormats;
    const auto &after = KWin::FormatInfo::s_knownFormats;
    check("formats", before.size(), after.size());
    const auto numbers = [](const auto &pair) {
        const auto &[key, info] = pair;
        return QList<qint64>{key, info.drmFormat, info.bitsPerColor, info.alphaBits, info.bitsPerPixel, info.openglFormat, info.vulkanFormat, info.floatingPoint, info.yuv};
    };
    for (const auto &[old, ours] : std::views::zip(before, after)) {
        check("a format", numbers(old), numbers(ours));
        check("its number", bool(Original::FormatInfo::get(old.first)), bool(KWin::FormatInfo::get(old.first)));
        for (uint32_t format : {old.first, old.first | DRM_FORMAT_BIG_ENDIAN, old.first ^ 0x80}) {
            check("its name", Original::FormatInfo::drmFormatName(format), KWin::FormatInfo::drmFormatName(format));
        }
    }
    printf("%zu formats\n", before.size());

    int found = 0;
    for (int round = 0; round < rounds; ++round) {
        const uint32_t format = dice();
        check("a name", Original::FormatInfo::drmFormatName(format), KWin::FormatInfo::drmFormatName(format));
        check("whether it's known", Original::FormatInfo::get(format).has_value(), KWin::FormatInfo::get(format).has_value());

        const auto seed = dice();
        Original::GpuManager old;
        KWin::Cut::GpuManager ours;
        dice.seed(seed), fill(old);
        dice.seed(seed), fill(ours);
        Device device{roll(2) ? DRM_BUS_PCI : DRM_BUS_PLATFORM, roll(3)};
        const auto place = [&](const auto &manager) {
            const RenderDevice *best = manager.findCompatibleRenderDevice(&device);
            const auto at = std::ranges::find(manager.m_renderDevices, best, &std::unique_ptr<RenderDevice>::get);
            return best ? at - manager.m_renderDevices.begin() : -1;
        };
        const auto best = place(old);
        found += best >= 0;
        check("what draws", best, place(ours));

        const QString paths = letters({":", "\\", "\\:", "a", "/dev/dri/card0", "\u00e4"}, 9);
        check("paths", Original::GpuManager::splitPathList(paths), KWin::Cut::GpuManager::splitPathList(paths));
        const QString name = letters({"(TM)", "(R)", "(", ")", " ", "\t", "\u00a0", "\u3000", "AMD", "R", "\u00ae", "\U0001f600"}, 9);
        check("a card's name", Original::prettify(name), KWin::Cut::prettify(name));

        Original::AutoBrightnessCurve oldCurve;
        KWin::Cut::AutoBrightnessCurve ourCurve;
        const bool rough = roll(2);
        const auto light = [&] {
            return rough ? roll(8) * 10.0 : roll(0.0, 1000.0);
        };
        for (int i = roll(8); i > 0; --i) {
            const double lux = light(), brightness = rough ? roll(6) / 5.0 : roll(0.0, 1.0);
            oldCurve.adjust(brightness, lux), ourCurve.adjust(brightness, lux);
        }
        for (int i = 0; i < 4; ++i) {
            const double lux = light() + (roll(3) ? 0 : 5);
            // To the last digit
            check("brightness", std::bit_cast<quint64>(oldCurve.sample(lux)), std::bit_cast<quint64>(ourCurve.sample(lux)));
        }

        const QSize size(roll(9) - 1, int(dice()));
        const int turn = roll(8);
        const Original::BackendOutput oldScreen{{Original::OutputTransform(Original::OutputTransform::Kind(turn))}, {{roll(5) != 0, roll(3) ? "SAM" : "DEL", roll(3) ? "Odyssey G5" : roll(2) ? "LS24D60xU" : "Odyssey"}}};
        const KWin::Cut::BackendOutput ourScreen{{KWin::OutputTransform(KWin::OutputTransform::Kind(turn))}, {oldScreen.m_information.edid}};
        check("a turned screen", oldScreen.orientateSize(size), ourScreen.orientateSize(size));
        check("broken brightness", oldScreen.isDdcCiKnownBroken(), ourScreen.isDdcCiKnownBroken());
        check("a turned screen for windows", Original::LogicalOutput{oldScreen.m_state.transform}.orientateSize(size), KWin::Cut::LogicalOutput{ourScreen.m_state.transform}.orientateSize(size));
    }
    printf("%d rounds, %d with something that draws\n%d differ\n", rounds, found, differences);

    printTimesHeader();
    dice.seed(3);
    Original::GpuManager old;
    KWin::Cut::GpuManager ours;
    for (int i = 0; i < 3; ++i) {
        const RenderDevice one{DrmDevice{{DRM_BUS_PLATFORM, i}, i == 0}, {false}, Drawer{false}, dev_t(i)};
        old.m_renderDevices.push_back(std::make_unique<RenderDevice>(one)), ours.m_renderDevices.push_back(std::make_unique<RenderDevice>(one));
    }
    Device device{DRM_BUS_PLATFORM, 1};
    printTimes("what draws", nanoseconds([&] { keep(old.findCompatibleRenderDevice(&device)); }), nanoseconds([&] { keep(ours.findCompatibleRenderDevice(&device)); }));
    uint32_t format = DRM_FORMAT_XRGB8888;
    printTimes("a format's name", nanoseconds([&] { keep(Original::FormatInfo::drmFormatName(format)); }), nanoseconds([&] { keep(KWin::FormatInfo::drmFormatName(format)); }));
    printTimes("find a format", nanoseconds([&] { keep(Original::FormatInfo::get(format)); }), nanoseconds([&] { keep(KWin::FormatInfo::get(format)); }));
    const QString name = QStringLiteral("AMD Radeon(TM) Graphics (radeonsi, renoir)");
    printTimes("a card's name", nanoseconds([&] { keep(Original::prettify(name)); }), nanoseconds([&] { keep(KWin::Cut::prettify(name)); }));
    Original::AutoBrightnessCurve oldCurve;
    KWin::Cut::AutoBrightnessCurve ourCurve;
    for (int i = 1; i < 6; ++i) {
        oldCurve.adjust(i / 5.0, i * 100), ourCurve.adjust(i / 5.0, i * 100);
    }
    printTimes("brightness", nanoseconds([&] { keep(oldCurve.sample(250)); }), nanoseconds([&] { keep(ourCurve.sample(250)); }));
    const Original::LogicalOutput oldScreen{Original::OutputTransform(Original::OutputTransform::Rotate90)};
    const KWin::Cut::LogicalOutput ourScreen{KWin::OutputTransform(KWin::OutputTransform::Rotate90)};
    QSize size(1920, 1080);
    printTimes("a turned screen", nanoseconds([&] { size = oldScreen.orientateSize(size), keep(size); }), nanoseconds([&] { size = ourScreen.orientateSize(size), keep(size); }));
    return differences != 0;
}
