// Small choices about what the system says, with KWin's original code and with ours: the order of the graphics cards, the side of the
// screen that is up, and what the planes of a card are good for. The functions are cut out of udev.cpp, orientationsensor.cpp and
// drm_layer.cpp. See tests/facet/compare.sh.
#include <QtCore>

#include <algorithm>
#include <memory>

#include "compare.h"
#include "facet/choice.h"
#include "facet/crtcs.h"
#include "facet/displays.h"

static int warnings = 0;
Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtWarningMsg)

namespace KWin
{
#include "choices-types.inc"

struct UdevDevice
{
    int number;
    bool usb, boot;
    bool isHotpluggable() const { return usb; }
    bool isBootVga() const { return boot; }
};
static std::vector<UdevDevice> theCards;
struct Udev;
struct UdevEnumerate
{
    enum class Match { SubSystem, SysName };
    explicit UdevEnumerate(Udev *) {}
    void addMatch(Match, const char *) {}
    void scan() {}
    std::vector<std::unique_ptr<UdevDevice>> find()
    {
        std::vector<std::unique_ptr<UdevDevice>> all;
        for (const UdevDevice &card : theCards) {
            all.push_back(std::make_unique<UdevDevice>(card));
        }
        return all;
    }
};
struct Udev
{
    bool m_udev = true;
};

struct Property
{
    bool valid;
    uint64_t now, min, max;
    bool isValid() const { return valid; }
    uint64_t value() const { return now; }
    uint64_t minValue() const { return min; }
    uint64_t maxValue() const { return max; }
};
using DrmProperty = Property;
struct DrmDevice
{
    bool virtualMachine;
    bool isVirtualMachine() const { return virtualMachine; }
};
struct DrmGpu
{
    DrmDevice *device;
    DrmDevice *drmDevice() const { return device; }
};
struct DrmPlane
{
    enum class TypeIndex { Overlay = 0, Primary = 1, Cursor = 2 };
    struct
    {
        TypeIndex kind;
        TypeIndex enumValue() const { return kind; }
    } type;
    Property zpos;
    DrmGpu *card;
    DrmGpu *gpu() const { return card; }
};
struct DrmOutputLayer
{
    DrmOutputLayer(void *, OutputLayerType type) : all{int(type)} {}
    DrmOutputLayer(void *, OutputLayerType type, int height, int min, int max) : all{int(type), height, min, max} {}
    std::vector<int> all;
};

#define WORLD \
    struct Udev : KWin::Udev \
    { \
        std::vector<std::unique_ptr<UdevDevice>> listGPUs(); \
    }; \
    struct UdevEnumerate : KWin::UdevEnumerate \
    { \
        using KWin::UdevEnumerate::UdevEnumerate; \
    }; \
    struct OrientationSensorSubscription \
    { \
        AccelerometerOrientation m_reading = AccelerometerOrientation::Undefined; \
        int changes = 0; \
        void readingChanged() { ++changes; } \
        void setReading(const QString &reading); \
    }; \
    struct DrmPipelineLayer : DrmOutputLayer \
    { \
        explicit DrmPipelineLayer(DrmPlane *plane); \
        explicit DrmPipelineLayer(DrmPlane::TypeIndex type); \
        DrmPlane *m_plane = nullptr; \
    };

namespace Original
{
WORLD
#include "choices-old.inc"
}
namespace Ours
{
WORLD
#include "choices-new.inc"
}
}
using namespace KWin;

int main(int argc, char **argv)
{
    qInstallMessageHandler([](QtMsgType, const QMessageLogContext &, const QString &) { ++warnings; });
    const int rounds = argc > 1 ? atoi(argv[1]) : 300000;
    int cards = 0, sides = 0, planes = 0;
    Original::Udev before;
    Ours::Udev after;
    for (int round = 0; round < rounds; ++round) {
        theCards.clear();
        // The kernel's names have one digit, so there are never more than ten.
        for (int i = roll(11); i > 0; --i) {
            theCards.push_back({i, roll(3) == 0, roll(3) == 0});
        }
        const auto old = before.listGPUs(), now = after.listGPUs();
        cards += !std::ranges::equal(old, now, {}, &UdevDevice::number, &UdevDevice::number);
    }
    Original::OrientationSensorSubscription was;
    Ours::OrientationSensorSubscription is;
    for (int round = 0; round < rounds; ++round) {
        QString name = QStringList{"normal", "bottom-up", "left-up", "right-up", "undefined", "", "face-up", "NORMAL", "normal ", "\u00e4"}[roll(10)];
        if (roll(50) == 0) {
            name.append(QChar(roll(65536)));
        }
        warnings = 0;
        was.setReading(name);
        const int one = std::exchange(warnings, 0);
        is.setReading(name);
        if ((was.m_reading != is.m_reading || was.changes != is.changes || one != warnings) && ++sides < 5) {
            printf("\"%s\": %d %d, changes %d %d, warnings %d %d\n", qPrintable(name), int(was.m_reading), int(is.m_reading), was.changes, is.changes, one, warnings);
        }
    }
    for (int round = 0; round < rounds; ++round) {
        const auto number = [] { return roll(10) ? uint64_t(roll(256)) : uint64_t(dice()) << 32 | dice(); };
        DrmDevice device{roll(2) == 0};
        DrmGpu gpu{&device};
        const auto kind = DrmPlane::TypeIndex(roll(3));
        DrmPlane plane{{kind}, {roll(2) == 0, number(), number(), number()}, &gpu};
        planes += Original::DrmPipelineLayer(&plane).all != Ours::DrmPipelineLayer(&plane).all;
        planes += Original::DrmPipelineLayer(kind).all != Ours::DrmPipelineLayer(kind).all;
    }
    printf("%d orders of cards, %d differ\n%d sides, %d differ\n%d planes, %d differ\n", rounds, cards, rounds, sides, rounds, planes);

    theCards = {{0, false, false}, {1, false, true}, {2, true, false}};
    printTimesHeader();
    printTimes("order three cards", nanoseconds([&] { keep(before.listGPUs()); }), nanoseconds([&] { keep(after.listGPUs()); }));
    return cards || sides || planes;
}
