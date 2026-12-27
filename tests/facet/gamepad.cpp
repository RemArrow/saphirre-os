// A game controller as a keyboard and a mouse: KWin's whole device against ours, with controllers whose axes go from anywhere to
// anywhere, and events that make sense or don't.
#include <QtGui>
#include <array>
#include <linux/input.h>
#include <xkbcommon/xkbcommon.h>

#include "compare.h"
#include "facet/gamepad.h"
#include "input-world.h"

#undef qCWarning
#define qCWarning(...) QNoDebug()
#undef qCDebug
#define qCDebug(...) QNoDebug()

struct libevdev
{
    int least[ABS_CNT], most[ABS_CNT];
};
static int libevdev_get_abs_minimum(const libevdev *device, uint code) { return code < ABS_CNT ? device->least[code] : 0; }
static int libevdev_get_abs_maximum(const libevdev *device, uint code) { return code < ABS_CNT ? device->most[code] : 0; }

namespace World
{
struct QTimer
{
    bool active = false;
    int starts = 0;
    void setSingleShot(bool) { }
    void setInterval(int) { }
    void setTimerType(Qt::TimerType) { }
    void timeout() { }
    void start() { active = true, ++starts; }
    void stop() { active = false; }
    bool isActive() const { return active; }
};
static void connect(auto &&...) { }
}

namespace KWin
{
struct InputMethod
{
    bool active = false;
    bool isActive() const { return active; }
    void forceActivate() { notes.push_back(20), active = true; }
    void setActive(bool now) { notes.push_back(21), active = now; }
    InputMethod *inputMethod() { return this; }
};
static InputMethod method;
static InputMethod *kwinApp() { return &method; }
struct Input
{
    Xkb keys;
    Xkb *keyboard() { return &keys; }
};
static Input *input()
{
    static Input all;
    return &all;
}
}

namespace Old
{
using namespace KWin;
using World::QTimer, World::connect;
#include "gamepad-old.inc"
}
namespace New
{
using namespace KWin;
using World::QTimer, World::connect;
#include "gamepad-new.inc"
}

static int number()
{
    static const int odd[] = {0, 1, -1, 2, 255, -128, 32767, -32768, INT_MAX, INT_MIN, 1023, INT_MAX - 1};
    return roll(2) ? odd[roll(std::size(odd))] : roll(4001) - 2000;
}
static int between(int least, int most)
{
    return least >= most || roll(20) == 0 ? number() : int(least + int64_t(dice()) % (int64_t(most) - least + 1));
}

int main()
{
    constexpr int rounds = 60000, length = 200;
    static const int keys[] = {BTN_SOUTH, BTN_EAST, BTN_NORTH, BTN_WEST, BTN_TL, BTN_TR, BTN_START, BTN_SELECT, BTN_TL2, BTN_C, BTN_MODE, KEY_A, BTN_LEFT};
    static const int axes[] = {ABS_X, ABS_Y, ABS_RX, ABS_RY, ABS_Z, ABS_RZ, ABS_HAT0X, ABS_HAT0Y, ABS_HAT2X, ABS_HAT2Y, ABS_HAT1X, ABS_GAS, ABS_MISC};
    long sent[8] = {}, shown = 0, moving = 0;
    again = [] { return false; };
    for (int round = 0; round < rounds; ++round) {
        libevdev device{};
        const bool sane = roll(4);
        for (int i = 0; i < ABS_CNT; ++i) {
            const bool hat = i == ABS_HAT0X || i == ABS_HAT0Y;
            device.least[i] = hat ? -1 : sane ? (i == ABS_Z || i == ABS_RZ ? 0 : -32768) : number();
            device.most[i] = hat ? 1 : sane ? (i == ABS_Z || i == ABS_RZ ? 255 : 32767) : number();
        }
        seed = dice();
        Old::EmulatedInputDevice old(&device);
        New::EmulatedInputDevice ours(&device);
        for (int i = 0; i < length; ++i) {
            const bool axis = roll(3), steps = roll(4) == 0;
            input_event event{};
            event.input_event_sec = roll(100000);
            event.input_event_usec = roll(1000000);
            event.type = roll(30) == 0 ? roll(6) : axis ? EV_ABS : EV_KEY;
            event.code = roll(30) == 0 ? roll(0x300) : axis ? axes[roll(std::size(axes))] : keys[roll(std::size(keys))];
            const bool hat = event.code == ABS_HAT0X || event.code == ABS_HAT0Y, known = axis && event.code < ABS_CNT;
            event.value = known && !hat ? between(device.least[event.code], device.most[event.code]) : roll(20) == 0 ? number() : hat ? roll(3) - 1 : roll(3);
            const bool open = roll(2);
            const auto happen = [&](auto &side) {
                notes.clear();
                KWin::method.active = open;
                input_event mine = event;
                side.emulateInputDevice(mine);
                if (steps) {
                    side.handleAnalogStickInput();
                }
                notes.insert(notes.end(), {double(side.m_timer.active), double(side.m_timer.starts), double(KWin::method.active)});
                return notes;
            };
            const auto a = happen(old), b = happen(ours);
            const int first = a.size() > 3 ? int(a[0]) : 0;
            sent[first < 8 ? first : 0]++;
            shown += first == 20 || first == 21;
            moving += old.m_timer.active;
            if (a.size() != b.size() || memcmp(a.data(), b.data(), a.size() * sizeof(double))) {
                if (++differences <= 5) {
                    printf("differs: round %d, step %d, type %d, code %#x, value %d:", round, i, event.type, event.code, event.value);
                    for (size_t j = 0; j < std::max(a.size(), b.size()); ++j) {
                        printf(" %.17g|%.17g", j < a.size() ? a[j] : -99, j < b.size() ? b[j] : -99);
                    }
                    printf("\n");
                }
                break;
            }
        }
    }

    libevdev device{};
    std::ranges::fill(device.least, -32768);
    std::ranges::fill(device.most, 32767);
    Old::EmulatedInputDevice old(&device);
    New::EmulatedInputDevice ours(&device);
    printTimesHeader();
    for (const auto &[name, type, code, value] : {std::tuple("a button", EV_KEY, BTN_TL, 1), std::tuple("a stick", EV_ABS, ABS_X, 20000)}) {
        input_event event{};
        event.type = type, event.code = code, event.value = value;
        const auto time = [&](auto &side) { return nanoseconds([&] { notes.clear(); side.emulateInputDevice(event); keep(notes); }); };
        printTimes(name, time(old), time(ours));
    }
    const auto step = [&](auto &side) { return nanoseconds([&] { notes.clear(); side.handleAnalogStickInput(); keep(notes); }); };
    printTimes("one step of the pointer", step(old), step(ours));
    printf("%d controllers, %d events each: first a key %ld, button %ld, motion %ld, keyboard on the screen %ld, moving after %ld: %d differ\n", rounds, length, sent[1], sent[2], sent[7], shown, moving, differences);
    return differences != 0 || !sent[1] || !sent[2] || !sent[7] || !shown || !moving;
}
