// A game controller as a keyboard and a mouse: KWin's whole class against ours, with controllers whose axes go from anywhere to
// anywhere, events that make sense or don't, events that got lost, and games that want the controller for themselves.
//
// These things are wrong with the original. compare.sh, the lines below and the made-up compositor repair them there:
// - What is held when a game opens the controller, or when it's unplugged, stays down for good.
// - What libevdev finds out after it has lost events doesn't count, so a button that was let go meanwhile stays down.
// - A cross that goes from left to right at once holds both keys.
// - If two controllers, or two keys that both need shift, hold the same key, it's up as soon as one of them lets go. That can
//   even be a button that went down while a game had the controller, so the original doesn't hear of those here.
// - A key goes up where the keyboard has it by then, and not where it was pressed.
#include <QtGui>
#include <array>
#include <deque>
#include <linux/input.h>
#include <set>
#include <xkbcommon/xkbcommon.h>

#include "compare.h"
#include "facet/devices.h"
#include "facet/gamepad.h"
#include "input-world.h"

#undef qCWarning
#define qCWarning(...) QNoDebug()
#undef qCDebug
#define qCDebug(...) QNoDebug()

struct libevdev
{
    int least[ABS_CNT], most[ABS_CNT];
    std::deque<input_event> waiting, missed;
};
enum { LIBEVDEV_READ_FLAG_SYNC = 1, LIBEVDEV_READ_FLAG_NORMAL = 2, LIBEVDEV_READ_STATUS_SUCCESS = 0, LIBEVDEV_READ_STATUS_SYNC = 1 };
static int libevdev_next_event(libevdev *device, uint flag, input_event *event)
{
    const bool lost = flag == LIBEVDEV_READ_FLAG_SYNC;
    if (!lost && !device->missed.empty()) {
        *event = {.type = EV_SYN, .code = SYN_DROPPED};
        return LIBEVDEV_READ_STATUS_SYNC;
    }
    auto &from = lost ? device->missed : device->waiting;
    if (from.empty()) {
        return -EAGAIN;
    }
    *event = from.front();
    from.pop_front();
    return lost ? LIBEVDEV_READ_STATUS_SYNC : LIBEVDEV_READ_STATUS_SUCCESS;
}
static void libevdev_free(libevdev *) { }
static void libevdev_set_clock_id(libevdev *, int) { }
static const char *libevdev_get_name(const libevdev *) { return ""; }
static const char *libevdev_event_type_get_name(uint) { return ""; }
static const char *libevdev_event_code_get_name(uint, uint) { return ""; }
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
struct Object
{
    static void connect(auto &&...) { }
};
struct QSocketNotifier
{
    enum { Read };
    QSocketNotifier(int, int) { }
    void activated() { }
};
struct FileDescriptor
{
    bool isValid() const { return true; }
    int get() const { return 0; }
};
struct Category
{
    bool isDebugEnabled() const { return false; }
};
}
static World::Category KWIN_GAMECONTROLLER() { return {}; }
static long stuck; // what was down when nobody could let go of it any more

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
    void simulateUserActivity() { }
    void addInputDevice(InputDevice *) { }
    void removeInputDevice(InputDevice *)
    {
        stuck += held(*down);
        down->clear();
    }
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
using World::QTimer, World::connect, World::QSocketNotifier, World::FileDescriptor;
#include "gamepad-old.inc"
}
namespace New
{
using namespace KWin;
using World::QTimer, World::connect, World::QSocketNotifier, World::FileDescriptor;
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

static input_event happens(int type, int code, int value)
{
    input_event event{};
    event.type = type, event.code = code, event.value = value;
    return event;
}

// What only one of the two can do right, without the repairs
template<typename Device>
static std::array<long, 3> alone()
{
    libevdev device{};
    device.most[ABS_HAT0X] = 1, device.least[ABS_HAT0X] = -1;
    Down now;
    down = &now;
    std::array<long, 3> wrong;
    const auto send = [](Device &to, int type, int code, int value) {
        input_event event = happens(type, code, value);
        to.emulateInputDevice(event);
    };
    // The keyboard gets another layout while a button is held.
    Device first(&device), second(&device);
    const auto escape = [] {
        const auto code = KWin::input()->keyboard()->keycodeFromKeysym(XKB_KEY_Escape);
        return code ? code->keyCode : 0;
    };
    for (seed = 0; !escape(); ++seed) { }
    const uint32_t before = escape();
    send(first, EV_KEY, BTN_EAST, 1);
    for (++seed; !escape() || escape() == before; ++seed) { }
    send(first, EV_KEY, BTN_EAST, 0);
    wrong[0] = held(now);
    now.clear();
    // From left to right
    send(first, EV_ABS, ABS_HAT0X, -1);
    send(first, EV_ABS, ABS_HAT0X, 1);
    wrong[1] = held(now) - 1;
    send(first, EV_ABS, ABS_HAT0X, 0);
    // Two controllers
    send(first, EV_ABS, ABS_HAT0X, -1);
    send(second, EV_ABS, ABS_HAT0X, -1);
    send(second, EV_ABS, ABS_HAT0X, 0);
    wrong[2] = 1 - held(now);
    send(first, EV_ABS, ABS_HAT0X, 0);
    down = nullptr;
    return wrong;
}

int main()
{
    constexpr int rounds = 60000, length = 200;
    static const int keys[] = {BTN_SOUTH, BTN_EAST, BTN_NORTH, BTN_WEST, BTN_TL, BTN_TR, BTN_START, BTN_SELECT, BTN_TL2, BTN_C, BTN_MODE, KEY_A, BTN_LEFT};
    static const int axes[] = {ABS_X, ABS_Y, ABS_RX, ABS_RY, ABS_Z, ABS_RZ, ABS_HAT0X, ABS_HAT0Y, ABS_HAT2X, ABS_HAT2Y, ABS_HAT1X, ABS_GAS, ABS_MISC};
    long sent[8] = {}, shown = 0, moving = 0, lost = 0, games = 0, stuckBefore = 0, stuckNow = 0;
    again = [] { return false; };
    firstKey = 1000; // where the codes of the cross and of control, alt and meta aren't
    onlyChanges = counted = true;
    for (int round = 0; round < rounds; ++round) {
        libevdev device{};
        const bool sane = roll(4);
        for (int i = 0; i < ABS_CNT; ++i) {
            const bool hat = i == ABS_HAT0X || i == ABS_HAT0Y;
            device.least[i] = hat ? -1 : sane ? (i == ABS_Z || i == ABS_RZ ? 0 : -32768) : number();
            device.most[i] = hat ? 1 : sane ? (i == ABS_Z || i == ABS_RZ ? 255 : 32767) : number();
        }
        seed = dice();
        Down downBefore, downNow;
        std::set<int> pressed, seen;
        std::map<int, int> crosses;
        {
            auto old = std::make_unique<Old::GameController>(QString(), World::FileDescriptor(), &device);
            auto ours = std::make_unique<New::GameController>(QString(), World::FileDescriptor(), &device);
            bool playing = false;
            for (int i = 0; i < length; ++i) {
                const bool axis = roll(3), steps = roll(4) == 0, game = roll(playing ? 10 : 60) == 0, missed = roll(20) == 0;
                input_event event{};
                event.input_event_sec = roll(100000);
                event.input_event_usec = roll(1000000);
                event.type = roll(30) == 0 ? roll(6) : axis ? EV_ABS : EV_KEY;
                event.code = roll(30) == 0 ? roll(0x300) : axis ? axes[roll(std::size(axes))] : keys[roll(std::size(keys))];
                const bool hat = event.type == EV_ABS && (event.code == ABS_HAT0X || event.code == ABS_HAT0Y), known = axis && event.code < ABS_CNT;
                event.value = known && !hat ? between(device.least[event.code], device.most[event.code]) : roll(20) == 0 ? number() : roll(3);
                // Linux only says what is new, apart from keys that repeat. Here, that's the one for the keyboard on the screen.
                bool crossing = false;
                if (event.type == EV_KEY) {
                    event.value = event.code == BTN_NORTH && roll(5) == 0 ? 2 : pressed.contains(event.code) ? 0 : 1;
                    event.value ? void(pressed.insert(event.code)) : void(pressed.erase(event.code));
                    if (!game && !playing && event.value) {
                        seen.insert(event.code);
                    }
                } else if (hat) {
                    int &last = crosses[event.code];
                    if (const int next = roll(20) ? (last + 2 + roll(2)) % 3 - 1 : 2 + roll(9); next < 2) {
                        crossing = last * next == -1;
                        event.value = last = next;
                    } else {
                        event.value = next;
                    }
                }
                const bool unseen = !game && event.type == EV_KEY && !event.value && !seen.erase(event.code), open = roll(2);
                if (game) {
                    seen.clear();
                }
                const auto happen = [&](auto &side, Down &now, bool original) {
                    notes.clear();
                    down = &now;
                    KWin::method.active = open;
                    if (game) {
                        playing ? side->decreaseUsageCount() : side->increaseUsageCount();
                        notes.clear(); // the original says nothing when it lets go of everything
                    } else {
                        auto &queue = missed ? device.missed : device.waiting;
                        if (original && crossing) {
                            queue.push_back(event);
                            queue.back().value = 0;
                        }
                        if (!original || !unseen) {
                            queue.push_back(event);
                        }
                        side->handleEvdevEvent();
                    }
                    if (auto *input = side->m_inputdevice.get()) {
                        if (steps) {
                            input->handleAnalogStickInput();
                        }
                        notes.insert(notes.end(), {double(input->m_timer.active), double(input->m_timer.starts)});
                    }
                    notes.insert(notes.end(), {double(KWin::method.active), double(side->usageCount()), double(held(now))});
                    return notes;
                };
                stuck = 0;
                const auto a = happen(old, downBefore, true);
                stuckBefore += std::exchange(stuck, 0);
                const auto b = happen(ours, downNow, false);
                stuckNow += stuck;
                playing ^= game;
                games += game;
                lost += missed && !game;
                const int first = a.size() > 5 ? int(a[0]) : 0;
                sent[first < 8 ? first : 0]++;
                shown += first == 20 || first == 21;
                moving += old->m_inputdevice && old->m_inputdevice->m_timer.active;
                if (a.size() != b.size() || memcmp(a.data(), b.data(), a.size() * sizeof(double))) {
                    if (++differences <= 5) {
                        printf("differs: round %d, step %d, type %d, code %#x, value %d, game %d, missed %d:", round, i, event.type, event.code, event.value, game, missed);
                        for (size_t j = 0; j < std::max(a.size(), b.size()); ++j) {
                            printf(" %.17g|%.17g", j < a.size() ? a[j] : -99, j < b.size() ? b[j] : -99);
                        }
                        printf("\n");
                    }
                    break;
                }
            }
            // It's unplugged.
            stuck = 0, down = &downBefore;
            old.reset();
            stuckBefore += std::exchange(stuck, 0), down = &downNow;
            ours.reset();
            stuckNow += stuck, down = nullptr;
        }
    }
    onlyChanges = counted = false;
    const auto theirs = alone<Old::EmulatedInputDevice>(), our = alone<New::EmulatedInputDevice>();
    printf("held for good: when a game starts or it's unplugged %ld, ours %ld; with another layout %ld, ours %ld; from left to right %ld, ours %ld; let go by another controller %ld, ours %ld\n",
           stuckBefore, stuckNow, theirs[0], our[0], theirs[1], our[1], theirs[2], our[2]);
    // The original has to fail here. Otherwise, nothing was checked.
    differences += stuckNow != 0 || our != std::array<long, 3>{} || !stuckBefore || std::ranges::contains(theirs, 0);

    libevdev device{};
    std::ranges::fill(device.least, -32768);
    std::ranges::fill(device.most, 32767);
    Old::EmulatedInputDevice old(&device);
    New::EmulatedInputDevice ours(&device);
    printTimesHeader();
    for (const auto &[name, type, code, value] : {std::tuple("a button", EV_KEY, BTN_TL, 1), std::tuple("a stick", EV_ABS, ABS_X, 20000)}) {
        input_event event = happens(type, code, value);
        const auto time = [&](auto &side) {
            return nanoseconds([&] {
                notes.clear();
                event.value ^= value; // there and back
                side.emulateInputDevice(event);
                keep(notes);
            });
        };
        printTimes(name, time(old), time(ours));
    }
    input_event stick = happens(EV_ABS, ABS_X, 20000);
    old.emulateInputDevice(stick);
    ours.emulateInputDevice(stick);
    const auto step = [&](auto &side) { return nanoseconds([&] { notes.clear(); side.handleAnalogStickInput(); keep(notes); }); };
    printTimes("one step of the pointer", step(old), step(ours));
    printf("%d controllers, %d events each: first a key %ld, button %ld, motion %ld, keyboard on the screen %ld, moving after %ld, lost %ld, games %ld: %d differ\n", rounds, length, sent[1], sent[2], sent[7], shown, moving, lost, games, differences);
    return differences != 0 || !sent[1] || !sent[2] || !sent[7] || !shown || !moving || !lost || !games;
}
