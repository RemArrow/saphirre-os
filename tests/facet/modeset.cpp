// What the driver is told about screens and pictures, with KWin's original code and with ours. All of DrmPipeline is cut
// out of both and gets a made-up driver, which has some of the properties, knows some of their values, and refuses
// whatever it likes. Both sides get the same wishes, and everything that the kernel would be told is written down in
// order. See tests/facet/compare.sh.
//
// Ours does this on purpose:
// - A level above 4 for saving power with the backlight isn't told to the driver. The original looks it up in a table
//   that has none, and reads whatever is there. The settings can't have one, but a broken file with them could.
// - The flags of a property that the driver doesn't have are 0, instead of whatever was in memory.
// - When there is no memory for what an HDR display has to know, nothing is told. The original switches HDR off for the
//   display and sends HDR pictures all the same. The driver here only does that where ours is checked.
// - When a card without atomic modesetting refuses a test, the screen gets its last settings again, but the next test is
//   still about the wanted ones. The original goes on with the last ones, and ends with a screen that has a CRTC and no
//   layers.
// - When such a card says yes, the test alone doesn't make the wanted settings the last ones, so that everything can still
//   go back. Whether the CRTC has to be set is asked of what is really on the screen.
// - When such a card can't switch the display to HDR or to its colors, or back from what we have told it, the settings are
//   refused. The original goes on.
// - The same when it doesn't switch off a screen that isn't used anymore, which would go on with its last picture.
// - When it doesn't even take back the last settings, the original doesn't notice. Ours reads again what it has, and sets the
//   mode with the next picture in any case.
//   compare.sh corrects these five in the original too.
#define QT_NO_DEBUG // as KWin is built for use, without Q_ASSERT
#include <QtCore>
#include <drm_mode.h>
#include <expected>
#include <map>
#include <ranges>
#include <span>
#include <xf86drmMode.h>

#include "compare.h"
#include "core/colorpipeline.h"
#include "core/colorlut3d.h"
#include "core/colorspace.h"
#include "core/colortransformation.h"
#include "core/rect.h"
#include "effect/globals.h"
#include "facet/modeset.h"

#undef qCDebug
#define qCDebug(category, ...) QNoDebug()
#undef qCWarning
#define qCWarning(category, ...) QNoDebug()
#undef Q_ENUM
#define Q_ENUM(type)

// Nobody here has a colour profile, but the code around it wants to be linked with these.
QVector3D KWin::ColorTransformation::transform(QVector3D in) const { return in; }
QVector3D KWin::ColorLUT3D::sample(const QVector3D &in) { return in; }

using namespace KWin;
using namespace std::chrono_literals;
#include "modeset-types.inc"

struct Entry
{
    const char *what;
    std::vector<uint64_t> numbers;
    bool operator==(const Entry &other) const { return !strcmp(what, other.what) && numbers == other.numbers; }
};
static std::vector<Entry> *journal = nullptr;
static void note(const char *what, std::initializer_list<uint64_t> numbers)
{
    if (journal) {
        journal->push_back({what, numbers});
    }
}
static void note(const char *what, const std::vector<uint64_t> &numbers)
{
    if (journal) {
        journal->push_back({what, numbers});
    }
}

struct Driver
{
    uint32_t seed = 0, moody = 0; // how many of 100 questions it refuses
    int asked = 0, blobs = 0;
    bool noBlobs = false;
    int refuses()
    {
        uint64_t x = (uint64_t(++asked) + 77) * 0x9e3779b97f4a7c15 ^ seed * 0xbf58476d1ce4e5b9;
        x = (x ^ x >> 31) * 0x94d049bb133111eb;
        return (x >> 33) % 100 < moody ? (x >> 50 & 1 ? EINVAL : EACCES) : 0;
    }
};

struct Card
{
    struct Property
    {
        std::shared_ptr<drmModePropertyRes> kernels;
        uint64_t value = 0;
        std::vector<drm_mode_property_enum> names;
        std::vector<uint64_t> range;
    };
    std::map<std::pair<uint32_t, QByteArray>, Property> properties;
    bool atomic = true, internal = false, supportsPQ = true;
    int maker = 0, planes = 2, ways = 1;
    uint32_t seed = 0, moody = 0, clock = 0;
    std::optional<Colorimetry> colors;
    std::optional<double> averageLuminance;
    double minLuminance = 0;

    const Property *property(uint32_t object, const QByteArray &name) const
    {
        const auto it = properties.find({object, name});
        return it == properties.end() ? nullptr : &it->second;
    }
};

struct Wish
{
    struct Layer
    {
        bool enabled, buffer;
        QPointF hotspot;
        int height, transform;
        RectF source;
        Rect target;
        QSize size;
        ColorPipeline colors{};
        std::shared_ptr<ColorDescription> color;
    };
    std::vector<Layer> layers;
    QSize size;
    uint32_t clock;
    int flags;
    uint32_t backlightSaving;
    bool accurate, crtc, active, enabled, hdr, wide;
    double sharpness;
    QByteArray scaling;
    PresentationMode presentation;
    uint32_t overscan, bits;
    int rgb, content;
    ColorPipeline colors{};
};
struct Event
{
    int what;
    bool frame;
    uint32_t layers;
};
static const char *const names[]{"test of a modeset", "modeset", "test", "test of a frame", "frame", "only a layer", "changes applied", "changes taken back", "legacy modeset", "turned planes"};

namespace Before
{
#define ORIGINAL
#include "modeset-world.h"
#undef ORIGINAL
}
namespace After
{
#include "modeset-world.h"
}

static bool rarely(int often = 12) { return roll(often) == 0; }
static double fraction() { return dice() / double(dice.max()); }

// All properties, with the names of their values
struct Kind
{
    uint32_t object, flags;
    const char *name;
    std::vector<const char *> values;
};
static const std::vector<Kind> kinds{
    {1, DRM_MODE_PROP_RANGE, "CRTC_ID", {}},
    {1, DRM_MODE_PROP_ENUM, "DPMS", {}},
    {1, DRM_MODE_PROP_RANGE, "overscan", {}},
    {1, DRM_MODE_PROP_ENUM, "underscan", {"off", "on", "auto"}},
    {1, DRM_MODE_PROP_RANGE, "underscan vborder", {}},
    {1, DRM_MODE_PROP_RANGE, "underscan hborder", {}},
    {1, DRM_MODE_PROP_ENUM, "Broadcast RGB", {"Automatic", "Full", "Limited 16:235"}},
    {1, DRM_MODE_PROP_RANGE, "max bpc", {}},
    {1, DRM_MODE_PROP_ENUM, "link-status", {"Good", "Bad"}},
    {1, DRM_MODE_PROP_ENUM, "content type", {"No Data", "Graphics", "Photo", "Cinema", "Game"}},
    {1, DRM_MODE_PROP_BLOB, "HDR_OUTPUT_METADATA", {}},
    {1, DRM_MODE_PROP_ENUM, "scaling mode", {"None", "Full", "Center", "Full aspect"}},
    {1, DRM_MODE_PROP_ENUM, "Colorspace", {"Default", "BT709_YCC", "opRGB", "BT2020_RGB", "BT2020_YCC"}},
    {1, DRM_MODE_PROP_ENUM, "adaptive backlight modulation", {"sysfs", "off", "min", "bias min", "bias max", "max"}},
    {2, DRM_MODE_PROP_BLOB, "MODE_ID", {}},
    {2, DRM_MODE_PROP_RANGE, "ACTIVE", {}},
    {2, DRM_MODE_PROP_RANGE, "VRR_ENABLED", {}},
    {2, DRM_MODE_PROP_BLOB, "GAMMA_LUT", {}},
    {2, DRM_MODE_PROP_BLOB, "CTM", {}},
    {2, DRM_MODE_PROP_BLOB, "DEGAMMA_LUT", {}},
    {2, DRM_MODE_PROP_RANGE, "SHARPNESS_STRENGTH", {}},
    {3, DRM_MODE_PROP_RANGE, "CRTC_ID", {}},
    {3, DRM_MODE_PROP_RANGE, "FB_ID", {}},
    {3, DRM_MODE_PROP_RANGE, "SRC_X", {}},
    {3, DRM_MODE_PROP_RANGE, "SRC_Y", {}},
    {3, DRM_MODE_PROP_RANGE, "SRC_W", {}},
    {3, DRM_MODE_PROP_RANGE, "SRC_H", {}},
    {3, DRM_MODE_PROP_SIGNED_RANGE, "CRTC_X", {}},
    {3, DRM_MODE_PROP_SIGNED_RANGE, "CRTC_Y", {}},
    {3, DRM_MODE_PROP_RANGE, "CRTC_W", {}},
    {3, DRM_MODE_PROP_RANGE, "CRTC_H", {}},
    {3, DRM_MODE_PROP_BITMASK, "rotation", {"rotate-0", "rotate-90", "rotate-180", "rotate-270", "reflect-x", "reflect-y"}},
    {3, DRM_MODE_PROP_RANGE, "alpha", {}},
    {3, DRM_MODE_PROP_ENUM, "pixel blend mode", {"None", "Pre-multiplied", "Coverage"}},
    {3, DRM_MODE_PROP_ENUM, "COLOR_ENCODING", {"ITU-R BT.601 YCbCr", "ITU-R BT.709 YCbCr", "ITU-R BT.2020 YCbCr"}},
    {3, DRM_MODE_PROP_ENUM, "COLOR_RANGE", {"YCbCr limited range", "YCbCr full range"}},
    {3, DRM_MODE_PROP_SIGNED_RANGE, "HOTSPOT_X", {}},
    {3, DRM_MODE_PROP_SIGNED_RANGE, "HOTSPOT_Y", {}},
    {3, DRM_MODE_PROP_RANGE, "zpos", {}},
    {3, DRM_MODE_PROP_ENUM, "COLOR_PIPELINE", {}},
    {3, DRM_MODE_PROP_BLOB, "FB_DAMAGE_CLIPS", {}},
};

static void offer(Card &card, uint32_t object, const Kind &kind, bool all)
{
    static uint32_t number = 100;
    Card::Property &property = card.properties[{object, kind.name}];
    property.kernels = std::make_shared<drmModePropertyRes>();
    drmModePropertyRes &kernels = *property.kernels;
    kernels.prop_id = ++number;
    kernels.flags = kind.flags | (!all && kind.name == QByteArray("zpos") && roll(2) ? DRM_MODE_PROP_IMMUTABLE : 0);
    property.value = roll(4);
    std::vector<uint64_t> numbers(20);
    std::ranges::iota(numbers, 0);
    std::ranges::shuffle(numbers, dice);
    for (size_t i = 0; i < kind.values.size(); ++i) {
        if (all || roll(8)) {
            drm_mode_property_enum name{.value = numbers[i]};
            strcpy(name.name, kind.values[i]);
            property.names.push_back(name);
        }
    }
    if (!kind.values.empty() && rarely(4)) {
        property.names.push_back({.value = numbers.back(), .name = "something new"});
    }
    std::ranges::shuffle(property.names, dice);
    kernels.enums = property.names.data(), kernels.count_enums = property.names.size();
    const uint64_t low = roll(3) ? 0 : 6 + roll(4);
    property.range = {low, low + (roll(3) ? roll(20) : roll(70000))};
    kernels.values = property.range.data(), kernels.count_values = 2;
}

static Card invent(bool all = false)
{
    Card card;
    card.atomic = all || roll(4);
    card.internal = roll(2);
    card.supportsPQ = roll(5);
    card.maker = all ? 0 : roll(8);
    card.planes = card.atomic ? 1 + roll(3) : 2;
    card.ways = roll(3);
    card.seed = dice();
    static constexpr uint32_t moods[]{0, 0, 3, 10, 40};
    card.moody = all ? 0 : moods[roll(5)];
    card.clock = 1000 + roll(3);
    if (roll(4)) {
        const auto near = [](double value) { return value + (fraction() - 0.5) * 0.08; };
        card.colors = Colorimetry(xy{near(0.66), near(0.31)}, xy{near(0.25), near(0.65)}, xy{near(0.15), near(0.06)}, xy{near(0.3127), near(0.329)});
    }
    if (roll(4)) {
        card.averageLuminance = roll(4) ? fraction() * 1500 : 65000 + roll(1000);
    }
    card.minLuminance = roll(4) ? fraction() : fraction() * 120;
    const int often = 1 + roll(8);
    for (const Kind &kind : kinds) {
        const bool needed = kind.name == QByteArray("CRTC_ID") || kind.name == QByteArray("MODE_ID") || kind.name == QByteArray("ACTIVE");
        for (int plane = 0; plane < (kind.object == 3 ? card.planes : 1); ++plane) {
            if (all || needed || roll(often)) {
                offer(card, kind.object + plane, kind, all);
            }
        }
    }
    return card;
}

static ColorPipeline someColors()
{
    ColorPipeline pipeline;
    while (roll(3) == 0) {
        switch (roll(4)) {
        case 0: pipeline.addMultiplier(0.2 + fraction()); break;
        case 1: pipeline.addTransferFunction(TransferFunction(TransferFunction::gamma22, 0, 1 + roll(3)), ColorspaceType::LinearRGB); break;
        case 2: pipeline.addInverseTransferFunction(TransferFunction(TransferFunction::gamma22, 0, 1), ColorspaceType::NonLinearRGB); break;
        case 3: {
            QMatrix4x4 matrix;
            matrix(0, 1) = fraction() / 4;
            pipeline.addMatrix(matrix, ValueRange{0, 1}, ColorspaceType::LinearRGB);
        }
        }
    }
    return pipeline;
}

static Wish want(const Card &card)
{
    static const QByteArray scalings[]{"NONE", "FULL", "CENTER", "FULL_ASPECT", "none", ""};
    static constexpr QSize sizes[]{{1920, 1080}, {3840, 2160}, {1280, 1024}, {800, 1280}, {5120, 1440}, {640, 480}};
    Wish wish{
        .size = roll(3) ? sizes[roll(6)] : QSize(1 + roll(8000), 1 + roll(5000)),
        .clock = uint32_t(1000 + roll(3)),
        .flags = roll(3) ? roll(16) & 11 : 0,
        .backlightSaving = uint32_t(roll(5)),
        .accurate = rarely(3),
        .crtc = !rarely(20),
        .active = !rarely(10),
        .enabled = !rarely(10),
        .hdr = rarely(3),
        .wide = rarely(3),
        .sharpness = roll(3) ? fraction() : roll(3) / 2.0,
        .scaling = scalings[rarely(3) ? roll(5) : 5],
        .presentation = PresentationMode(roll(4)),
        .overscan = uint32_t(roll(2) ? 0 : roll(roll(4) ? 101 : 1000)),
        .bits = uint32_t(roll(4) ? 6 + 2 * roll(6) : roll(100)),
        .rgb = roll(3),
        .content = roll(5),
        .colors = someColors(),
    };
    for (int i = 0; i < card.planes; ++i) {
        const QSize size = roll(4) ? wish.size : QSize(1 + roll(500), 1 + roll(500));
        Wish::Layer layer{
            .enabled = roll(6) != 0,
            .buffer = !card.atomic || !rarely(20),
            .hotspot = QPointF(roll(2000) / 16.0 - 10, roll(2000) / 32.0 - 10),
            .height = roll(12) - 2,
            .transform = roll(3) ? 0 : roll(8),
            .source = RectF(0, 0, size.width(), size.height()),
            .target = Rect(QPoint(0, 0), rarely(8) ? QSize(77, 77) : size),
            .size = size,
            .color = ColorDescription::sRGB,
        };
        if (rarely(8)) {
            layer.source.translate(3, 4.5);
        }
        if (rarely(3)) {
            layer.colors = someColors();
        }
        if (roll(2)) {
            layer.color = ColorDescription::sRGB->withYuvCoefficients(YUVMatrixCoefficients(roll(4)), EncodingRange(roll(2)));
        }
        wish.layers.push_back(layer);
    }
    return wish;
}

static void show(const std::vector<Entry> &there, const std::vector<Entry> &here)
{
    for (size_t i = 0, shown = 0; i < std::max(there.size(), here.size()) && shown < 3; ++i) {
        if (i < there.size() && i < here.size() && there[i] == here[i]) {
            continue;
        }
        ++shown;
        for (const auto &[side, list] : {std::pair("original", &there), std::pair("ours", &here)}) {
            if (i < list->size()) {
                printf("    %s, %zu: %s", side, i, (*list)[i].what);
                for (const uint64_t number : (*list)[i].numbers) {
                    printf(" %lld", (long long)number);
                }
                printf("\n");
            }
        }
    }
}

static void check(const char *what, bool right)
{
    if (!right) {
        ++differences;
        printf("wrong: %s\n", what);
    }
}
static void checkOurs()
{
    Card card;
    do {
        card = invent(true);
    } while (card.planes < 2);
    Wish wish = want(card);
    wish.crtc = wish.active = true, wish.accurate = wish.hdr = wish.wide = false;
    for (auto &layer : wish.layers) {
        layer = {.enabled = false, .buffer = true, .color = ColorDescription::sRGB};
    }
    wish.colors = ColorPipeline();
    const auto told = [&](uint32_t saving) {
        std::vector<Entry> list;
        After::Life life(card);
        wish.backlightSaving = saving;
        life.want(wish);
        journal = &list;
        check("the modeset works", life.happen({0, false, 0}));
        journal = nullptr;
        const uint64_t number = card.property(1, "adaptive backlight modulation")->kernels->prop_id;
        return std::ranges::count_if(list, [&](const Entry &entry) { return !strcmp(entry.what, "property") && entry.numbers[1] == number; });
    };
    check("level 4 is told", told(4) > 0);
    check("there is no level 5", told(5) == 0);

    wish.hdr = true;
    {
        Card bright = card;
        bright.supportsPQ = true;
        After::Life life(bright);
        life.want(wish);
        check("HDR works", life.happen({0, false, 0}));
        After::driver.noBlobs = true;
        check("but not without telling the display", !life.happen({0, false, 0}));
        wish.hdr = false;
        life.want(wish);
        check("and it works without HDR", life.happen({0, false, 0}));

        After::DrmPlane *const picture = life.planes[0].get(), *const pointer = life.planes[1].get();
        life.layers[0]->enabled = life.layers[1]->enabled = true;
        const auto refused = [&](std::initializer_list<int> all, bool isPicture = true) {
            return std::ranges::all_of(all, [&](int more) {
                const int before = life.gpu.startedOver;
                life.pipeline->commitFailed({isPicture ? picture : pointer});
                life.pipeline->commitWorked({isPicture ? pointer : picture});
                life.pipeline->pageFlipped(1ns);
                return life.gpu.startedOver == before + more;
            });
        };
        check("everything starts over after a refused commit, three times, also while the pointer works", refused({1, 1, 1, 0, 0}));
        check("then the connectors are looked at once", life.output.repaired == 1);
        life.pipeline->commitWorked({picture});
        check("it starts over again after a picture that worked", refused({1, 1, 1, 0}));
        life.pipeline->commitWorked({picture});
        check("the same with a refused pointer", refused({1, 1, 1, 0}, false));
        life.layers[1]->enabled = false;
        life.pipeline->commitWorked({picture});
        check("until it's gone", refused({1, 1, 1, 0}));
        life.layers[1]->enabled = true;
        check("a modeset works", life.happen({1, false, 0}));
        check("a modeset alone says nothing", refused({0}));
        life.pipeline->m_pending.needsModeset = true;
        check("one for new settings works", life.happen({1, false, 0}));
        check("and they may work", refused({1, 1, 1, 0}));
        check("nobody else waits", life.gpu.askedForModesets == 0);
        life.gpu.wantsModeset = true;
        life.pipeline->commitFailed({picture});
        check("or they are told", life.gpu.askedForModesets == 1);
    }
    {
        Card old = card;
        old.atomic = false, old.moody = 100, old.planes = 2;
        wish.layers.resize(2);
        After::Life life(old);
        life.want(wish);
        life.pipeline->setEnable(true);
        check("an old card refuses", !life.happen({0, false, 0}));
        check("the next test is about the same", life.pipeline->crtc() == life.crtc.get() && life.pipeline->layers().size() == 2);
        After::driver.moody = 0;
        life.pipeline->setLayers({});
        check("a screen without layers is refused", !life.happen({0, false, 0}));
        life.pipeline->applyPendingChanges();
        check("also when it has a CRTC already", !life.happen({4, true, 3}));
    }
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 100000;
    std::array<std::array<long, 2>, 10> happened{};
    std::map<uint64_t, long> results;
    long told = 0;
    for (int round = 0; round < rounds; ++round) {
        const Card card = invent();
        Before::Life before(card);
        After::Life after(card);
        for (int step = 1 + roll(8); step > 0; --step) {
            const Wish wish = want(card);
            Event event{roll(10), roll(2) != 0, uint32_t(dice())};
            if (event.what == 8 && card.atomic) {
                event.what = 0;
            }
            std::vector<Entry> there, here;
            journal = &there;
            before.want(wish);
            // Some errors come without a call that failed. Then neither side may see what the other one left there.
            errno = 0;
            const bool works = before.happen(event);
            journal = &here;
            after.want(wish);
            errno = 0;
            after.happen(event);
            journal = nullptr;
            ++happened[event.what][works];
            told += there.size();
            for (const Entry &entry : there) {
                if (!strcmp(entry.what, "result")) {
                    ++results[entry.numbers[1]];
                }
            }
            if (there != here) {
                if (++differences <= 5) {
                    printf("differ in round %d: %s\n", round, names[event.what]);
                    show(there, here);
                }
                break;
            }
        }
    }
    for (int i = 0; i < 10; ++i) {
        printf("%-20s %7ld worked %7ld refused\n", names[i], happened[i][1], happened[i][0]);
    }
    printf("%zu different answers, %.1f million things told\n%d cards, %d differ\n\n", results.size(), told / 1e6, rounds, differences);

    checkOurs();
    printTimesHeader();
    Card card = invent(true);
    card.planes = 1;
    card.properties.erase({3, "COLOR_PIPELINE"});
    Wish wish = want(card);
    wish.crtc = wish.active = wish.enabled = true, wish.hdr = wish.wide = false;
    wish.colors = ColorPipeline();
    wish.layers = {{.enabled = true, .buffer = true, .source = RectF(0, 0, 1920, 1080), .target = Rect(0, 0, 1920, 1080), .size = QSize(1920, 1080), .color = ColorDescription::sRGB}};
    Before::Life before(card);
    After::Life after(card);
    before.want(wish);
    after.want(wish);
    const auto time = [&](const char *name, Event event) { printTimes(name, nanoseconds([&] { keep(before.happen(event)); }), nanoseconds([&] { keep(after.happen(event)); })); };
    time("test of a frame", {3, true, 1});
    time("test of a modeset", {0, true, 1});
    wish.layers[0].color = ColorDescription::sRGB->withYuvCoefficients(YUVMatrixCoefficients::BT709, EncodingRange::Limited);
    before.want(wish);
    after.want(wish);
    time("test of a video", {3, true, 1});
    return differences != 0;
}
