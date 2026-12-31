// Which screen gets which CRTC and which planes, with KWin's original code and with ours. Everything in drm_gpu.cpp that
// decides something is cut out of both and gets a made-up kernel, which refuses whatever it likes. The same things
// happen to the same cards on both sides: screens come and go, get switched on and off and are lent to programs, and
// everything that the kernel would be asked or told is written down in order. See tests/facet/compare.sh.
//
// compare.sh corrects these mistakes in the original first:
// - a screen for which no CRTC is left that it can use. The original says that this works, without asking the driver,
//   and leaves the screen without a CRTC. The next picture for it ends the program. In ours it's one more combination
//   that doesn't work, and the search goes on.
// - planes for a screen that is on but has no CRTC end the program. In ours it gets none.
// - std::sort leaves connectors that are equal in any order if there are more than 16. In ours they keep theirs.
// - a lease that doesn't work leaves its screens on, with CRTCs that others need, and the others with planes and with less
//   bandwidth as in the test. Ours takes everything back, as for screens that can't be set up like that.
// - a lease can move the other screens to other CRTCs. When something can't be set up after that, they get their old ones back,
//   which are in the lease now. In ours, they keep the new ones.
// - a lease can take the CRTC of a screen that is on. Neither the program nor that screen can use anything of it then. In
//   ours, the screen moves first, and the lease works when the program asks again after the modeset for that.
// - what is in a lease is tested with the other screens and gets planes that aren't in the lease. In ours, only the
//   program uses it, and it gets nothing but its main plane.
// - the picture that a pulled out screen was waiting for stays, and screens that only waited for this one wait forever. In
//   ours it goes with its screen, and the others go on.
// - the test uses the main plane with the rotation and the colors of whatever was on it last, and can fail just because of
//   that. In ours, they are those of a normal picture.
#define QT_NO_DEBUG // as KWin is built for use, without Q_ASSERT
#include <QtCore>
#include <drm.h>
#include <expected>
#include <map>
#include <ranges>
#include <span>
#include <unordered_map>

#include "compare.h"
#include "core/rect.h"
#include "effect/globals.h"
#include "facet/crtcs.h"

#undef qCDebug
#define qCDebug(category, ...) QNoDebug()
#undef qCWarning
#define qCWarning(category, ...) QNoDebug()
#undef qCCritical
#define qCCritical(category, ...) QNoDebug()

#ifndef DRM_CLIENT_CAP_CURSOR_PLANE_HOTSPOT
#define DRM_CLIENT_CAP_CURSOR_PLANE_HOTSPOT 6
#endif
#ifndef DRM_CLIENT_CAP_PLANE_COLOR_PIPELINE
#define DRM_CLIENT_CAP_PLANE_COLOR_PIPELINE 7
#endif

using namespace KWin;
using namespace std::chrono_literals;
namespace KWin
{
#include "crtcs-types.inc"
}
enum class OutputTransform { Normal };
enum class RenderingIntent { AbsoluteColorimetricNoAdaptation };
struct ColorPipeline { };

struct Entry
{
    const char *what;
    std::vector<int> numbers;
    bool operator==(const Entry &other) const { return !strcmp(what, other.what) && numbers == other.numbers; }
};
static std::vector<Entry> *journal = nullptr;
static void note(const char *what, const std::vector<int> &numbers)
{
    if (journal) {
        journal->push_back({what, numbers});
    }
}

// The card as the kernel sees it
struct Kernel
{
    struct Connector
    {
        uint32_t id, possible, cannot; // it says that all of the possible ones work, but some don't
        bool connected, nonDesktop, badLink, broken;
        uint32_t crtc = 0;
    };
    struct Crtc
    {
        uint32_t id;
        bool broken;
    };
    struct Plane
    {
        uint32_t id, kind, possible;
        bool broken;
        uint32_t crtc = 0;
    };
    std::vector<Connector> connectors;
    std::vector<Crtc> crtcs;
    std::vector<Plane> planes;
    std::vector<uint32_t> lessees;
    bool atomic = true, hotspot = true, virtualMachine = false, broken = false, refusesLeases = false, strict = false;
    int most = 9, moreWithLess = 0; // how many screens work at the same time
    uint32_t moody = 0; // how many of 100 questions it refuses for no reason
    uint32_t seed = 0, lastLessee = 0, lastDock = 0;
    int asked = 0;

    static auto &find(auto &list, uint32_t id) { return *std::ranges::find(list, id, [](const auto &object) { return object.id; }); }
    Connector &connector(uint32_t id)
    {
        static Connector gone{};
        const auto it = std::ranges::find(connectors, id, &Connector::id);
        return it == connectors.end() ? gone = Connector{} : *it;
    }
    Crtc &crtc(uint32_t id) { return find(crtcs, id); }
    Plane &plane(uint32_t id) { return find(planes, id); }
    uint32_t says(int64_t question) const
    {
        uint64_t x = (uint64_t(question) + 77) * 0x9e3779b97f4a7c15 ^ seed * 0xbf58476d1ce4e5b9;
        x = (x ^ x >> 31) * 0x94d049bb133111eb;
        return uint32_t(x >> 33);
    }
};

struct Event
{
    int what;
    uint32_t which, bits;
    bool accurate, keepsWrong;
};
static const char *const names[]{"screens set up", "plugged in or out", "leased", "lease ended", "program with a lease gone", "layers made again", "pictures"};

namespace Before
{
#define ORIGINAL
#include "crtcs-world.h"
#undef ORIGINAL
}
namespace After
{
#include "crtcs-world.h"
}

static bool rarely(int often = 12) { return roll(often) == 0; }
static uint32_t some(int bits) { return roll(3) ? (1u << bits) - 1 : dice() & ((1u << bits) - 1); }

static Kernel invent()
{
    Kernel kernel;
    const int crtcs = rarely(30) ? 0 : 1 + roll(rarely() ? 6 : 4);
    int connectors = roll(crtcs + 3);
    if (rarely(40)) {
        connectors += 16; // most of them with nothing on them
    }
    uint32_t id = 30;
    for (int i = 0; i < crtcs; ++i) {
        kernel.crtcs.push_back({id++, rarely(40)});
    }
    const auto plane = [&](uint32_t kind, uint32_t possible) { kernel.planes.push_back({id++, kind, possible, rarely(60)}); };
    const bool shared = rarely(4);
    for (int i = 0; i < crtcs; ++i) {
        plane(1, shared ? some(crtcs) : 1u << i);
        for (int overlays = roll(3); overlays > 0; --overlays) {
            plane(0, roll(2) ? 1u << i : some(crtcs));
        }
        if (roll(4)) {
            plane(2, roll(3) ? 1u << i : some(crtcs));
        }
    }
    if (roll(2)) {
        std::ranges::shuffle(kernel.planes, dice);
    }
    for (auto &plane : kernel.planes) {
        if (crtcs && roll(3) == 0) { // whatever was on the screen before
            plane.crtc = kernel.crtcs[roll(crtcs)].id;
        }
    }
    for (int i = 0; i < connectors; ++i) {
        const uint32_t possible = some(crtcs);
        kernel.connectors.push_back({id++, possible, rarely(5) ? some(crtcs) : 0, i < 8 ? roll(4) != 0 : rarely(), rarely(8), rarely(20), rarely(60)});
        if (crtcs && roll(2)) {
            kernel.connectors.back().crtc = kernel.crtcs[roll(crtcs)].id;
        }
    }
    kernel.atomic = !rarely(6);
    kernel.virtualMachine = rarely(6);
    kernel.hotspot = roll(3);
    kernel.broken = rarely(200);
    kernel.refusesLeases = rarely(8);
    kernel.strict = rarely(4);
    kernel.most = roll(3) ? 9 : roll(crtcs + 1);
    kernel.moreWithLess = roll(2);
    static constexpr uint32_t moods[]{0, 0, 5, 50, 90, 100};
    kernel.moody = moods[roll(6)];
    kernel.seed = dice();
    return kernel;
}

static Event event()
{
    static constexpr int often[]{0, 0, 0, 0, 1, 1, 2, 3, 4, 5, 6, 6, 6};
    return {.what = often[roll(13)], .which = uint32_t(dice() >> 4), .bits = uint32_t(dice()), .accurate = rarely(3), .keepsWrong = rarely(6)};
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
                for (const int number : (*list)[i].numbers) {
                    printf(" %d", number);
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

// Two screens, and the first one takes the only CRTC that the second one can use.
static Kernel narrow()
{
    Kernel kernel;
    kernel.crtcs = {{30, false}, {31, false}};
    kernel.planes = {{32, 1, 1, false}, {33, 1, 2, false}, {34, 2, 3, false}, {35, 0, 3, false}};
    kernel.connectors = {{36, 3, 0, true, false, false, false}, {37, 1, 0, true, false, false, false}};
    return kernel;
}
static void checkOurs()
{
    std::vector<Entry> list;
    journal = &list;
    After::Life life(narrow(), false);
    check("a CRTC for both", life.configure({0, 0, 077, false, false}));
    const auto &pipelines = life.gpu->m_pipelines;
    check("they change places", pipelines[0]->crtc()->number == 31 && pipelines[1]->crtc()->number == 30);
    check("the driver was asked once", std::ranges::count_if(list, [](const Entry &entry) { return !strcmp(entry.what, "test"); }) == 1);
    pipelines[1]->setCrtc(nullptr);
    life.gpu->createLayers();
    check("no planes without a CRTC", pipelines[1]->layers().empty() && pipelines[0]->layers().size() >= 2);
    Kernel none = narrow();
    none.connectors[1].possible = 0;
    After::Life other(none, false);
    check("no CRTC at all", !other.configure({0, 0, 077, false, true}));

    // Both get what they want, and then the driver refuses everything else
    using After::DrmPipeline, After::DrmPipelineLayer;
    Kernel shared = narrow();
    shared.connectors[1].possible = 3;
    After::Life life2(shared, true);
    const auto &both = life2.gpu->m_pipelines;
    const auto ownLayers = [&] {
        return std::ranges::all_of(both, [](const DrmPipeline *pipeline) {
            return std::ranges::all_of(pipeline->layers(), [&](const DrmPipelineLayer *layer) { return layer->output == pipeline->output(); });
        });
    };
    check("only the first one", life2.configure({0, 0, 007, false, false}) && both[0]->layers().size() == 3 && ownLayers());
    After::kernel.moody = 100;
    check("no second one", !life2.configure({0, 0, 077, false, false}));
    check("the first one has all its layers again", both[0]->layers().size() == 3 && ownLayers());
    check("and the bandwidth it had", !life2.gpu->m_forceLowBandwidthMode);
    After::kernel.moody = 0, After::kernel.refusesLeases = true;
    check("no lease", !life2.gpu->leaseOutputs({life2.gpu->m_drmOutputs[1]}));
    check("its screen doesn't keep a CRTC", !both[1]->crtc() && !both[1]->enabled() && ownLayers());

    // The second one can only use the CRTC that the first one has
    After::Life life3(narrow(), true);
    const auto &movedAway = life3.gpu->m_pipelines;
    check("the first one alone", life3.configure({0, 0, 007, false, false}) && movedAway[0]->crtc()->number == 30);
    movedAway[0]->m_pending.needsModeset = true;
    life3.happen({6, 0, 0xffff | 1 << 20, false, false});
    check("it's on the screen", !life3.gpu->needsModeset() && After::kernel.connectors[0].crtc == 30);
    check("no lease of a CRTC that is in use", !life3.gpu->leaseOutputs({life3.gpu->m_drmOutputs[1]}));
    const auto isMoving = [&] {
        return movedAway[0]->crtc()->number == 31 && !movedAway[1]->crtc() && !movedAway[1]->enabled() && life3.gpu->needsModeset();
    };
    check("but it moves", isMoving());
    check("no lease before it has moved", !life3.gpu->leaseOutputs({life3.gpu->m_drmOutputs[1]}) && isMoving());
    life3.happen({6, 0, 0xffff | 1 << 20, false, false});
    check("with a modeset", !life3.gpu->needsModeset() && After::kernel.connectors[0].crtc == 31);
    const auto lease = life3.gpu->leaseOutputs({life3.gpu->m_drmOutputs[1]});
    check("then the lease works", lease && movedAway[0]->crtc()->number == 31 && movedAway[1]->crtc()->number == 30 && movedAway[1]->layers().size() == 1);
    After::kernel.moody = 100;
    check("it stays there when something else goes wrong", !life3.configure({0, 0, 007, false, false}) && movedAway[0]->crtc()->number == 31);
    life3.gpu->releaseBuffers(); // the lease ends before the card
    After::kernel = shared;

    // One screen waits for the other one, which goes away
    After::kernel.refusesLeases = false;
    check("both of them", life2.configure({0, 0, 077, false, false}));
    both[0]->m_pending.needsModeset = both[1]->m_pending.needsModeset = true;
    life2.happen({6, 0, 1 | 1 << 20, false, false}); // with no page flip on its way
    check("the first one waits", life2.gpu->m_pendingModesetFrames.size() == 1 && both[0]->m_modesetPresentPending);
    After::kernel.connectors[1].connected = false;
    list.clear();
    life2.happen({1, 9, 0, false, false});
    check("it isn't waiting any more", both.size() == 1 && life2.gpu->m_pendingModesetFrames.empty() && std::ranges::any_of(list, [](const Entry &entry) { return !strcmp(entry.what, "modeset"); }));
    journal = nullptr;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 300000;
    std::array<long, 7> happened{};
    long tests = 0, modesets = 0, works = 0, refused = 0, tooFew = 0, late = 0, saving = 0;
    for (int round = 0; round < rounds; ++round) {
        const Kernel start = invent();
        const bool modifiers = roll(2);
        Before::s_checkCrtcTimeout = After::s_checkCrtcTimeout = rarely(4) ? std::chrono::milliseconds(roll(40) - 2) : 3000ms;
        std::vector<Entry> there, here;
        const auto on = [&](std::vector<Entry> &list, auto &&work) {
            journal = &list;
            work();
            journal = nullptr;
        };
        std::optional<Before::Life> before;
        std::optional<After::Life> after;
        on(there, [&] { before.emplace(start, modifiers); });
        on(here, [&] { after.emplace(start, modifiers); });
        int what = -1;
        for (int step = 1 + roll(8); step > 0 && there == here; --step) {
            const Event next = event();
            what = next.what;
            ++happened[what];
            there.clear(), here.clear();
            on(there, [&] { before->happen(next); });
            on(here, [&] { after->happen(next); });
            for (const Entry &entry : there) {
                tests += !strcmp(entry.what, "test");
                modesets += !strcmp(entry.what, "modeset");
                if (!strcmp(entry.what, "configured")) {
                    const int result = entry.numbers[0];
                    ++(result == -1 ? works : result == int(OutputErrorCode::NotEnoughCrtcs) ? tooFew : result == int(OutputErrorCode::Timeout) ? late : refused);
                    saving += entry.numbers[2];
                }
            }
        }
        if (there == here) {
            there.clear(), here.clear();
            on(there, [&] { before.reset(); });
            on(here, [&] { after.reset(); });
            what = 7;
        }
        if (!(there == here) && ++differences <= 5) {
            printf("differ in round %d: %s\n", round, what < 0 ? "a new card" : what == 7 ? "the end" : names[what]);
            show(there, here);
        }
    }
    for (int i = 0; i < 7; ++i) {
        printf("%-28s %8ld times\n", names[i], happened[i]);
    }
    printf("%ld tests, %ld modesets. Set up: %ld work, %ld refused, %ld too few CRTCs, %ld too late, %ld with less bandwidth\n", tests, modesets, works, refused, tooFew, late, saving);
    printf("%d cards, %d differ\n\n", rounds, differences);

    checkOurs();
    printTimesHeader();
    Before::s_checkCrtcTimeout = After::s_checkCrtcTimeout = 3000s;
    const auto time = [](const char *name, const Kernel &kernel) {
        Before::Life before(kernel, true);
        After::Life after(kernel, true);
        const Event all{0, 0, 0777777777, false, false};
        printTimes(name, nanoseconds([&] { keep(before.configure(all)); }), nanoseconds([&] { keep(after.configure(all)); }));
        printTimes("  only the planes", nanoseconds([&] { before.gpu->assignOutputLayers(); }), nanoseconds([&] { after.gpu->assignOutputLayers(); }));
    };
    Kernel laptop = narrow();
    laptop.connectors.pop_back();
    time("one screen that works", laptop);
    Kernel desk;
    for (uint32_t i = 0; i < 4; ++i) {
        desk.crtcs.push_back({30 + i, false});
        desk.planes.push_back({40 + i, 1, 1u << i, false});
        desk.planes.push_back({50 + i, 2, 1u << i, false});
        desk.planes.push_back({60 + i, 0, 15, false});
        desk.connectors.push_back({70 + i, 15, 0, i < 3, false, false, false});
    }
    time("three screens that work", desk);
    desk.most = 2;
    time("three screens, but only two work", desk);
    return differences != 0;
}
