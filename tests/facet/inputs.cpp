// What a new input device gets connected to, which filters there are and in which order they come, what counts as somebody
// using the computer, which kinds of devices there are, and what the last filter hands to the program under the pointer,
// with KWin's original code and with ours. All of it is cut out of input.cpp. See tests/facet/compare.sh.
#include <QtCore>
#include <QtGui>

#include "compare.h"

#define KWIN_BUILD_SCREENLOCKER 1
#define KWIN_BUILD_TABBOX 1
#define KWIN_BUILD_GLOBALSHORTCUTS 1

using std::chrono::microseconds;

// What happens, in order.
static std::string theLog;
static void note(const char *what, auto... values)
{
    theLog += what;
    ((theLog += ' ', theLog += std::to_string(values)), ...);
    theLog += '\n';
}
#define DOES(name) void name() { note(#name); }

struct InputDevice
{
    bool keyboard = false, pointer = false, touch = false, tabletMode = false, lid = false;
    virtual bool isKeyboard() const { return keyboard; }
    virtual bool isPointer() const { return pointer; }
    virtual bool isTouch() const { return touch; }
    virtual bool isTabletModeSwitch() const { return tabletMode; }
    virtual bool isLidSwitch() const { return lid; }
    void setLeds(int leds) { note("lamps", leds); }
#define X DOES
    X(keyChanged) X(pointerMotionAbsolute) X(pointerMotion) X(pointerButtonChanged) X(pointerAxisChanged) X(pointerFrame) X(pinchGestureBegin) X(pinchGestureUpdate)
    X(pinchGestureEnd) X(pinchGestureCancelled) X(swipeGestureBegin) X(swipeGestureUpdate) X(swipeGestureEnd) X(swipeGestureCancelled) X(holdGestureBegin) X(holdGestureEnd)
    X(holdGestureCancelled) X(touchDown) X(touchUp) X(touchMotion) X(touchCanceled) X(touchFrame) X(switchToggle) X(tabletToolAxisEvent) X(tabletToolProximityEvent)
    X(tabletToolTipEvent) X(tabletToolAxisEventRelative) X(tabletToolButtonEvent) X(tabletPadButtonEvent) X(tabletPadRingEvent) X(tabletPadStripEvent) X(tabletPadDialEvent)
};
struct InputDeviceTabletTool
{
};
#include "inputs-events.inc"

struct KeyboardInputRedirection
{
    DOES(processKey)
    DOES(update)
};
struct PointerInputRedirection
{
    X(processMotionAbsolute) X(processMotion) X(processButton) X(processAxis) X(processFrame) X(processPinchGestureBegin) X(processPinchGestureUpdate) X(processPinchGestureEnd)
    X(processPinchGestureCancelled) X(processSwipeGestureBegin) X(processSwipeGestureUpdate) X(processSwipeGestureEnd) X(processSwipeGestureCancelled)
    X(processHoldGestureBegin) X(processHoldGestureEnd) X(processHoldGestureCancelled)
};
struct TouchInputRedirection
{
    X(processDown) X(processUp) X(processMotion) X(cancel) X(frame)
};
struct TabletInputRedirection
{
    X(tabletToolAxisEvent) X(tabletToolProximityEvent) X(tabletToolTipEvent) X(tabletToolAxisEventRelative) X(tabletToolButtonEvent) X(tabletPadButtonEvent)
    X(tabletPadRingEvent) X(tabletPadStripEvent) X(tabletPadDialEvent)
};
#undef X

#define EVENTS(X)                                                                                                                                             \
    X(pointerButton, PointerButtonEvent) X(pointerAxis, PointerAxisEvent) X(keyboardKey, KeyboardKeyEvent) X(touchDown, TouchDownEvent)                       \
    X(touchMotion, TouchMotionEvent) X(touchUp, TouchUpEvent) X(pinchGestureBegin, PointerPinchGestureBeginEvent)                                             \
    X(pinchGestureUpdate, PointerPinchGestureUpdateEvent) X(pinchGestureEnd, PointerPinchGestureEndEvent)                                                     \
    X(pinchGestureCancelled, PointerPinchGestureCancelEvent) X(swipeGestureBegin, PointerSwipeGestureBeginEvent)                                              \
    X(swipeGestureUpdate, PointerSwipeGestureUpdateEvent) X(swipeGestureEnd, PointerSwipeGestureEndEvent)                                                     \
    X(swipeGestureCancelled, PointerSwipeGestureCancelEvent) X(holdGestureBegin, PointerHoldGestureBeginEvent) X(holdGestureEnd, PointerHoldGestureEndEvent)  \
    X(holdGestureCancelled, PointerHoldGestureCancelEvent) X(pointerMotion, PointerMotionEvent)
#define MORE_EVENTS(X)                                                                                                                                        \
    X(tabletToolProximityEvent, TabletToolProximityEvent) X(tabletToolAxisEvent, TabletToolAxisEvent) X(tabletToolTipEvent, TabletToolTipEvent)               \
    X(tabletToolButtonEvent, TabletToolButtonEvent) X(tabletPadButtonEvent, TabletPadButtonEvent) X(tabletPadStripEvent, TabletPadStripEvent)                 \
    X(tabletPadRingEvent, TabletPadRingEvent) X(tabletPadDialEvent, TabletPadDialEvent) X(switchEvent, SwitchEvent)

struct InputEventSpy
{
    virtual ~InputEventSpy() = default;
#define X(name, Event) virtual void name(Event *) { note("nobody cares about " #name); }
    EVENTS(X) MORE_EVENTS(X)
#undef X
};
namespace InputFilterOrder
{
enum Order { Forward };
}
struct InputEventFilter
{
    explicit InputEventFilter(int = 0) {}
    virtual ~InputEventFilter() = default;
#define X(name, Event) virtual bool name(Event *) { note("nobody takes " #name); return false; }
    EVENTS(X) MORE_EVENTS(X)
#undef X
    virtual bool pointerFrame() { return false; }
    virtual bool touchCancel() { return false; }
    virtual bool touchFrame() { return false; }
};
#define X(name) struct name : InputEventFilter {};
X(VirtualTerminalFilter) X(LockScreenFilter) X(ScreenEdgeInputFilter) X(DragAndDropInputFilter) X(WindowSelectorFilter) X(TabBoxInputFilter) X(GlobalShortcutFilter) X(EffectsFilter)
X(MoveResizeFilter) X(PopupInputFilter) X(DecorationEventFilter) X(WindowActionInputFilter) X(InternalWindowEventFilter) X(InputMethodEventFilter)
#undef X
struct HideCursorSpy : InputEventSpy
{
};

struct SeatInterface
{
    void setTimestamp(microseconds time) { note("then", time.count()); }
    void notifyPointerWarp(const QPointF &at) { note("warp", at.x(), at.y()); }
    void notifyPointerMotion(const QPointF &at) { note("motion", at.x(), at.y()); }
    void relativePointerMotion(const QPointF &by, const QPointF &raw, microseconds time) { note("moved by", by.x(), by.y(), raw.x(), raw.y(), time.count()); }
    void notifyPointerButton(quint32 button, PointerButtonState state) { note("button", button, int(state)); }
    void notifyPointerFrame() { note("frame"); }
    void notifyPointerAxis(Qt::Orientation orientation, qreal delta, qint32 v120, PointerAxisSource source, bool inverted)
    {
        note("axis", int(orientation), delta, v120, int(source), int(inverted));
    }
    void notifyKeyboardKey(quint32 code, KeyboardKeyState state, uint32_t serial) { note("key", code, int(state), serial); }
    void notifyTouchMotion(qint32 id, const QPointF &at) { note("finger", id, at.x(), at.y()); }
    void notifyTouchUp(qint32 id) { note("finger up", id); }
    void notifyTouchCancel() { note("no fingers"); }
    void notifyTouchFrame() { note("fingers"); }
    void startPointerPinchGesture(quint32 fingers) { note("pinch", fingers); }
    void updatePointerPinchGesture(const QPointF &delta, qreal scale, qreal angle) { note("pinched", delta.x(), delta.y(), scale, angle); }
    void startPointerSwipeGesture(quint32 fingers) { note("swipe", fingers); }
    void updatePointerSwipeGesture(const QPointF &delta) { note("swiped", delta.x(), delta.y()); }
    void startPointerHoldGesture(quint32 fingers) { note("hold", fingers); }
    DOES(endPointerPinchGesture)
    DOES(cancelPointerPinchGesture)
    DOES(endPointerSwipeGesture)
    DOES(cancelPointerSwipeGesture)
    DOES(endPointerHoldGesture)
    DOES(cancelPointerHoldGesture)
};

struct Session
{
    enum class Capability { SwitchTerminal = 1 };
};
// Everything else that somebody asks.
struct Desk
{
    SeatInterface theSeat;
    KeyboardInputRedirection keys;
    bool terminals = false, shortcuts = false;
    SeatInterface *seat() { return &theSeat; }
    KeyboardInputRedirection *keyboard() { return &keys; }
    Desk *session() { return this; }
    friend int operator&(const Desk &desk, Session::Capability) { return desk.terminals; }
    const Desk &capabilities() const { return *this; }
    bool supportsGlobalShortcuts() const { return shortcuts; }
    DOES(simulateUserActivity)
};
static Desk theDesk;
static Desk *input() { return &theDesk; }
static Desk *waylandServer() { return &theDesk; }
static Desk *kwinApp() { return &theDesk; }

static QByteArray nameOf(const auto &object) { return QByteArray(typeid(object).name()).replace("N6Before", "").replace("N5After", "").replace("E", ""); }

struct Common
{
    KeyboardInputRedirection keyboard, *m_keyboard = &keyboard;
    PointerInputRedirection pointer, *m_pointer = &pointer;
    TouchInputRedirection touch, *m_touch = &touch;
    TabletInputRedirection tablet, *m_tablet = &tablet;
    QList<InputDevice *> m_inputDevices;
    int m_leds = 3;
    bool m_hasKeyboard = false, m_hasPointer = false, m_hasTouch = false, m_hasTabletModeSwitch = false;
    std::unique_ptr<WindowSelectorFilter> m_windowSelector;
    std::unique_ptr<InputEventFilter> m_virtualTerminalFilter, m_dragAndDropFilter, m_lockscreenFilter, m_screenEdgeFilter, m_tabboxFilter, m_globalShortcutFilter, m_effectsFilter,
        m_interactiveMoveResizeFilter, m_popupFilter, m_decorationFilter, m_windowActionFilter, m_internalWindowFilter, m_inputKeyboardFilter, m_forwardFilter;
    std::unique_ptr<InputEventSpy> m_hideCursorSpy, m_userActivitySpy;

    void installInputEventFilter(InputEventFilter *filter) { note(nameOf(*filter).constData()); }
    void installInputEventSpy(InputEventSpy *spy) { note(nameOf(*spy).constData()); }
    void processSpies(auto, SwitchEvent *event) { note("spies", int(event->state), event->timestamp.count(), int(event->device != nullptr)); }
    void processFilters(auto, SwitchEvent *event) { note("filters", int(event->state), event->timestamp.count(), int(event->device != nullptr)); }
    void hasKeyboardChanged(bool has) { note("keyboard", int(has), int(m_hasKeyboard)); }
    void hasPointerChanged(bool has) { note("pointer", int(has), int(m_hasPointer)); }
    void hasTouchChanged(bool has) { note("touch", int(has), int(m_hasTouch)); }
    void hasTabletModeSwitchChanged(bool has) { note("tablet mode", int(has), int(m_hasTabletModeSwitch)); }
    void deviceAdded(InputDevice *device) { note("added", int(m_inputDevices.contains(device))); }

    // Signals and slots write down their names, so calling both shows what is connected with what.
    static void connect(auto *sender, auto signal, auto *receiver, auto slot)
    {
        note("connected");
        (sender->*signal)();
        if constexpr (std::is_member_function_pointer_v<decltype(slot)>) {
            (receiver->*slot)();
        } else {
            slot(SwitchState::On, microseconds(5), sender);
        }
    }
};
#define SIDE(side)                                   \
    namespace side                                   \
    {                                                \
    struct InputRedirection : Common                 \
    {                                                \
        void setupInputFilters();                    \
        void addInputDevice(InputDevice *device);    \
        void updateAvailableInputDevices();          \
    };                                               \
    }
SIDE(Before)
SIDE(After)
namespace Before
{
#include "inputs-old.inc"
}
namespace After
{
#include "inputs-new.inc"
}

static long compared = 0;
// Does the same with both, and compares what happened.
static void both(const char *what, const auto &happens, auto &before, auto &after)
{
    theLog.clear();
    happens(before);
    const std::string original = std::exchange(theLog, {});
    happens(after);
    ++compared;
    if (original != theLog && ++differences <= 8) {
        printf("differs: %s\nthe original:\n%s\nours:\n%s\n", what, original.c_str(), theLog.c_str());
    }
}

static QPointF anywhere() { return roll(4) ? QPointF(roll(-2000, 2000), roll(-2000, 2000)) : QPointF(); }
static microseconds sometime() { return microseconds(roll(1000000000)); }
// Fills whatever the event has.
static void fill(auto &event, InputDevice *device)
{
    if constexpr (requires { event.device; }) event.device = device;
    if constexpr (requires { event.timestamp; }) event.timestamp = sometime();
    if constexpr (requires { event.time; }) event.time = sometime();
    if constexpr (requires { event.position.x(); }) event.position = anywhere();
    if constexpr (requires { event.pos.x(); }) event.pos = anywhere();
    if constexpr (requires { event.delta.x(); }) event.delta = anywhere();
    if constexpr (requires { event.delta * 1.0; } && !requires { event.delta.x(); }) event.delta = roll(-100, 100);
    if constexpr (requires { event.deltaUnaccelerated; }) event.deltaUnaccelerated = anywhere();
    if constexpr (requires { event.warp; }) event.warp = roll(2);
    if constexpr (requires { event.id; }) event.id = roll(20);
    if constexpr (requires { event.fingerCount; }) event.fingerCount = roll(6);
    if constexpr (requires { event.scale; }) event.scale = roll(0, 3);
    if constexpr (requires { event.angleDelta; }) event.angleDelta = roll(-90, 90);
    if constexpr (requires { event.state; }) event.state = decltype(event.state)(roll(2));
    if constexpr (requires { event.nativeButton; }) event.nativeButton = 272 + roll(9);
    if constexpr (requires { event.nativeScanCode; }) event.nativeScanCode = roll(250);
    if constexpr (requires { event.serial; }) event.serial = roll(100000);
    if constexpr (requires { event.deltaV120; }) event.deltaV120 = roll(480) - 240;
    if constexpr (requires { event.orientation; }) event.orientation = roll(2) ? Qt::Horizontal : Qt::Vertical;
    if constexpr (requires { event.source; }) event.source = decltype(event.source)(roll(4));
    if constexpr (requires { event.inverted; }) event.inverted = roll(2);
}

int main()
{
    // Every new device, and every way the filters can be put together.
    for (int i = 0; i < 4; ++i) {
        Before::InputRedirection before;
        After::InputRedirection after;
        theDesk.terminals = i & 1, theDesk.shortcuts = i & 2;
        both("the filters", [](auto &side) { side.setupInputFilters(); }, before, after);
        InputDevice device;
        device.keyboard = i & 1, device.pointer = i & 2;
        both("a new device", [&](auto &side) { side.addInputDevice(&device); }, before, after);
    }

    Before::UserActivitySpy spyBefore;
    After::UserActivitySpy spyAfter;
    Before::ForwardInputFilter lastBefore;
    After::ForwardInputFilter lastAfter;
    Before::InputRedirection before;
    After::InputRedirection after;
    InputDevice devices[6];
    long activity = 0, handed = 0;
    for (int round = 0; round < 20000; ++round) {
        InputDevice *any = &devices[roll(6)];
        any->lid = roll(2), any->keyboard = roll(6) == 0, any->pointer = roll(6) == 0, any->touch = roll(6) == 0, any->tabletMode = roll(6) == 0;
        if (!after.m_inputDevices.removeOne(any)) {
            after.m_inputDevices << any;
        }
        before.m_inputDevices = after.m_inputDevices;
        both("which kinds there are", [](auto &side) { side.updateAvailableInputDevices(); }, before, after);
#define WATCH(name, Event)                                                       \
    {                                                                            \
        Event event{};                                                           \
        fill(event, any);                                                        \
        both("watching " #name, [&](auto &spy) { spy.name(&event); }, spyBefore, spyAfter); \
        activity += !theLog.empty();                                             \
    }
        EVENTS(WATCH) MORE_EVENTS(WATCH)
        // The first touch needs a real window, and nothing has changed there.
#define HAND(name, Event)                                                        \
    if (qstrcmp(#name, "touchDown")) {                                           \
        Event event{};                                                           \
        fill(event, any);                                                        \
        both("handing on " #name, [&](auto &filter) { note("taken", int(filter.name(&event))); }, lastBefore, lastAfter); \
        handed += theLog.find('\n') != theLog.size() - 1;                        \
    }
        EVENTS(HAND)
        both("frames", [](auto &filter) { note("taken", int(filter.pointerFrame()), int(filter.touchFrame()), int(filter.touchCancel())); }, lastBefore, lastAfter);
    }
    printf("%ld comparisons, %ld events count as activity, %ld are handed on, %d differ\n\n", compared, activity, handed, differences);
    differences += activity < 20000L * 25 || handed < 20000L * 17;

    printTimesHeader();
    const auto time = [&](auto &side) { return nanoseconds([&] { side.updateAvailableInputDevices(); theLog.clear(); }); };
    const double old = time(before);
    printTimes("which kinds there are", old, time(after));
    PointerMotionEvent event{};
    event.position = event.delta = QPointF(3, 4);
    const auto move = [&](auto &filter) { return nanoseconds([&] { filter.pointerMotion(&event); theLog.clear(); }); };
    const double oldMove = move(lastBefore);
    printTimes("the pointer moves (with the log)", oldMove, move(lastAfter));
    return differences != 0;
}
