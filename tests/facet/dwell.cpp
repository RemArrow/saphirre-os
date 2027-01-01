// Compares how KWin's original clicks for somebody who only moves the pointer, and what lights up its dark screens, with
// how ours do. Both classes take part as a whole, except for the picture around the pointer. The rest of KWin, the clock and the
// message bus are made up and write down what they are told.
#include "opengl.h"
#include "things.h"

#include "facet/dwell.h"
#include "utils/keys.h"

#include <linux/input-event-codes.h>
#include <xkbcommon/xkbcommon-keysyms.h>

#include <memory>
#include <optional>

namespace KWin
{

struct KSharedConfig
{
    using Ptr = KSharedConfig *;
    bool doubleTap = true;
    KSharedConfig &group(const QString &) { return *this; }
    template<typename T> T readEntry(const char *, T) const { return doubleTap; }
};
class DpmsInputEventFilter;
struct World
{
    qint64 now = 1000;
    int interval = 400;
    KSharedConfig config;
    // Of the dwell clicker
    int usual = 10, threshold = 5;
    bool isLocked = false;
    // Of the screens: whether they are locked, and on the way to sleep, where they stay dark
    bool screenLocked = false, sleeping = false;
    std::function<void()> putOut; // destroys the filter, as the real one is when the screens light up
};
static World *world = nullptr;

struct QElapsedTimer
{
    qint64 since = -1;
    bool isValid() const { return since >= 0; }
    void start() { since = world->now; }
    qint64 restart() { return world->now - std::exchange(since, world->now); }
    void invalidate() { since = -1; }
    qint64 elapsed() const { return world->now - since; }
};
struct Application
{
    static int doubleClickInterval() { return world->interval; }
    static KSharedConfig *config() { return &world->config; }
};
static Application application;
static Application *kwinApp() { return &application; }
#undef qApp
#define qApp (&application)
static std::chrono::steady_clock::time_point madeUpNow() { return std::chrono::steady_clock::time_point(std::chrono::milliseconds(world->now)); }

enum class PointerButtonState { Released, Pressed };
enum class KeyboardKeyState { Released, Pressed, Repeated };
enum class SwitchState { Off, On };
struct Device
{
    bool isLid = false;
    bool isLidSwitch() const { return isLid; }
};
struct PointerMotionEvent
{
    QPointF position;
    bool warp;
};
struct KeyboardKeyEvent
{
    Qt::Key key;
    KeyboardKeyState state;
    uint32_t nativeVirtualKey;
    QString text;
};
// What the patched original lets through to a password: letters, and the keys that help to type them
static bool belongsToPassword(const KeyboardKeyEvent *event)
{
    const uint32_t key = event->nativeVirtualKey;
    const bool isLetter = !event->text.isEmpty() && event->text != u" " && event->text[0].category() != QChar::Other_Control;
    return isLetter || (key >= XKB_KEY_Shift_L && key <= XKB_KEY_Hyper_R) || (key >= XKB_KEY_dead_grave && key < 0xfe94)
        || (key >= XKB_KEY_ISO_Lock && key <= XKB_KEY_ISO_Level5_Lock) || (key >= XKB_KEY_Multi_key && key < 0xff40)
        || key == XKB_KEY_Mode_switch || key == XKB_KEY_Num_Lock;
}
struct PointerButtonEvent
{
    PointerButtonState state;
    quint32 nativeButton;
};
struct Finger
{
    qint32 id;
};
struct Pressed
{
    bool pressed;
    quint32 button = 0;
};
struct TabletToolTipEvent
{
    enum Type { Press, Release } type;
};
struct SwitchEvent
{
    SwitchState state;
    Device *device;
};
struct Nothing { };
using PointerAxisEvent = Nothing;
using TouchDownEvent = Finger;
using TouchMotionEvent = Finger;
using TouchUpEvent = Finger;
using TabletToolProximityEvent = Nothing;
using TabletToolAxisEvent = Nothing;
using TabletToolButtonEvent = Pressed;
using TabletPadButtonEvent = Pressed;
using TabletPadStripEvent = Nothing;
using TabletPadRingEvent = Nothing;
using TabletPadDialEvent = Nothing;

enum class InputFilterOrder { Dpms };
struct InputEventFilter
{
    explicit InputEventFilter(InputFilterOrder) { }
};
struct InputEventSpy { };
struct ProximitySensor : Thing
{
    std::optional<bool> value;
    std::optional<bool> reading() const { return value; }
    void setEnabled(bool enabled) { told("sensor", enabled); }
    void readingReceived() { tell(&ProximitySensor::readingReceived); }
};
struct Workspace
{
    enum class DpmsState { Off, On };
    void requestDpmsState(DpmsState) { told("light"), world->putOut(); }
    DpmsState dpmsState() const { return world->sleeping ? DpmsState::Off : DpmsState::On; }
};
static Workspace *workspace()
{
    static Workspace all;
    return &all;
}

struct WaylandServer
{
    bool isScreenLocked() const { return world->screenLocked; }
};
static WaylandServer *waylandServer()
{
    static WaylandServer server;
    return &server;
}

struct DwellClickerInputDevice
{
    void pointerButtonChanged(quint32 button, PointerButtonState state, std::chrono::milliseconds time, DwellClickerInputDevice *) { told("button", button, int(state), time.count()); }
    void pointerFrame(DwellClickerInputDevice *) { told("frame"); }
    void keyChanged(quint32 key, KeyboardKeyState state, std::chrono::milliseconds time, DwellClickerInputDevice *) { told("key", key, int(state), time.count()); }
};
struct Input
{
    Input *touch() { return this; }
    void cancel() { told("cancel touch"); }
    // Which release to keep to itself: the original keeps every one.
    Input *pointer() { return this; }
    void onlyWoke(quint32) { }
    Input *tablet() { return this; }
    void tipOnlyWoke() { }
    void toolButtonOnlyWoke(quint32) { }
    void padButtonOnlyWoke(quint32) { }
    void addInputDevice(DwellClickerInputDevice *) { }
    void removeInputDevice(DwellClickerInputDevice *) { }
    void installInputEventSpy(InputEventSpy *) { }
    void uninstallInputEventSpy(InputEventSpy *) { }
};
static Input *input()
{
    static Input all;
    return &all;
}

struct DwellClickerItem : Thing
{
    bool runs = false;
    explicit DwellClickerItem(int) { }
    void clicked() { tell(&DwellClickerItem::clicked); }
    void reconfigure() { told("item settings"); }
    bool isRunning() const { return runs; }
    void start() { told("rest"), runs = true; }
    void stop() { told("no rest"), runs = false; }
};
struct DwellClickerConfig
{
    static void instance(int) { }
    static DwellClickerConfig *self()
    {
        static DwellClickerConfig config;
        return &config;
    }
    void read() { }
    static int defaultButton() { return world->usual; }
    static int motionThreshold() { return world->threshold; }
    static bool buttonLocked() { return world->isLocked; }
};
struct Effect : Thing
{
    enum ReconfigureFlags { ReconfigureAll };
};
struct EffectsHandler
{
    EffectsHandler *scene() { return this; }
    int cursorItem() const { return 0; }
    int config() const { return 0; }
};
static EffectsHandler *effects = nullptr;
struct QDBusMessage
{
    static QDBusMessage createSignal(QLatin1String, QLatin1String, QLatin1String name) { return told("signal", name.toString().toStdString()), QDBusMessage(); }
    void setArguments(const QVariantList &arguments) { told("choice", arguments[1].toMap()[QStringLiteral("button")].toInt()); }
};
struct QDBusConnection
{
    enum { ExportAllProperties };
    static QDBusConnection sessionBus() { return {}; }
    void registerObject(const QString &, Effect *, int) { }
    void registerService(const QString &) { }
    void unregisterObject(const QString &) { }
    void unregisterService(const QString &) { }
    void send(const QDBusMessage &) { }
};

namespace Original
{
#include "dwell-old.inc"
}
namespace Ours
{
#include "dwell-new.inc"
}

template<typename Clicker, typename Filter>
struct Side
{
    Card log;
    World all;
    std::unique_ptr<Clicker> clicker;
    std::unique_ptr<Filter> filter;
    bool isCovered = false;

    void use() { card = &log, world = &all; }
    Side()
    {
        use();
        all.putOut = [this] { filter.reset(); };
        clicker = std::make_unique<Clicker>();
    }
    ~Side() { use(), clicker.reset(), filter.reset(); }
    void goDark() // when it isn't yet
    {
        if (!filter) {
            filter = std::make_unique<Filter>();
        }
    }
    void show() { told("clicker", clicker->button(), clicker->isActive()), told("dark", bool(filter)); }
};

}

using namespace KWin;
using Before = Side<Original::DwellClickerEffect, Original::DpmsInputEventFilter>;
using After = Side<Ours::DwellClickerEffect, Ours::DpmsInputEventFilter>;

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 20000;
    listen();
    static const int choices[] = {0, 10, 10, 11, 12, 12, 13, 14, 1, -1, 15, INT_MAX, INT_MIN};
    static const KeyboardKeyEvent keys[] = {{Qt::Key_A, {}, 'a', "a"}, {Qt::Key_ssharp, {}, XKB_KEY_ssharp, QString(QChar(0xdf))},
        {Qt::Key_Escape, {}, XKB_KEY_Escape, "\x1b"}, {Qt::Key_Return, {}, XKB_KEY_Return, "\r"}, {Qt::Key_Space, {}, XKB_KEY_space, " "},
        {Qt::Key_Backspace, {}, XKB_KEY_BackSpace, "\b"}, {Qt::Key_PowerOff, {}, 0x1008ff2a, ""}, {Qt::Key_Left, {}, XKB_KEY_Left, ""},
        {Qt::Key_Shift, {}, XKB_KEY_Shift_L, ""}, {Qt::Key_AltGr, {}, XKB_KEY_ISO_Level3_Shift, ""}, {Qt::Key_Dead_Acute, {}, XKB_KEY_dead_acute, ""},
        {Qt::Key_Multi_key, {}, XKB_KEY_Multi_key, ""}, {Qt::Key_WakeUp, {}, 0x1008ff2b, ""}, {Qt::Key_VolumeUp, {}, 0x1008ff13, ""},
        {Qt::Key_MediaPlay, {}, 0x1008ff14, ""}, {Qt::Key(0), {}, 0, ""}, {Qt::Key(-1), {}, 0xffffffff, ""}};
    long clicks = 0, lights = 0, events = 0, drags = 0;
    for (int round = 0; round < rounds; ++round) {
        Before before;
        After after;
        QPointF at;
        const auto both = [&](auto &&work) {
            before.use(), work(before), before.show();
            after.use(), work(after), after.show();
        };
        for (int step = 10 + roll(80); step > 0; --step) {
            const unsigned which = dice();
            const qint64 wait = roll(4) ? roll(300) : roll(3) == 0 ? before.all.interval : roll(2000);
            const int number = roll(3) ? roll(3) : int(dice());
            ++events;
            both([&](auto &side) { side.all.now += wait; });
            switch (roll(9)) {
            case 0:
            case 1:
            case 2:
                at = roll(30) == 0 ? QPointF(roll(2) ? NAN : INFINITY, 0) : roll(2) ? at + QPointF(roll(5) - 2, roll(5) - 2) : QPointF(roll(-50.0, 50.0), roll(-50.0, 50.0));
                both([&](auto &side) {
                    PointerMotionEvent event{at, false};
                    side.clicker->pointerMotion(&event);
                });
                break;
            case 3:
                both([&](auto &side) {
                    if (side.clicker->m_item->runs) {
                        side.clicker->m_item->clicked();
                    }
                });
                break;
            case 4:
                both([&, choice = choices[roll(std::size(choices))], other = choices[roll(std::size(choices))], threshold = roll(9) - 1](auto &side) {
                    if (which & 1) {
                        side.clicker->setButton(choice);
                    } else if (which % 5 == 0) {
                        side.all.usual = other, side.all.threshold = threshold, side.all.isLocked = which & 2, side.all.interval = which & 4 ? 400 : which & 8 ? 0 : 250, side.all.config.doubleTap = which & 0x70;
                        side.clicker->reconfigure(Effect::ReconfigureAll);
                    }
                });
                break;
            case 5:
            case 6:
            case 7:
                both([&](auto &side) {
                    side.goDark();
                    TouchDownEvent finger{number};
                    // Mostly the finger that came down leaves again.
                    if (which & 1) {
                        told("took", side.filter->touchDown(&finger));
                        side.all.now += wait / 4;
                    }
                    if (which & 6) {
                        told("took", side.filter->touchUp(&finger));
                    }
                });
                break;
            case 8:
                both([&](auto &side) {
                    side.goDark();
                    Nothing nothing;
                    Pressed pressed{bool(which & 0x100)};
                    Device device{bool(which & 0x200)};
                    TouchMotionEvent finger{number};
                    PointerMotionEvent motion{at, bool(which & 0x100)};
                    KeyboardKeyEvent key = keys[(which >> 12) % std::size(keys)];
                    key.state = KeyboardKeyState((which >> 24) % 3);
                    PointerButtonEvent button{PointerButtonState((which >> 8) & 1), 0x110};
                    TabletToolTipEvent tip{which & 0x100 ? TabletToolTipEvent::Press : TabletToolTipEvent::Release};
                    SwitchEvent lid{which & 0x100 ? SwitchState::On : SwitchState::Off, &device};
                    auto &filter = *side.filter;
                    side.all.screenLocked = which & 0x400, side.all.sleeping = which & 0x800;
                    switch (which % 24) {
                    case 0:
                        told("took", filter.pointerMotion(&motion));
                        break;
                    case 1:
                        told("took", filter.pointerButton(&button));
                        break;
                    case 2:
                        told("took", filter.pointerAxis(&nothing));
                        break;
                    case 3:
                        told("took", filter.touchMotion(&finger));
                        break;
                    case 4:
                        told("took", filter.tabletToolTipEvent(&tip));
                        break;
                    case 5:
                        told("took", filter.tabletToolButtonEvent(&pressed));
                        break;
                    case 6:
                        told("took", filter.tabletPadButtonEvent(&pressed));
                        break;
                    case 7:
                        told("took", filter.switchEvent(&lid));
                        break;
                    default:
                        if (which % 24 < 14 && filter.m_sensor) {
                            filter.m_sensor->value = which & 0x100 ? std::optional(bool(which & 0x200)) : std::nullopt;
                            filter.m_sensor->readingReceived();
                        } else {
                            told("took", filter.keyboardKey(&key));
                        }
                    }
                });
            }
        }
        compareLogs("dwell", before.log, after.log);
        for (const std::string &line : before.log.log) {
            clicks += line.starts_with("frame"), lights += line.starts_with("light"), drags += line.starts_with("key");
        }
    }
    printf("%d rounds, %ld events, %ld buttons pressed or let go of, %ld keys to end a drag, screens lit up %ld times\n%d differ\n", rounds, events, clicks, drags, lights, differences);

    printTimesHeader();
    Before before;
    After after;
    before.log.writes = after.log.writes = false;
    const auto move = [](auto &side) {
        side.use();
        for (int i = 0; i < 100; ++i) {
            PointerMotionEvent event{QPointF(i * 3 % 50, i), false};
            side.clicker->pointerMotion(&event);
        }
    };
    const auto tap = [](auto &side) {
        side.use(), side.goDark();
        for (int i = 0; i < 100; ++i) {
            TouchDownEvent finger{i};
            side.all.now += 1000;
            side.filter->touchDown(&finger), side.filter->touchUp(&finger);
        }
    };
    printTimes("100 moves", nanoseconds([&] { move(before); }), nanoseconds([&] { move(after); }));
    printTimes("100 taps", nanoseconds([&] { tap(before); }), nanoseconds([&] { tap(after); }));
    return differences != 0;
}
