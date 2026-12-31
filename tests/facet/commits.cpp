// When commits are sent to the kernel and in which order, with KWin's original code and with ours. All of DrmCommitThread is
// cut out of both, with the real DrmAtomicCommit. The clock is made up, and so is a driver that refuses whatever it likes,
// takes too long, or forgets to say that a picture is on the screen. Both sides get the same commits at the same times, and
// everything that the kernel would see is written down in order, with the time. See tests/facet/compare.sh.
//
// Ours does this on purpose:
// - How long a picture stays on the screen is that of 60 Hz until there is a mode, and for one without a refresh rate. The
//   original reads memory that nobody has written yet, or divides by 0.
// - Which buffers are ready is looked up before commits get sorted, and not again after each question to the driver. A
//   buffer that gets ready meanwhile counts the next time. The clock stands still for these questions, so nobody sees it here.
// - A commit in front that no other joins stays the same. The original copies it and lets the main thread forget the old one.
// - The thread only looks with the lock held whether it should end, and doesn't ask the main thread about a late page flip
//   then. The original can miss that and wait forever, and the main thread for it.
// - The thread also ends while it waits for the time of the next picture. The original sleeps until then and sends it.
// - When the driver refuses a commit, the output hears of it. The original keeps the old picture until something changes.
// - When a page flip doesn't come for 12 seconds, ours stops waiting and starts over with a modeset. The original waits
//   forever, and the screen shows the same picture until then. No plan is that long, so checkOurs() has this.
// - After three of them in a row without any success, ours goes on without a modeset, so that no picture is underway forever.
// - The thread looks for a lost page flip every 5 seconds. In the original, these begin again with every new commit, so it never
//   looks while the pointer moves. compare.sh corrects this in the original too.
// - With tearing, or with a screen that waits for pictures, a commit that joins others keeps saying so. This one isn't to be
//   seen here, as both sides have our commits.
#define QT_NO_DEBUG // as KWin is built for use, without Q_ASSERT
#include <QtCore>
#include <condition_variable>
#include <deque>
#include <expected>
#include <functional>
#include <map>
#include <mutex>
#include <ranges>
#include <set>
#include <span>
#include <unordered_map>
#include <unordered_set>

#include "compare.h"
#include "effect/globals.h"
#include "facet/queue.h"

#undef qCDebug
#define qCDebug(category, ...) QNoDebug()
#undef qCWarning
#define qCWarning(category, ...) QNoDebug()
#undef qCCritical
#define qCCritical(category, ...) QNoDebug()

using namespace KWin;
using namespace std::chrono_literals;
using TimePoint = std::chrono::steady_clock::time_point;

static TimePoint now;
static struct
{
    TimePoint now() const { return ::now; }
} theClock;
static bool mainThread = true;
static long droppedByThread = 0; // pictures, which only the main thread may forget
static int failures = 0; // that an output has heard of
// When the main thread wants the thread to end
enum class End { Never, WhenAsked, AfterTimeout, Asleep };
struct Hangs { };
static std::optional<int> environmentVariableIntValue(const char *) { return std::nullopt; }

static int64_t number(TimePoint time) { return std::chrono::nanoseconds(time.time_since_epoch()).count(); }

struct Entry
{
    const char *what;
    std::vector<int64_t> numbers;
    bool operator==(const Entry &other) const { return !strcmp(what, other.what) && numbers == other.numbers; }
};
static std::vector<Entry> *journal = nullptr;
static void note(const char *what, const std::vector<int64_t> &numbers)
{
    if (journal) {
        journal->push_back({what, numbers});
    }
}

struct Driver
{
    uint32_t seed = 0, moody = 0; // how many of 100 questions it refuses
    int asked = 0;
    uint32_t next()
    {
        uint64_t x = (uint64_t(++asked) + 77) * 0x9e3779b97f4a7c15 ^ seed * 0xbf58476d1ce4e5b9;
        x = (x ^ x >> 31) * 0x94d049bb133111eb;
        return x >> 33;
    }
    bool refuses() { return next() % 100 < moody; }
};
static Driver driver;

struct Commit
{
    int number;
    uint32_t planes;
    int64_t ready; // both from when it comes
    std::optional<int64_t> target, delay;
    std::optional<bool> vrr;
    bool tearing, empty;
};
struct Event
{
    TimePoint at;
    Commit commit;
    uint32_t refresh = 0; // another mode instead of a commit
    int64_t vblank = 0;
};
struct Plan
{
    std::vector<Event> events; // the last one comes first
    uint32_t seed = 0, moody = 0, refresh = 60000;
    int64_t vblank = 500'000, interval = 16'666'666;
    bool unknownMode = false;
};

namespace Before
{
#define ORIGINAL
#include "commits-world.h"
#undef ORIGINAL
}
namespace After
{
#include "commits-world.h"
}

static bool rarely(int often = 10) { return roll(often) == 0; }

static Plan invent()
{
    static constexpr uint32_t rates[]{60000, 59940, 30000, 90000, 120000, 144000, 165000, 240000, 500000, 24000}, moods[]{0, 0, 5, 20, 60};
    Plan plan;
    plan.seed = dice();
    plan.moody = moods[roll(5)];
    plan.refresh = rates[roll(10)];
    plan.interval = 1'000'000'000'000 / plan.refresh;
    plan.vblank = roll(3) ? roll(700'000) : roll(4'000'000);
    const bool vrr = roll(2), tearing = rarely(4);
    const int hurry = 1 + roll(4); // how many commits for each picture
    TimePoint at = TimePoint(1000s);
    for (int i = 0, count = 1 + roll(roll(4) ? 12 : 60); i < count; ++i) {
        at += std::chrono::nanoseconds(rarely(20) ? roll(200'000'000) : rarely(3) ? 0 : dice() % (2 * plan.interval / hurry));
        Event event{.at = at};
        if (rarely(40)) {
            event.refresh = rates[roll(10)];
            event.vblank = roll(1'000'000);
        }
        const bool pointer = rarely(2);
        event.commit = {
            .number = i + 1,
            .planes = pointer ? 2u : roll(3) ? 1u : uint32_t(1 + roll(63)),
            .ready = pointer || roll(3) ? 0 : int64_t(roll(rarely(8) ? 60'000'000 : 9'000'000)),
            .target = pointer || rarely(4) ? std::nullopt : std::optional(int64_t(roll(3) * plan.interval + roll(2'000'000))),
            .delay = vrr && (pointer ? roll(5) != 0 : rarely(12)) ? std::optional(int64_t(roll(30'000'000))) : std::nullopt,
            .vrr = pointer && roll(4) ? std::nullopt : std::optional(vrr && !rarely(12)),
            .tearing = tearing && !pointer && !rarely(5),
            .empty = rarely(15),
        };
        plan.events.push_back(event);
    }
    std::ranges::reverse(plan.events);
    return plan;
}

template<typename World> static std::vector<Entry> live(const Plan &plan)
{
    std::vector<Entry> list;
    journal = &list;
    World world(plan);
    world.run();
    world.state();
    journal = nullptr;
    return list;
}

static void show(const std::vector<Entry> &there, const std::vector<Entry> &here)
{
    for (size_t i = 0; i < std::max(there.size(), here.size()); ++i) {
        if (i < there.size() && i < here.size() && there[i] == here[i]) {
            continue;
        }
        for (const auto &[side, list] : {std::pair("original", &there), std::pair("ours", &here)}) {
            if (i < list->size()) {
                printf("    %s, %zu of %zu: %s", side, i, list->size(), (*list)[i].what);
                for (const int64_t number : (*list)[i].numbers) {
                    printf(" %lld", (long long)number);
                }
                printf("\n");
            }
        }
        return;
    }
}

static void check(const char *what, bool right)
{
    if (!right) {
        ++differences;
        printf("wrong: %s\n", what);
    }
}
template<typename World> static bool ends(End end)
{
    World world(Plan{});
    world.end = end;
    if (end == End::AfterTimeout) {
        world.thread->m_committed = world.commit({.number = 1, .planes = 1}); // and no page flip ever comes
    }
    try {
        world.run();
    } catch (const Hangs &) {
        return false;
    }
    return true;
}
// With a picture that is only due in seconds
template<typename World> static bool endsSoon()
{
    std::vector<Entry> list;
    journal = &list;
    World world({.events = {{.at = TimePoint(1000s + 5ms), .commit = {.number = 1, .planes = 1}}}, .refresh = 100});
    world.end = End::Asleep;
    world.run();
    journal = nullptr;
    return now < TimePoint(1001s) && world.thread->m_commits.size() == 1 && std::ranges::none_of(list, [](const Entry &entry) { return !strcmp(entry.what, "commit"); });
}
static std::optional<PresentationMode> joined(std::optional<PresentationMode> first, std::optional<PresentationMode> second)
{
    After::World world(Plan{});
    const auto one = world.commit({.number = 1, .planes = 1}), other = world.commit({.number = 2, .planes = 1});
    one->m_mode = first, other->m_mode = second;
    one->merge(other.get());
    return one->m_mode;
}
// One commit every 100 seconds, and only some of them get to the screen.
static void checkLost(const std::set<int64_t> &arriving, long modesets, long sent)
{
    Plan plan;
    plan.events.push_back({.at = TimePoint(1700s), .commit = {}, .refresh = 60000}); // until then, all of them have had their time
    for (int i = 6; i > 0; --i) {
        plan.events.push_back({.at = TimePoint(1001s + i * 100s), .commit = {.number = 10 + i, .planes = 1}}); // waits for the other one
        plan.events.push_back({.at = TimePoint(1000s + i * 100s), .commit = {.number = i, .planes = 1}});
    }
    std::vector<Entry> list;
    journal = &list;
    droppedByThread = 0;
    {
        After::World world(plan);
        world.arriving = arriving;
        world.run();
        check("no lost commit is underway forever", !world.thread->m_committed && world.thread->m_commits.empty() && !world.thread->pageflipsPending());
    }
    journal = nullptr;
    const auto count = [&](const char *what) { return std::ranges::count_if(list, [&](const Entry &entry) { return !strcmp(entry.what, what); }); };
    printf("%ld commits, %ld modesets for lost ones\n", count("commit"), count("starts over"));
    check("a modeset for a lost commit, but not more than three in a row", count("starts over") == modesets && count("commit") == sent && !droppedByThread);
    check("then the connectors are looked at once", count("looks again") == 1);
}
// The first commit gets lost, and the pointer goes on moving.
static void checkLostWithPointer()
{
    Plan plan;
    for (int i = 80; i > 0; --i) {
        plan.events.push_back({.at = TimePoint(1000s + i * 500ms), .commit = {.number = i, .planes = 2}});
    }
    std::vector<Entry> list;
    journal = &list;
    {
        After::World world(plan);
        world.arriving.emplace();
        world.run();
    }
    journal = nullptr;
    const auto first = std::ranges::find_if(list, [](const Entry &entry) { return !strcmp(entry.what, "starts over"); });
    check("a pointer that moves doesn't put off the modeset", first != list.end() && first->numbers[0] < number(TimePoint(1018s)));
}

static void checkOurs()
{
    for (const End end : {End::WhenAsked, End::AfterTimeout}) {
        check("the original hangs, or this doesn't test anything", !ends<Before::World>(end));
        check("the thread ends whenever the main thread wants that", ends<After::World>(end));
    }
    check("the original sleeps on, or this doesn't test anything", !endsSoon<Before::World>());
    check("the thread doesn't wait for the next picture", endsSoon<After::World>());
    failures = 0;
    live<After::World>({.events = {{.at = TimePoint(1000s + 5ms), .commit = {.number = 1, .planes = 1}}}, .moody = 100});
    check("the output hears of a refused commit, once and in the main thread", failures == 1);
    live<After::World>({.events = {{.at = TimePoint(1000s + 5ms), .commit = {.number = 1, .planes = 1}}}});
    check("and only of refused ones", failures == 1);
    checkLost({}, 3, 9);
    checkLost({2, 12}, 4, 8);
    checkLostWithPointer();
    using enum PresentationMode;
    check("a picture on top of a pointer keeps its mode", joined({}, AdaptiveSync) == AdaptiveSync && joined(VSync, AdaptiveSync) == AdaptiveSync && joined(AdaptiveSync, VSync) == VSync);
    check("a pointer on top of a picture changes nothing", joined(AdaptiveSync, {}) == AdaptiveSync && joined(Async, {}) == Async && !joined({}, {}));
    check("tearing only if both do", joined({}, Async) == VSync && joined(VSync, AdaptiveAsync) == AdaptiveSync && joined(Async, VSync) == VSync && joined(Async, AdaptiveAsync) == AdaptiveAsync);
    for (const bool unknown : {true, false}) {
        const Plan plan{.events = {{.at = TimePoint(1000s + 5ms), .commit = {.number = 1, .planes = 1}}}, .refresh = 0, .unknownMode = unknown};
        const auto list = live<After::World>(plan);
        check("a commit is sent without a refresh rate", std::ranges::any_of(list, [](const Entry &entry) { return !strcmp(entry.what, "commit"); }));
    }
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 100000;
    std::map<std::string, long> happened;
    long added = 0, merged = 0, overtaken = 0;
    long dropped[2]{};
    for (int round = 0; round < rounds; ++round) {
        const Plan plan = invent();
        droppedByThread = 0;
        const auto there = live<Before::World>(plan);
        dropped[0] += std::exchange(droppedByThread, 0);
        const auto here = live<After::World>(plan);
        dropped[1] += droppedByThread;
        added += plan.events.size();
        for (const Entry &entry : there) {
            ++happened[entry.what];
            if (!strcmp(entry.what, "commit")) {
                std::set<int64_t> numbers;
                for (size_t i = 7; i < entry.numbers.size() - 1; i += 3) {
                    numbers.insert(entry.numbers[i]);
                }
                merged += numbers.size() > 1;
            }
            overtaken += !strcmp(entry.what, "test");
        }
        if (there != here && ++differences <= 5) {
            printf("differ in round %d, with %zu events:\n", round, plan.events.size());
            show(there, here);
        }
    }
    printf("%ld commits came, %ld were sent, %ld of them made of several, %ld tests of an order\n", added, happened["commit"], merged, overtaken);
    printf("%ld page flips, %ld other modes, pictures forgotten by the wrong thread: %ld and %ld\n", happened["page flip"], happened["margin"], dropped[0], dropped[1]);
    printf("%d plans, %d differ\n\n", rounds, differences);
    check("only the main thread forgets pictures", dropped[1] == 0);
    checkOurs();

    printTimesHeader();
    const Commit picture{.number = 1, .planes = 1, .ready = 5'000'000}, pointer{.number = 2, .planes = 2};
    const auto alone = [&](auto &&world) {
        return nanoseconds([&] {
            world.thread->addCommit(world.commit(pointer));
            world.thread->optimizeCommits(now);
            world.thread->m_commits.clear();
        });
    };
    const auto overtaking = [&](auto &&world) {
        return nanoseconds([&] {
            world.thread->addCommit(world.commit(picture));
            world.thread->addCommit(world.commit(pointer));
            world.thread->optimizeCommits(now);
            world.thread->m_commits.clear();
            world.thread->m_commitsToDelete.clear();
        });
    };
    const Plan plan;
    printTimes("one commit", alone(Before::World(plan)), alone(After::World(plan)));
    printTimes("the pointer overtakes", overtaking(Before::World(plan)), overtaking(After::World(plan)));
    return differences != 0;
}
