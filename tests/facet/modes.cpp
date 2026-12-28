// Which modes a screen gets, with KWin's original code and with ours: all of DrmConnector is cut out of both, together with
// the real properties and the real libxcvt, and sees made-up screens that come, change and go. See tests/facet/compare.sh.
//
// Ours does this on purpose:
// - The time between two pictures is 0 for a mode without a clock. The original divides by it and crashes.
// - Modes without a size or a rate, or that show more than they have, are left out. compare.sh does that in the original too.
// - When a screen goes away, or another one says who it is, the old modes go too. In the original, the next one there has them
//   until the kernel knows its own. compare.sh corrects that.
#define QT_NO_DEBUG // as KWin is built for use, without Q_ASSERT
#include <QtCore>
#include <drm_mode.h>
#include <libxcvt/libxcvt.h>
#include <map>
#include <ranges>
#include <span>
#include <variant>
#include <xf86drmMode.h>

#include "compare.h"
#include "core/output.h"
#include "core/regionbridge.h"
#include "facet/displays.h"
#include "facet/displaystore.h"
#include "facet/modes.h"
#include "facet/modeset.h"
#include "facet/transform.h"
#include "timings.h"

#undef qCDebug
#define qCDebug(category, ...) QNoDebug()
#undef qCWarning
#define qCWarning(category, ...) QNoDebug()
#define drmModeConnectorGetPossibleCrtcs(fd, connector) 5

namespace KWin
{
#include "modes-output.inc"
}
using namespace KWin;

struct Card
{
    struct Property
    {
        std::shared_ptr<drmModePropertyRes> kernels;
        uint64_t value = 0;
        std::vector<drm_mode_property_enum> names;
        std::vector<uint64_t> range{0, 100};
    };
    std::map<QByteArray, Property> properties;
    std::vector<drmModeModeInfo> modes;
    bool atomic = true, gone = false;
    uint32_t type = 0, number = 1, connection = 1, subpixel = 0;
    QSize size;
    QByteArray edid, path;
};

namespace Before
{
#define ORIGINAL
#include "modes-world.h"
#undef ORIGINAL
}
namespace After
{
#include "modes-world.h"
}

static bool rarely(int often = 10) { return roll(often) == 0; }

static drmModeModeInfo someMode()
{
    static constexpr QSize sizes[]{{1920, 1080}, {2560, 1440}, {3840, 2160}, {5120, 2880}, {1920, 1200}, {2560, 1600}, {2880, 1800}, {3440, 1440}, {1280, 720}, {1024, 768}, {800, 600}, {640, 480}, {640, 479}, {639, 480}, {320, 200}, {720, 400}, {1366, 768}, {1368, 768}};
    static constexpr uint32_t rates[]{60000, 60000, 59940, 60500, 50000, 48000, 30000, 75000, 120000, 143998, 144000, 165000, 240000};
    const QSize size = roll(8) ? sizes[roll(18)] : QSize(1 + roll(8000), 1 + roll(5000));
    const auto cvt = CvtModeline::generate(size, roll(6) ? rates[roll(13)] : 24000 + roll(300000), roll(2), rarely(20));
    drmModeModeInfo mode{
        .clock = rarely(300) ? 0 : cvt.clock,
        .hdisplay = cvt.hdisplay,
        .hsync_start = cvt.hsyncStart,
        .hsync_end = cvt.hsyncEnd,
        .htotal = cvt.htotal,
        .hskew = uint16_t(rarely(30) ? roll(3) : 0),
        .vdisplay = cvt.vdisplay,
        .vsync_start = cvt.vsyncStart,
        .vsync_end = cvt.vsyncEnd,
        .vtotal = cvt.vtotal,
        .vscan = uint16_t(rarely(20) ? roll(3) : 0),
        .vrefresh = uint32_t(roll(250)),
        .flags = rarely(8) ? uint32_t(roll(1 << 14)) : cvt.flags,
        .type = uint32_t(rarely(6) ? DRM_MODE_TYPE_PREFERRED | roll(128) : DRM_MODE_TYPE_DRIVER),
    };
    if (rarely(30)) {
        mode.vtotal = roll(5000); // less than what is shown
    }
    if (rarely(30)) {
        mode.clock = roll(2) ? dice() : (uint64_t(mode.htotal) * mode.vtotal << 32) / 1'000'000; // too fast for 32 bits
    }
    snprintf(mode.name, sizeof mode.name, "mode %d", roll(1000));
    return mode;
}

static void offer(Card &card, const char *name, uint32_t flags, uint64_t value, const std::vector<const char *> &values = {})
{
    static uint32_t number = 100;
    Card::Property &property = card.properties[name] = {};
    property.value = value;
    std::vector<uint64_t> numbers(12);
    std::ranges::iota(numbers, 0);
    std::ranges::shuffle(numbers, dice);
    for (size_t i = 0; i < values.size(); ++i) {
        if (roll(8)) {
            drm_mode_property_enum known{.value = numbers[i]};
            strcpy(known.name, values[i]);
            property.names.push_back(known);
        }
    }
    property.kernels = std::make_shared<drmModePropertyRes>();
    property.kernels->prop_id = ++number;
    property.kernels->flags = flags;
    property.kernels->enums = property.names.data(), property.kernels->count_enums = property.names.size();
    property.kernels->values = property.range.data(), property.kernels->count_values = 2;
}

static void describe(Card &card)
{
    static const QByteArray edids[]{"Screen/12/600/340", "Screen//600/340", "/77/0/0", "//0/0", "broken", "Screen/12/600/0"};
    static const QByteArray paths[]{"mst:97-1-2", "mst:5", "mst:-3", "else:1-2", "mst:1234-8"};
    card.properties.clear();
    card.edid = edids[roll(6)];
    card.path = paths[roll(5)];
    if (roll(20)) {
        offer(card, "CRTC_ID", DRM_MODE_PROP_RANGE, 0);
    }
    if (roll(3)) {
        offer(card, "scaling mode", DRM_MODE_PROP_ENUM, 0, {"None", "Full", "Center", "Full aspect"});
    }
    if (roll(3)) {
        offer(card, "EDID", DRM_MODE_PROP_IMMUTABLE | DRM_MODE_PROP_BLOB, roll(4) ? 1 + 2 * roll(1000) : 0);
    }
    if (roll(2)) {
        offer(card, "PATH", DRM_MODE_PROP_IMMUTABLE | DRM_MODE_PROP_BLOB, roll(4) ? 2 : 0);
    }
    if (roll(2)) {
        offer(card, "non-desktop", DRM_MODE_PROP_RANGE, roll(3));
    }
    card.connection = 1 + roll(3);
    card.subpixel = roll(8);
    card.size = QSize(roll(900), roll(500));
}

static Card invent()
{
    static constexpr uint32_t types[]{DRM_MODE_CONNECTOR_eDP, DRM_MODE_CONNECTOR_eDP, DRM_MODE_CONNECTOR_LVDS, DRM_MODE_CONNECTOR_DSI, DRM_MODE_CONNECTOR_HDMIA, DRM_MODE_CONNECTOR_DisplayPort, 77};
    Card card;
    card.atomic = roll(4);
    card.type = types[roll(7)];
    card.number = 1 + roll(3);
    for (int count = roll(6) ? roll(12) : 0; count > 0; --count) {
        card.modes.push_back(someMode());
    }
    describe(card);
    return card;
}

static void change(Card &card)
{
    card.gone = rarely(20);
    if (rarely(3)) {
        describe(card);
    }
    const auto one = [&]() -> drmModeModeInfo & { return card.modes[roll(int(card.modes.size()))]; };
    switch (card.modes.empty() ? 6 : roll(9)) {
    case 0: one().vrefresh += 1; break;
    case 1: strcpy(one().name, "another"); break;
    case 2: one().type ^= DRM_MODE_TYPE_PREFERRED; break;
    case 3: {
        // One number of the timings
        drmModeModeInfo &mode = one();
        uint16_t *const places[]{&mode.hdisplay, &mode.hsync_start, &mode.hsync_end, &mode.htotal, &mode.hskew, &mode.vdisplay, &mode.vsync_start, &mode.vsync_end, &mode.vtotal, &mode.vscan};
        if (const int place = roll(12); place < 10) {
            ++*places[place];
        } else {
            ++(place == 10 ? mode.clock : mode.flags);
        }
        break;
    }
    case 4: card.modes.pop_back(); break;
    case 5: std::ranges::shuffle(card.modes, dice); break;
    case 6: card.modes.push_back(someMode()); break;
    case 7: card.modes.clear(); break;
    }
}

static void checkOurs()
{
    drmModeModeInfo still{.htotal = 2200, .vdisplay = 1080, .vtotal = 1125};
    if (After::DrmConnectorMode(nullptr, still).vblankTime() != std::chrono::nanoseconds::zero()) {
        ++differences;
        printf("wrong: a mode without a clock\n");
    }
    Card card;
    card.type = DRM_MODE_CONNECTOR_DisplayPort;
    offer(card, "CRTC_ID", DRM_MODE_PROP_RANGE, 0);
    const auto screen = [&](uint16_t width) { card.modes = {{.clock = 148500, .hdisplay = width, .htotal = 2200, .vdisplay = 1080, .vtotal = 1125}}; };
    screen(1920);
    After::Life life(card);
    const auto width = [&](const char *when, int wanted) {
        const auto modes = life.connector.modes();
        if (life.connector.isConnected() != (wanted != 0) || modes.size() != (wanted != 0) || (wanted && modes[0]->size().width() != wanted)) {
            ++differences;
            printf("wrong: the modes %s\n", when);
        }
    };
    life.look(card, true);
    width("of a screen", 1920);
    card.modes.clear();
    life.look(card, false);
    width("of one that is still there, but doesn't say so", 1920);
    card.connection = DRM_MODE_DISCONNECTED;
    life.look(card, false);
    width("after it has gone", 0);
    card.connection = DRM_MODE_CONNECTED;
    life.look(card, false);
    width("of another one that has none yet", 0);
    screen(1280);
    life.look(card, false);
    width("of the other one", 1280);
    offer(card, "EDID", DRM_MODE_PROP_IMMUTABLE | DRM_MODE_PROP_BLOB, 1);
    card.edid = "Screen/12/600/340";
    card.modes.clear();
    life.look(card, false);
    width("of one that says who it is", 1280);
    offer(card, "EDID", DRM_MODE_PROP_IMMUTABLE | DRM_MODE_PROP_BLOB, 3);
    card.edid = "Screen/13/600/340";
    life.look(card, false);
    width("of another one", 0);
    screen(1920);
    card.connection = DRM_MODE_DISCONNECTED;
    life.look(card, false);
    width("that are offered without a screen", 0);
    card.connection = DRM_MODE_CONNECTED;
    card.modes.clear();
    life.look(card, false);
    width("of a screen that has none yet", 0);
    screen(1280);
    card.modes[0].clock = 0;
    life.look(card, false);
    width("without a clock", 0);
}

enum class Named : uint64_t {};

// Properties whose values have names, as numbers or as bits, that come, change and go
static void compareNames(int rounds)
{
    static const std::vector<const char *> all{"one", "two", "three", "four", "five", "six", "seven", "eight", "nobody knows", "this one neither"};
    int differ = 0;
    Card card = invent();
    Before::Life before(card);
    After::Life after(card);
    for (int round = 0; round < rounds; ++round) {
        const QList<QByteArray> ours(all.begin(), all.begin() + 1 + roll(8));
        Before::DrmEnumProperty<Named> old(&before.connector, "names", ours);
        After::DrmEnumProperty<Named> now(&after.connector, "names", ours);
        Before::asked = After::asked = &card;
        for (int step = 0; step < 3; ++step) {
            card.properties.clear();
            const bool bits = roll(2);
            if (step == 0 || roll(4)) { // before the first time, the original has read memory that nobody had written
                offer(card, "names", bits ? DRM_MODE_PROP_BITMASK : DRM_MODE_PROP_ENUM, roll(4096), all);
                for (auto &name : card.properties["names"].names) {
                    if (!bits && rarely()) {
                        name.value |= uint64_t(dice()) << 32;
                    }
                }
            }
            Before::DrmPropertyList list;
            After::DrmPropertyList same;
            old.update(list);
            now.update(same);
            bool good = old.enumValue() == now.enumValue() && old.possibleEnumValues() == now.possibleEnumValues() && old.isBitmask() == now.isBitmask();
            for (int i = 0; i < 20; ++i) {
                const auto &names = card.properties["names"].names;
                const uint64_t number = rarely() ? uint64_t(dice()) << 32 | dice() : roll(3) && !names.empty() ? names[roll(int(names.size()))].value : roll(4096);
                const auto name = Named(number);
                good &= old.enumForValue(number) == now.enumForValue(number) && old.hasEnum(name) == now.hasEnum(name) && old.valueForEnum(name) == now.valueForEnum(name);
                good &= old.isBitmask() || old.hasEnumForValue(number) == now.hasEnumForValue(number); // nobody asks this for bits
            }
            differ += !good;
        }
    }
    printf("%d properties with names, %d differ\n", rounds, differ);
    differences += differ;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 100000;
    long looks = 0, kept = 0, modes = 0, generated = 0, internals = 0;
    for (int round = 0; round < rounds; ++round) {
        Card card = invent();
        Before::Life before(card);
        After::Life after(card);
        for (int step = 0, steps = 1 + roll(6); step < steps; ++step) {
            if (step > 0) {
                change(card);
            }
            const auto last = before.last;
            const auto there = before.look(card, step == 0), here = after.look(card, step == 0);
            ++looks;
            kept += step > 0 && !last.empty() && last == before.last;
            modes += before.last.size();
            const auto others = std::ranges::count_if(before.last, [](const auto &mode) { return mode->flags().testFlag(OutputModeline::Flag::Generated); });
            generated += others;
            internals += others > 0;
            if (there != here) {
                if (++differences <= 5) {
                    const auto place = std::ranges::mismatch(there, here).in1 - there.begin();
                    printf("differ in round %d, step %d: number %td of %zu and %zu, %zu modes, %td and %td in the end\n", round, step, place, there.size(), here.size(), card.modes.size(), before.last.size(), after.last.size());
                }
                break;
            }
            if (step == 0 && !there[0]) {
                break;
            }
        }
    }
    compareNames(rounds);
    printf("%ld looks at %d screens with %ld modes, %ld of them made up for %ld panels, %ld times the same as before\n%d differ\n\n", looks, rounds, modes, generated, internals, kept, differences);
    checkOurs();

    printTimesHeader();
    Card card = invent();
    card.type = DRM_MODE_CONNECTOR_HDMIA;
    card.gone = false;
    card.modes.clear();
    while (card.modes.size() < 30) {
        // With tiny ones, which aren't offered, the list never looks like the one from before.
        if (const auto mode = someMode(); mode.hdisplay >= 640 && mode.vdisplay >= 480) {
            card.modes.push_back(mode);
        }
    }
    card.properties.clear();
    offer(card, "CRTC_ID", DRM_MODE_PROP_RANGE, 0);
    Before::Life before(card);
    After::Life after(card);
    before.look(card, true);
    after.look(card, true);
    printTimes("30 modes, all as before", nanoseconds([&] { keep(before.connector.updateProperties()); }), nanoseconds([&] { keep(after.connector.updateProperties()); }));
    const auto fresh = [&](auto &life) { return nanoseconds([&] {
        ++card.modes[0].clock;
        keep(life.connector.updateProperties());
    }); };
    printTimes("30 modes, one changed", fresh(before), fresh(after));
    card.type = DRM_MODE_CONNECTOR_eDP;
    card.modes.resize(1);
    card.modes[0] = drmModeModeInfo{.clock = 709632, .hdisplay = 3840, .hsync_start = 3888, .hsync_end = 3920, .htotal = 4000, .vdisplay = 2160, .vsync_start = 2163, .vsync_end = 2168, .vtotal = 2222, .type = DRM_MODE_TYPE_PREFERRED};
    do {
        offer(card, "scaling mode", DRM_MODE_PROP_ENUM, 0, {"None", "Full", "Center", "Full aspect"});
    } while (card.properties["scaling mode"].names.size() < 4);
    printTimes("a laptop's panel", fresh(before), fresh(after));
    return differences != 0;
}
