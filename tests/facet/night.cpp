// Night Light: KWin's whole manager against ours, for days with changes at any time: other settings, pauses, previews,
// new screens, other sessions, sleep, a clock that jumps and new schedules. The schedules are those of KDE's library.
// Two differences are on purpose. When a change takes no time at all, we are at its end the moment it starts. And when
// KDE's service for day and night has no schedule at all, KWin's reads one that isn't there; with ours, it stays day.
// These things are wrong with the original, and compare.sh repairs them there too:
// - A preview that ends before its first step went on all the same. With the night's temperature all day long, or with Night
//   Light switched off, the screen kept the preview's colour.
// - A new temperature that is at most 50 K away was ignored, also when Night Light was switched off.
// - The last step towards day or night is often a smaller one. It came after the change was over: 45 minutes late for 20 K.
#include <QtGui>
#include <functional>
#include <kdarklightschedule.h>
#include "compare.h"
#include "facet/night.h"
#include "plugins/nightlight/constants.h"

#undef qCCritical
#define qCCritical(...) world->complain()

struct Scene
{
    bool enabled = false;
    int mode = 1, day = 6500, night = 4500;
    QList<KDarkLightCycle> cycles;
};

// What the class says about itself whenever it sends a signal
#define SIGNALS \
    static std::vector<qint64> facts(const NightLightManager &m) \
    { \
        const QDateTime before = m.previousTransitionDateTime(), after = m.scheduledTransitionDateTime(); \
        return {m.isInhibited(), m.isEnabled(), m.isRunning(), m.currentTemperature(), m.targetTemperature(), m.mode(), m.daylight(), \
                before.isValid(), before.isValid() ? before.toMSecsSinceEpoch() : 0, m.previousTransitionDuration(), \
                after.isValid(), after.isValid() ? after.toMSecsSinceEpoch() : 0, m.scheduledTransitionDuration()}; \
    } \
    static void tell(NightLightManager *m, int signal) \
    { \
        world->notes.push_back(1000 + signal); \
        const auto now = facts(*m); \
        world->notes.insert(world->notes.end(), now.begin(), now.end()); \
        if (signal == 0) { \
            m->send(); \
        } \
    } \
    void NightLightManager::inhibitedChanged() { tell(this, 0); } \
    void NightLightManager::enabledChanged() { tell(this, 1); } \
    void NightLightManager::runningChanged() { tell(this, 2); } \
    void NightLightManager::currentTemperatureChanged() { tell(this, 3); } \
    void NightLightManager::targetTemperatureChanged() { tell(this, 4); } \
    void NightLightManager::modeChanged() { tell(this, 5); } \
    void NightLightManager::daylightChanged() { tell(this, 6); } \
    void NightLightManager::previousTransitionTimingsChanged() { tell(this, 7); } \
    void NightLightManager::scheduledTransitionTimingsChanged() { tell(this, 8); }

namespace KWin
{
namespace Old
{
#include "night-world.inc"
#include "night-old.inc"
SIGNALS
static std::array<QTimer *, 4> timers(NightLightManager &m)
{
    return {m.m_slowUpdateStartTimer.get(), m.m_slowUpdateTimer.get(), m.m_quickAdjustTimer.get(), m.m_previewTimer.get()};
}
}
namespace New
{
#include "night-world.inc"
#include "night-new.inc"
SIGNALS
static std::array<QTimer *, 4> timers(NightLightManager &m)
{
    return {&m.m_timers[0], &m.m_timers[1], &m.m_timers[2], &m.m_timers[3]};
}
}
}

enum Deed { Fire, Toggle, Inhibit, Release, Preview, EndPreview, Settings, Leave, Return, Wake, Screen, Skew, Schedule, Deeds };
static const char *const names[] = {"timer", "toggle", "inhibit", "release", "preview", "end of preview", "settings", "leave", "return", "wake", "screen", "skew", "schedule"};
struct Event
{
    Deed deed;
    qint64 clock;
    int value;
    Scene scene;
};

template<typename Manager, typename World>
static std::vector<qint64> happen(Manager &manager, World &world, const Event &event)
{
    world.clock = event.clock;
    world.scene = event.scene;
    world.notes.clear();
    switch (event.deed) {
    case Fire: {
        auto *timer = timers(manager)[event.value];
        if (timer->once) {
            timer->running = false;
        } else {
            timer->due += timer->interval;
        }
        timer->send();
        break;
    }
    case Toggle: manager.toggle(); break;
    case Inhibit: manager.inhibit(); break;
    case Release: manager.uninhibit(); break;
    case Preview: manager.preview(event.value); break;
    case EndPreview: manager.stopPreview(); break;
    case Settings: world.watcher->send(); break;
    case Leave: world.theSession.send(false); break;
    case Return: world.theSession.send(true); break;
    case Wake:
        for (const auto &call : world.theSession.others) {
            call(false);
        }
        break;
    case Screen: world.backend.send(); break;
    case Skew:
        if (world.notifier->active) {
            world.notifier->send();
        }
        break;
    case Schedule:
        if (world.provider) {
            world.provider->send();
        }
        break;
    case Deeds: break;
    }
    // And how it is after that
    const auto now = facts(manager);
    world.notes.insert(world.notes.end(), now.begin(), now.end());
    world.notes.push_back(world.notifier->active);
    for (const auto *timer : timers(manager)) {
        const bool running = timer && timer->running;
        world.notes.insert(world.notes.end(), {running, running ? timer->interval : 0, running ? timer->due : 0});
    }
    return world.notes;
}

static constexpr qint64 Hour = 3600000;

static QList<KDarkLightCycle> cycles(qint64 clock)
{
    QList<KDarkLightCycle> result;
    // Also schedules that ended long ago, and those that begin later
    const qint64 first = clock - Hour * (roll(6) ? roll(60) : roll(600) - 200);
    const int days = 1 + roll(5);
    const qint64 length = roll(5) ? 1 + roll(2 * Hour) : 1 + roll(3), half = Hour + roll(10 * Hour);
    const auto at = [](qint64 time) { return QDateTime::fromMSecsSinceEpoch(time); };
    for (int day = 0; day < days; ++day) {
        const qint64 noon = first + day * 24 * Hour + roll(120000);
        const qint64 morning = noon - half, evening = noon + half;
        result.append(KDarkLightCycle(at(noon), KDarkLightTransition(KDarkLightTransition::Morning, at(morning), at(morning + length)),
                                      KDarkLightTransition(KDarkLightTransition::Evening, at(evening), at(evening + length))));
    }
    return result;
}

static void settle(Scene &scene)
{
    static const int odd[] = {0, -1, 999, 1000, 1001, 6499, 6500, 6501, INT_MAX, INT_MIN};
    scene.enabled = roll(6);
    scene.mode = roll(8) ? 1 : std::array{0, 0, 0, 2, 77}[roll(5)];
    scene.day = roll(4) ? 4000 + roll(2501) : odd[roll(10)];
    scene.night = roll(4) ? 1000 + roll(5501) : odd[roll(10)];
}

int main()
{
    using namespace KWin;
    constexpr int rounds = 3000, length = 400;
    long fired[4] = {}, done[Deeds] = {}, slow = 0;
    for (int round = 0; round < rounds; ++round) {
        Event event{Deeds, QDateTime(QDate(2026, 1 + roll(12), 1 + roll(28)), QTime(0, 0)).toMSecsSinceEpoch() + roll(24 * Hour), 0, {}};
        settle(event.scene);
        event.scene.cycles = cycles(event.clock);
        Old::World before;
        New::World after;
        before.clock = after.clock = event.clock;
        before.scene = after.scene = event.scene;
        Old::world = &before;
        New::world = &after;
        Old::NightLightManager old;
        New::NightLightManager ours;
        int pauses = 0;
        bool here = true;
        for (int i = 0; i < length; ++i) {
            if (i > 0) { // At first, only what the constructors have done
                int first = -1;
                const auto waiting = timers(old);
                for (int timer = 0; timer < 4; ++timer) {
                    if (waiting[timer] && waiting[timer]->running && (first < 0 || waiting[timer]->due < waiting[first]->due)) {
                        first = timer;
                    }
                }
                event.deed = Deed(1 + roll(Deeds - 1));
                // Mostly the timers, so that changes come to their end
                if (first >= 0 && roll(20)) {
                    event.deed = Fire;
                    event.value = first;
                    // Qt rounds long times to a second.
                    const qint64 due = waiting[first]->due + (waiting[first]->interval > 20000 ? roll(1000) - 500 : roll(4));
                    event.clock = std::max(event.clock, due);
                    ++fired[first];
                    slow += first == 1;
                } else {
                    event.clock += roll(3) ? roll(5000) : roll(8 * Hour);
                    if (event.deed == Release && !pauses) {
                        event.deed = Inhibit;
                    } else if (event.deed == Leave || event.deed == Return) {
                        here = !here;
                        event.deed = here ? Return : Leave;
                    } else if (event.deed == Preview) {
                        event.value = roll(4) ? 900 + roll(6000) : std::array{0, 1, INT_MAX, -1}[roll(4)];
                    } else if (event.deed == Settings) {
                        settle(event.scene);
                    } else if (event.deed == Skew || event.deed == Wake) {
                        event.clock += qint64(roll(100) - 40) * Hour + roll(Hour);
                    } else if (event.deed == Schedule) {
                        event.scene.cycles = cycles(event.clock);
                    }
                    pauses += (event.deed == Inhibit) - (event.deed == Release);
                }
                ++done[event.deed];
            }
            const auto theirs = i ? happen(old, before, event) : before.notes, our = i ? happen(ours, after, event) : after.notes;
            if (theirs != our) {
                if (++differences <= 5) {
                    printf("differs: round %d, step %d, %s %d:", round, i, i ? names[event.deed] : "start", event.value);
                    for (size_t j = 0; j < std::max(theirs.size(), our.size()); ++j) {
                        const qint64 a = j < theirs.size() ? theirs[j] : -99, b = j < our.size() ? our[j] : -99;
                        if (a != b) {
                            printf(" [%zu] %lld, ours %lld", j, (long long)a, (long long)b);
                        }
                    }
                    printf("\n");
                }
                break;
            }
        }
    }

    // Nobody knows when it gets dark: it stays day, and nothing changes.
    New::World empty;
    empty.clock = 1766800000000;
    empty.scene = {.enabled = true, .mode = 1, .day = 6000, .night = 3000, .cycles = {}};
    New::world = &empty;
    New::NightLightManager lost;
    differences += lost.currentTemperature() != 6000 || !lost.daylight() || !lost.isRunning() || lost.scheduledTransitionDateTime().isValid();

    // Both in the middle of an evening
    Old::World before;
    New::World after;
    before.clock = after.clock = empty.clock;
    before.scene = after.scene = {.enabled = true, .mode = 1, .day = 6000, .night = 3000, .cycles = cycles(empty.clock)};
    Old::world = &before;
    New::world = &after;
    Old::NightLightManager old;
    New::NightLightManager ours;
    printTimesHeader();
    printTimes("everything anew", nanoseconds([&] { before.notes.clear(); old.resetAllTimers(); }), nanoseconds([&] { after.notes.clear(); ours.resetAllTimers(); }));
    printTimes("a new screen", nanoseconds([&] { before.notes.clear(); old.hardReset(); }), nanoseconds([&] { after.notes.clear(); ours.hardReset(); }));

    printf("%d nights: timers", rounds);
    for (int i = 0; i < 4; ++i) {
        printf(" %ld", fired[i]);
        differences += !fired[i];
    }
    for (int i = 1; i < Deeds; ++i) {
        printf(", %s %ld", names[i], done[i]);
        differences += !done[i];
    }
    printf(": %d differ\n", differences);
    return differences != 0;
}
