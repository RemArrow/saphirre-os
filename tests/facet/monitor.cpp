// What a screen can do, how bright it is and which colours it gets, with KWin's original code and with ours. All of
// DrmOutput is cut out of both. The screens, their drivers and their profiles are made up. Both sides get the same
// changes to the settings and the same pictures, and everything that DrmOutput does is written down in order, with all
// numbers. See tests/facet/compare.sh.
// Two things differ on purpose:
// - A screen whose driver only offers wide colors as YCbCr can't show them, because the modeset only ever asks for the RGB
//   one. The original offers them all the same. compare.sh corrects that in the original too.
// - When a backlight says that it is at 0 although its lowest level is 1, that's dark. The original takes it for full
//   brightness. And one with a single level says nothing about its brightness, where the original divides 0 by 0.
#define QT_NO_DEBUG // as KWin is built for use, without Q_ASSERT
#include <QtCore>
#include <expected>
#include <random>
#include <ranges>
#include <span>

#include "compare.h"
#include "core/colorpipeline.h"
#include "core/colorspace.h"
#include "core/colortransformation.h"
#include "core/region.h"
#include "effect/globals.h"
#include "facet/output.h"
#include "utils/version.h"

#undef qCDebug
#define qCDebug(category, ...) QNoDebug()
#undef qCWarning
#define qCWarning(category, ...) QNoDebug()
#undef Q_ENUM
#define Q_ENUM(type)
#define PROJECT_VERSION_PATCH 4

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
QVector3D ColorLUT3D::sample(const QVector3D &in) { return QVector3D(in.y(), in.z(), in.x()); }
}

using namespace KWin;
using namespace std::chrono_literals;
#include "monitor-layers.inc"

struct Entry
{
    const char *what;
    std::vector<double> numbers;
    bool operator==(const Entry &other) const { return !strcmp(what, other.what) && numbers == other.numbers; }
};
static std::vector<Entry> *journal = nullptr;
static void note(const char *what, const std::vector<double> &numbers)
{
    if (journal) {
        journal->push_back({what, numbers});
    }
}

struct Offer
{
    bool there = false;
    uint64_t value = 0, min = -1, max = -1, names = 0;
};
// The screen and what it hangs on
struct Facts
{
    Offer offers[9];
    int maker = 0, planes = 1;
    bool atomic = true, tearing = false, sharpness = false, steps = false, internal = false, dock = false, insists = false, edid = true, pq = false, bt2020 = false;
    std::optional<Version> nvidia;
    std::optional<Colorimetry> colors;
    std::optional<double> average, max;
    double min = 0;
    uint32_t seed = 0, moody = 0;
};
struct Profile
{
    int number;
    Colorimetry colors;
    std::optional<double> average, max, black;
    bool calibrated;
    QMatrix4x4 matrix;
    std::shared_ptr<ColorTransformation> curve, vcgt;
};
struct Driver
{
    uint32_t seed = 0, moody = 0; // how many of 100 questions it refuses
    int asked = 0;
    bool refuses()
    {
        uint64_t x = (uint64_t(++asked) + 77) * 0x9e3779b97f4a7c15 ^ seed * 0xbf58476d1ce4e5b9;
        x = (x ^ x >> 31) * 0x94d049bb133111eb;
        return (x >> 33) % 100 < moody;
    }
};
static Driver driver;
static Version kernel;
static std::optional<bool> environmentVariableBoolValue(const char *) { return std::nullopt; }

struct OutputFrame
{
    PresentationMode mode;
    std::optional<double> light, room, dimmed;
    PresentationMode presentationMode() const { return mode; }
    std::optional<double> brightness() const { return light; }
    std::optional<double> artificialHdrHeadroom() const { return room; }
    std::optional<double> dimmingFactor() const { return dimmed; }
};
struct Event
{
    int what;
    uint32_t seed, layers;
    int often;
    bool keep, modeset;
    PresentationMode presentation;
    std::optional<double> brightness, headroom, dimming;
};
static const char *const names[]{"new settings", "test of a frame", "frame", "night light", "sensor for turning", "sensor for light", "backlight gone", "power state", "connector read again", "only a layer", "colours on the CRTC", "no colours on the CRTC"};

// What a backlight says about itself
struct Backlight
{
    bool m_internal;
    uint32_t m_maxBrightness;
    std::optional<uint32_t> m_observedBrightness;
};
namespace Before
{
#define ORIGINAL
#include "monitor-world.h"
#undef ORIGINAL
struct ExternalBrightnessDeviceV1 : Backlight { std::optional<double> observedBrightness() const; };
#include "monitor-backlight-old.inc"
}
namespace After
{
#include "monitor-world.h"
struct ExternalBrightnessDeviceV1 : Backlight { std::optional<double> observedBrightness() const; };
#include "monitor-backlight-new.inc"
}

static double fraction() { return dice() / double(dice.max()); }
static Colorimetry someColors()
{
    const auto near = [](double value) { return value + (fraction() - 0.5) * 0.08; };
    return Colorimetry(xy{near(0.66), near(0.31)}, xy{near(0.25), near(0.65)}, xy{near(0.15), near(0.06)}, xy{near(0.3127), near(0.329)});
}
static std::optional<double> maybe(double most) { return roll(3) ? std::optional(fraction() * most) : std::nullopt; }

static Facts invent()
{
    Facts facts;
    for (int i = 0; i < 9; ++i) {
        const uint64_t min = 6 + roll(3);
        facts.offers[i] = {roll(4) != 0, uint64_t(i == 8 ? roll(4) : roll(2)), roll(5) ? min : uint64_t(-1), roll(5) ? min + roll(10) : uint64_t(-1), uint64_t(roll(3) ? 31 : roll(32))};
    }
    facts.maker = roll(3);
    facts.planes = 1 + roll(3);
    facts.atomic = roll(5);
    facts.tearing = roll(2);
    facts.sharpness = roll(2);
    facts.steps = roll(2);
    facts.internal = roll(2);
    facts.dock = roll(4) == 0;
    facts.insists = roll(4) == 0;
    facts.edid = roll(6);
    facts.pq = roll(4);
    facts.bt2020 = roll(4);
    if (roll(5)) {
        facts.nvidia = roll(3) ? Version(565, 56 + roll(3), roll(3)) : Version(500 + roll(100), roll(3));
    }
    if (roll(4)) {
        facts.colors = someColors();
    }
    facts.average = maybe(800);
    facts.max = maybe(1500);
    facts.min = fraction();
    facts.seed = dice();
    static constexpr uint32_t moods[]{0, 0, 10, 50, 90};
    facts.moody = moods[roll(5)];
    return facts;
}

static void show(const std::vector<Entry> &there, const std::vector<Entry> &here)
{
    for (size_t i = 0; i < std::max(there.size(), here.size()); ++i) {
        if (i < there.size() && i < here.size() && there[i] == here[i]) {
            continue;
        }
        for (const auto &[side, list] : {std::pair("original", &there), std::pair("ours", &here)}) {
            if (i < list->size()) {
                printf("    %s, %zu: %s", side, i, (*list)[i].what);
                for (size_t n = 0; n < (*list)[i].numbers.size(); ++n) {
                    const double number = (*list)[i].numbers[n];
                    if (i >= there.size() || i >= here.size() || n >= there[i].numbers.size() || n >= here[i].numbers.size() || there[i].numbers[n] != here[i].numbers[n]) {
                        printf(" [%zu] %.17g", n, number);
                    }
                }
                printf("\n");
            }
        }
        return;
    }
}

static void compareBacklights(int rounds)
{
    const auto check = [](const char *what, bool right) {
        if (!right) {
            ++differences;
            printf("wrong: %s\n", what);
        }
    };
    for (int i = 0; i < rounds; ++i) {
        const bool internal = roll(2);
        const uint32_t max = 1 + internal + roll(roll(2) ? 100 : 100000);
        const Backlight now{internal, max, roll(5) ? std::optional<uint32_t>(internal + roll(max + 5)) : std::nullopt};
        check("a backlight", Before::ExternalBrightnessDeviceV1(now).observedBrightness() == After::ExternalBrightnessDeviceV1(now).observedBrightness());
    }
    const auto dark = [](const auto &light) { return light.observedBrightness() == 0.0; };
    check("only the original takes darkness for light", !dark(Before::ExternalBrightnessDeviceV1({true, 96000, 0})) && dark(After::ExternalBrightnessDeviceV1({true, 96000, 0})));
    const auto number = [](const auto &light) { return !std::isnan(light.observedBrightness().value_or(0)); };
    check("only the original divides by zero", !number(Before::ExternalBrightnessDeviceV1({true, 1, 1})) && number(After::ExternalBrightnessDeviceV1({true, 1, 1})) && number(After::ExternalBrightnessDeviceV1({false, 0, 0})));
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 100000;
    std::array<long, 12> happened{};
    long done = 0;
    std::array<long, 20> able{};
    for (int round = 0; round < rounds; ++round) {
        const Facts facts = invent();
        kernel = roll(3) ? Version(6, 9 + roll(4), roll(3)) : Version(5 + roll(3), roll(20));
        std::vector<Profile> profiles;
        for (int i = 0; i < 2; ++i) {
            QMatrix4x4 matrix;
            matrix(0, 1) = fraction() / 5;
            const auto curve = [] { return std::make_shared<ColorTransformation>(std::vector<std::unique_ptr<ColorPipelineStage>>()); };
            profiles.push_back({i, someColors(), maybe(500), maybe(900), maybe(0.01), roll(2) != 0, matrix, curve(), roll(2) ? curve() : nullptr});
        }
        std::vector<Entry> there, here;
        std::optional<Before::Life> before;
        std::optional<After::Life> after;
        // Everything that the driver is asked gets the same answer.
        Driver asked[2]{{facts.seed, facts.moody}, {facts.seed, facts.moody}};
        const auto on = [&](int side, auto &&work) {
            auto &list = side ? here : there;
            list.clear();
            journal = &list, driver = asked[side];
            work();
            journal = nullptr, asked[side] = driver;
        };
        on(0, [&] { before.emplace(facts, profiles.data()); });
        on(1, [&] { after.emplace(facts, profiles.data()); });
        int what = -1;
        for (int step = 1 + roll(12); step > 0 && there == here; --step) {
            static constexpr int often[]{0, 0, 0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 4, 5, 6, 7, 7, 8, 9, 10, 10, 11};
            const Event event{often[roll(22)], uint32_t(dice()), uint32_t(roll(3) ? 0 : dice()), roll(3) ? 25 : 80, roll(5) != 0, roll(6) == 0, PresentationMode(roll(4)), maybe(1), roll(2) ? std::optional(1 + fraction() * 2) : std::nullopt, maybe(1)};
            what = event.what;
            ++happened[what];
            on(0, [&] { before->happen(event); });
            on(1, [&] { after->happen(event); });
            done += there.size();
            for (int i = 0; i < 20; ++i) {
                able[i] += before->output->capabilities().toInt() >> i & 1;
            }
        }
        if (there != here && ++differences <= 5) {
            printf("differ in round %d: %s\n", round, what < 0 ? "a new screen" : names[what]);
            show(there, here);
        }
    }
    compareBacklights(rounds);
    for (int i = 0; i < 12; ++i) {
        printf("%-24s %7ld times\n", names[i], happened[i]);
    }
    printf("abilities, by their bits:");
    for (const long times : able) {
        printf(" %ld", times);
    }
    printf("\n%.1f million things done\n%d screens, %d differ\n\n", done / 1e6, rounds, differences);

    printTimesHeader();
    Facts facts;
    for (Offer &offer : facts.offers) {
        offer = {true, 1, 6, 12, 31};
    }
    facts.offers[8].value = 0;
    facts.colors = Colorimetry::BT2020;
    facts.pq = facts.bt2020 = facts.internal = true;
    const Profile profiles[2]{{0, Colorimetry::BT709, {}, {}, {}, false, {}, {}, {}}, {1, Colorimetry::BT709, {}, {}, {}, false, {}, {}, {}}};
    driver = {};
    Before::Life before(facts, profiles);
    After::Life after(facts, profiles);
    printTimes("what it can do", nanoseconds([&] { keep(before.output->computeCapabilities()); }), nanoseconds([&] { keep(after.output->computeCapabilities()); }));
    printTimes("its colours", nanoseconds([&] { keep(before.output->createColorDescription(before.output->m_state)); }), nanoseconds([&] { keep(after.output->createColorDescription(after.output->m_state)); }));
    const auto frame = std::make_shared<OutputFrame>(PresentationMode::VSync);
    printTimes("test of a frame", nanoseconds([&] { keep(before.output->testPresentation(frame)); }), nanoseconds([&] { keep(after.output->testPresentation(frame)); }));
    return differences != 0;
}
