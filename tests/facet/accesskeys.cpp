// Bounce, slow, sticky and mouse keys, with KWin's original code and with ours. Both are cut out of the plugins, get the
// same settings, keys and clicks, and have to do the same. See tests/facet/compare.sh.
#include <QtCore>
#include <linux/input-event-codes.h>

#include "compare.h"
#include "facet/keys.h"

#define KWIN_BUILD_NOTIFICATIONS 1

namespace KWin
{
enum class KeyboardKeyState { Released, Pressed, Repeated };
enum class PointerButtonState { Released, Pressed };
struct KeyboardKeyEvent
{
    KeyboardKeyState state;
    Qt::Key key;
    quint32 nativeScanCode;
    std::chrono::microseconds timestamp;
};
struct PointerButtonEvent
{
    PointerButtonState state;
};
}
using namespace KWin;

struct KLazyLocalizedString
{
    const char *text;
    QString toString() const { return QString::fromLatin1(text); }
};
static KLazyLocalizedString kli18n(const char *text) { return {text}; }

struct KConfigGroup
{
    QHash<QByteArray, int> values;
    template<typename T>
    T readEntry(const char *key, T fallback) const { return T(values.value(key, fallback)); }
};
static std::chrono::steady_clock::time_point now;

namespace Original
{
#include "accesskeys.inc"
#include "accesskeys-old.inc"
}
namespace Ours
{
#include "accesskeys.inc"
#include "accesskeys-new.inc"
}

static void check(const char *what, bool same)
{
    if (!same && ++differences < 20) {
        printf("%s differs\n", what);
    }
}

static void compareAll(const char *what)
{
    const auto &a = Original::theInput;
    const auto &b = Ours::theInput;
    check(what, a.installed == b.installed && a.devices == b.devices && Original::bells == Ours::bells && Original::notifications == Ours::notifications);
    check("modifiers", a.keys.latched == b.keys.latched && a.keys.locked == b.keys.locked);
    check("news about modifiers", a.keys.forwarded == b.keys.forwarded && a.keys.changed == b.keys.changed && Original::QTimer::later == Ours::QTimer::later);
}

static void reset()
{
    Original::theInput = {};
    Ours::theInput = {};
    Original::bells = Ours::bells = 0;
    Original::notifications.clear();
    Ours::notifications.clear();
}

static const Qt::Key keys[] = {Qt::Key_Shift, Qt::Key_Control, Qt::Key_Alt, Qt::Key_Meta, Qt::Key_AltGr, Qt::Key_A, Qt::Key_B, Qt::Key_CapsLock, Qt::Key(0)};
static const int scans[] = {KEY_KP1, KEY_KP2, KEY_KP3, KEY_KP4, KEY_KP5, KEY_KP6, KEY_KP7, KEY_KP8, KEY_KP9, KEY_KPSLASH, KEY_KPASTERISK, KEY_KPMINUS, KEY_KP0, KEY_A};

static KeyboardKeyEvent someKey(int kinds)
{
    return {KeyboardKeyState(roll(3)), keys[roll(kinds)], quint32(scans[roll(14)]), std::chrono::duration_cast<std::chrono::microseconds>(now.time_since_epoch())};
}

static KConfigGroup someSettings()
{
    KConfigGroup group;
    for (const char *key : {"BounceKeys", "SlowKeys", "StickyKeys", "MouseKeys"}) {
        if (roll(8)) {
            group.values[key] = roll(5) != 0;
        }
    }
    for (const char *key : {"SlowKeysPressBeep", "SlowKeysAcceptBeep", "SlowKeysRejectBeep", "StickyKeysLatch", "kNotifyModifiers", "StickyKeysAutoOff", "StickyKeysBeep"}) {
        if (roll(3)) {
            group.values[key] = roll(2);
        }
    }
    for (const char *key : {"BounceKeysDelay", "SlowKeysDelay"}) {
        if (roll(3)) {
            group.values[key] = roll(6) ? roll(40) * 10 : roll(500) - 100;
        }
    }
    for (auto [key, limit] : {std::pair{"MKTimeToMax", 60}, {"MKCurve", 2000}, {"MKMaxSpeed", 200}, {"MKDelay", 500}, {"MKInterval", 100}}) {
        if (roll(3)) {
            group.values[key] = roll(limit) - (key[2] == 'C' ? 1000 : 0);
        }
    }
    return group;
}

// Bounce, slow and sticky keys share their events here. Each has its own round.
template<typename A, typename B>
static void type(const char *what, int kinds)
{
    for (int round = 0; round < 3000; ++round) {
        reset();
        A a;
        B b;
        for (int step = 0; step < 120; ++step) {
            now += std::chrono::microseconds(roll(2) ? roll(150000) : roll(40) * 10000); // often exactly as long as the delay
            if (step == 0 || roll(30) == 0) {
                const KConfigGroup group = someSettings();
                a.loadConfig(group);
                b.loadConfig(group);
                compareAll("settings");
            }
            if (!Original::theInput.installed) {
                continue; // nobody asks the filter then, and the original has no delay yet
            }
            if constexpr (requires(PointerButtonEvent *event) { a.pointerButton(event); }) {
                if (roll(10) == 0) {
                    PointerButtonEvent click{PointerButtonState(roll(2))};
                    check("a click", a.pointerButton(&click) == b.pointerButton(&click));
                    compareAll("a click");
                    Original::QTimer::later = Ours::QTimer::later = false;
                }
            }
            KeyboardKeyEvent first = someKey(kinds), second = first;
            check(what, a.keyboardKey(&first) == b.keyboardKey(&second) && first.state == second.state);
            compareAll(what);
        }
    }
}

static bool same(const QPointF &a, const QPointF &b) { return memcmp(&a, &b, sizeof(a)) == 0 || (a.x() == b.x() && a.y() == b.y()); }

static void mouse()
{
    using A = Original::MouseKeysInputDevice;
    using B = Ours::MouseKeysInputDevice;
    for (int round = 0; round < 3000; ++round) {
        reset();
        Original::MouseKeysFilter a;
        Ours::MouseKeysFilter b;
        for (int step = 0; step < 100; ++step) {
            if (step == 0 || roll(40) == 0) {
                const KConfigGroup group = someSettings();
                a.loadConfig(group);
                b.loadConfig(group);
            }
            KeyboardKeyEvent event = someKey(1);
            check("mouse keys", a.keyboardKey(&event) == b.keyboardKey(&event));
            for (int i = roll(4); i > 0 && a.m_delayTimer.running && b.m_delayTimer.running; --i) {
                roll(3) ? (a.repeatTriggered(), b.repeatTriggered()) : (a.delayTriggered(), b.delayTriggered());
            }
            compareAll("devices");
            check("timers", a.m_delayTimer.running == b.m_delayTimer.running && a.m_repeatTimer.running == b.m_repeatTimer.running
                      && a.m_delayTimer.starts == b.m_delayTimer.starts && a.m_repeatTimer.starts == b.m_repeatTimer.starts
                      && a.m_delayTimer.interval == b.m_delayTimer.interval && a.m_repeatTimer.interval == b.m_repeatTimer.interval);
            check("clicks", A::clicks == B::clicks && A::frames == B::frames);
            check("moves", std::ranges::equal(A::moves, B::moves, same));
            A::moves.clear();
            B::moves.clear();
            A::clicks.clear();
            B::clicks.clear();
        }
    }
}

template<typename Filter>
static double time()
{
    reset();
    Filter filter;
    KConfigGroup group;
    group.values = {{"BounceKeys", 1}, {"SlowKeys", 1}, {"StickyKeys", 1}, {"MouseKeys", 1}};
    filter.loadConfig(group);
    int i = 0;
    return nanoseconds([&] {
        const int turn = i++ % 4;
        now += std::chrono::milliseconds(3);
        KeyboardKeyEvent event{turn % 2 ? KeyboardKeyState::Released : KeyboardKeyState::Pressed, turn / 2 ? Qt::Key_A : Qt::Key_Shift, KEY_KP5, std::chrono::microseconds(now.time_since_epoch().count() / 1000)};
        keep(filter.keyboardKey(&event));
        if constexpr (requires { Filter::m_inputDevice; }) {
            Original::MouseKeysInputDevice::clicks.clear();
            Ours::MouseKeysInputDevice::clicks.clear();
        }
    });
}

int main()
{
    now += std::chrono::hours(1);
    type<Original::BounceKeysFilter, Ours::BounceKeysFilter>("bounce keys", 9);
    type<Original::SlowKeysFilter, Ours::SlowKeysFilter>("slow keys", 4);
    type<Original::StickyKeysFilter, Ours::StickyKeysFilter>("sticky keys", 7);
    mouse();
    printf("accesskeys: %d differences\n", differences);
    printTimesHeader();
    printTimes("bounce keys", time<Original::BounceKeysFilter>(), time<Ours::BounceKeysFilter>());
    printTimes("slow keys", time<Original::SlowKeysFilter>(), time<Ours::SlowKeysFilter>());
    printTimes("sticky keys", time<Original::StickyKeysFilter>(), time<Ours::StickyKeysFilter>());
    printTimes("mouse keys", time<Original::MouseKeysFilter>(), time<Ours::MouseKeysFilter>());
    return differences != 0;
}
