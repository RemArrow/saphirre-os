// Night Light: KWin's whole functions around the colour temperature against ours, for days and evenings with changes at
// arbitrary times. What drives them is a stand-in.
// One difference is on purpose: when a change takes no time at all, we are at its end the moment it starts.
#include <QtGui>
#include "compare.h"
#include "facet/night.h"
#include "plugins/nightlight/constants.h"

#undef qCCritical
#define qCCritical(...) QNoDebug()
#undef Q_EMIT
#define Q_EMIT ++signals_,

using DateTimes = QPair<QDateTime, QDateTime>;
static QDateTime now;
enum class NightLightMode { DarkLight, Constant };

struct KDarkLightTransition
{
    enum Type { Morning, Evening };
    enum Relation { Upcoming, InProgress, Passed };
    Type m_type;
    DateTimes m_times;
    Type type() const { return m_type; }
    Relation test(const QDateTime &when) const { return when < m_times.first ? Upcoming : when < m_times.second ? InProgress : Passed; }
    QDateTime startDateTime() const { return m_times.first; }
    QDateTime endDateTime() const { return m_times.second; }
};
struct Schedule
{
    KDarkLightTransition previous, next;
    const Schedule &schedule() const { return *this; }
    const KDarkLightTransition *previousTransition(const QDateTime &) const { return &previous; }
    const KDarkLightTransition *nextTransition(const QDateTime &) const { return &next; }
};

#define MANAGER \
    struct QTimer \
    { \
        int interval = -1; \
        void setSingleShot(bool) { } \
        void start(int time) { interval = time; } \
        static void timeout() { } \
    }; \
    struct NightLightManager \
    { \
        bool m_active, m_running, m_daylight; \
        NightLightMode m_mode; \
        int m_dayTargetTemperature, m_nightTargetTemperature, m_currentTemperature, m_targetTemperature; \
        const Schedule *m_darkLightScheduler; \
        DateTimes m_prev, m_next; \
        std::unique_ptr<QTimer> m_slowUpdateStartTimer, m_slowUpdateTimer, m_quickAdjustTimer, m_previewTimer; \
        int signals_ = 0, committed = 0; \
        void connect(auto &&...) { } \
        NightLightMode mode() const { return m_mode; } \
        bool daylight() const { return m_daylight; } \
        void setDaylight(bool on) { m_daylight = on; } \
        qint64 previousTransitionDuration() const { return m_prev.first.msecsTo(m_prev.second); } \
        void targetTemperatureChanged() { } \
        void previousTransitionTimingsChanged() { } \
        void scheduledTransitionTimingsChanged() { } \
        void commitGammaRamps(int temperature) { m_currentTemperature = temperature; ++committed; } \
        void resetQuickAdjustTimer(int); \
        void quickAdjust(int); \
        void resetSlowUpdateTimers(); \
        void slowUpdate(int); \
        void cancelAllTimers(); \
        void updateTargetTemperature(); \
        void updateTransitionTimings(const QDateTime &); \
        int currentTargetTemperature() const; \
    };

namespace KWin
{
namespace Old
{
MANAGER
#include "night-old.inc"
}
namespace New
{
MANAGER
#include "night-new.inc"
}
}

static long quick, slow, steps, changing;
struct Scene
{
    bool active, running, daylight, preview, elsewhere;
    NightLightMode mode;
    int day, night, current, target;
    Schedule schedule;
};

template<typename Manager>
static std::vector<int> evening(const Scene &s)
{
    Manager m{s.active, s.running, s.daylight, s.mode, s.day, s.night, s.current, s.target, &s.schedule};
    std::vector<int> seen;
    auto note = [&] {
        for (const auto *timer : {&m.m_slowUpdateStartTimer, &m.m_slowUpdateTimer, &m.m_quickAdjustTimer}) {
            seen.push_back(*timer ? (*timer)->interval : -2);
        }
        seen.insert(seen.end(), {m.m_currentTemperature, m.m_targetTemperature, m.m_daylight, m.signals_, m.committed});
    };
    m.updateTransitionTimings(now);
    m.updateTargetTemperature();
    note();
    const int wanted = s.elsewhere ? s.target : m.currentTargetTemperature();
    seen.push_back(wanted);
    if (s.preview) {
        m.m_previewTimer = std::make_unique<typename std::remove_reference_t<decltype(*m.m_previewTimer)>>();
    }
    m.resetQuickAdjustTimer(wanted);
    note();
    quick += bool(m.m_quickAdjustTimer);
    for (int i = 0; i < 200 && m.m_quickAdjustTimer; ++i, ++steps) {
        m.quickAdjust(wanted);
    }
    note();
    slow += bool(m.m_slowUpdateTimer);
    for (int i = 0; i < 200 && m.m_slowUpdateTimer; ++i, ++steps) {
        m.slowUpdate(m.m_targetTemperature);
        seen.push_back(m.m_currentTemperature);
    }
    note();
    return seen;
}

int main()
{
    using namespace KWin;
    const QDateTime start(QDate(2026, 12, 24), QTime(12, 0), QTimeZone::utc());
    constexpr int rounds = 100000;
    for (int i = 0; i < rounds; ++i) {
        now = start.addMSecs(roll(86400000));
        // The previous change can still be going on, or it's even the next one that has begun already.
        const auto kind = [] { return KDarkLightTransition::Type(roll(2)); };
        const int length = roll(4) ? 1 + roll(3600000) : 1 + roll(3);
        const auto first = now.addMSecs(-qint64(roll(5) ? roll(2 * length) : roll(40000000)) + (roll(9) ? 0 : roll(5000)));
        const auto second = now.addMSecs(roll(9) ? 1 + roll(40000000) : -roll(3));
        const auto one = kind();
        const auto other = roll(8) ? KDarkLightTransition::Type(!one) : kind();
        const int day = Facet::facet_night_limit(qint64(roll(9000)) - 500), night = Facet::facet_night_limit(roll(8000));
        const Scene scene{roll(9) != 0, roll(9) != 0, roll(2) != 0, roll(6) == 0, roll(4) == 0, NightLightMode(roll(5) == 0), day, night, 1000 + roll(5501), 1000 + roll(5501),
                          {{one, {first, first.addMSecs(length)}}, {other, {second, second.addMSecs(length)}}}};
        const long before = quick + slow;
        const auto theirs = evening<Old::NightLightManager>(scene), our = evening<New::NightLightManager>(scene);
        changing += quick + slow != before;
        if (theirs != our && ++differences <= 8) {
            printf("differs: from %d to %d, day %d, night %d:", scene.current, scene.target, day, night);
            for (size_t j = 0; j < std::min(theirs.size(), our.size()); ++j) {
                if (theirs[j] != our[j]) {
                    printf(" [%zu] %d, ours %d", j, theirs[j], our[j]);
                }
            }
            printf("\n");
        }
    }
    // Everything that can come from the settings, and from D-Bus as an unsigned number.
    for (qint64 kelvin : {qint64(-1), qint64(0), qint64(999), qint64(1000), qint64(1001), qint64(6499), qint64(6500), qint64(6501), qint64(INT_MAX), qint64(UINT_MAX)}) {
        const int expected = kelvin < 0 ? 1000 : int(std::clamp<uint>(kelvin, MIN_TEMPERATURE, DEFAULT_DAY_TEMPERATURE));
        differences += Facet::facet_night_limit(kelvin) != expected;
    }
    printf("%d evenings: %ld with timers, %ld quick and %ld slow changes in %ld steps: %d differ\n", rounds, changing, quick / 2, slow / 2, steps / 2, differences);
    return differences != 0 || !quick || !slow;
}
