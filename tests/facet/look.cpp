// How the pointer looks in every situation there is, while something is dragged and while something scrolls on its own, and
// who hears of fingers on a touchpad, with KWin's original code and with ours. Both are cut out of pointer_input.cpp. See
// tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "facet/look.h"

using namespace KWin;

#include "look-events.inc"

// Who is told what, in this order.
static QStringList theLog;
static void tell(const char *who, const char *what, const auto &event)
{
    QString line = QStringLiteral("%1 %2 %3").arg(QLatin1StringView(who), QLatin1StringView(what)).arg(event.time.count());
    const auto add = [&line](double value) { line += QLatin1Char(' ') + QString::number(value, 'g', 17); };
    if constexpr (requires { event.fingerCount; }) {
        add(event.fingerCount);
    }
    if constexpr (requires { event.delta; }) {
        add(event.delta.x()), add(event.delta.y());
    }
    if constexpr (requires { event.scale; }) {
        add(event.scale), add(event.angleDelta);
    }
    theLog << line;
}
#define GESTURES(X)                                                                                                                                   \
    X(swipeGestureBegin, PointerSwipeGestureBeginEvent) X(swipeGestureUpdate, PointerSwipeGestureUpdateEvent) X(swipeGestureEnd, PointerSwipeGestureEndEvent) \
    X(swipeGestureCancelled, PointerSwipeGestureCancelEvent) X(pinchGestureBegin, PointerPinchGestureBeginEvent) X(pinchGestureUpdate, PointerPinchGestureUpdateEvent) \
    X(pinchGestureEnd, PointerPinchGestureEndEvent) X(pinchGestureCancelled, PointerPinchGestureCancelEvent) X(holdGestureBegin, PointerHoldGestureBeginEvent) \
    X(holdGestureEnd, PointerHoldGestureEndEvent) X(holdGestureCancelled, PointerHoldGestureCancelEvent)
struct InputEventSpy
{
#define X(name, Event) void name(Event *event) { tell("spy", #name, *event); }
    GESTURES(X)
#undef X
};
struct InputEventFilter
{
#define X(name, Event) void name(Event *event) { tell("filter", #name, *event); }
    GESTURES(X)
#undef X
};

enum class PointerButtonState : quint32 { Released = 0, Pressed = 1 };
enum class PointerAxis : quint32 { Vertical, Horizontal };
struct AbstractDataSource
{
    bool accepted;
    DnDAction action;
    bool isAccepted() const { return accepted; }
    DnDAction selectedDndAction() const { return action; }
};
struct PointerInterface
{
    bool focused;
    const void *focusedSurface() const { return focused ? this : nullptr; }
};
// The server, the workspace, the effects and all the input, all in one.
struct Around
{
    bool locked = false, dragging = false, selecting = false, intercepting = false, held = false;
    AbstractDataSource *source = nullptr;
    PointerInterface *mouse = nullptr;
    Around *seat() { return this; }
    bool isScreenLocked() const { return locked; }
    bool isDrag() const { return dragging; }
    bool isSelectingWindow() const { return selecting; }
    bool isMouseInterception() const { return intercepting; }
    const void *moveResizeWindow() const { return held ? this : nullptr; }
    AbstractDataSource *dragSource() const { return source; }
    PointerInterface *pointer() const { return mouse; }

    void setLastInputHandler(const void *) { theLog << QStringLiteral("last"); }
    void processSpies(auto method, auto *event)
    {
        InputEventSpy spy;
        (spy.*method)(event);
    }
    void processFilters(auto method, auto *event)
    {
        InputEventFilter filter;
        (filter.*method)(event);
    }
};
using SeatInterface = Around;
static Around around, *effects = &around, *theWorkspace = &around;
static Around *input() { return &around; }
static Around *waylandServer() { return &around; }
static Around *workspace() { return theWorkspace; }

struct InputDevice;
struct CursorSource
{
    int shape = -1;
    void setShape(Qt::CursorShape to) { shape = to; }
};
using ShapeCursorSource = CursorSource;

struct PointerFacts
{
    bool ready = true, framed = false, scrolls = false;
    QHash<uint32_t, PointerButtonState> m_buttons;
    bool inited() const { return ready; }
    void update() { theLog << QStringLiteral("update"); }
    const void *decoration() const { return framed ? this : nullptr; }
    bool isAutoScroll() const { return scrolls; }
};
#define CLASSES                                                                                                                  \
    struct PointerInputRedirection : PointerFacts                                                                                \
    {                                                                                                                            \
        void processSwipeGestureBegin(int fingerCount, std::chrono::microseconds time, InputDevice *device);                     \
        void processSwipeGestureUpdate(const QPointF &delta, std::chrono::microseconds time, InputDevice *device);               \
        void processSwipeGestureEnd(std::chrono::microseconds time, InputDevice *device);                                        \
        void processSwipeGestureCancelled(std::chrono::microseconds time, InputDevice *device);                                  \
        void processPinchGestureBegin(int fingerCount, std::chrono::microseconds time, InputDevice *device);                     \
        void processPinchGestureUpdate(qreal scale, qreal angleDelta, const QPointF &delta, std::chrono::microseconds time, InputDevice *device); \
        void processPinchGestureEnd(std::chrono::microseconds time, InputDevice *device);                                        \
        void processPinchGestureCancelled(std::chrono::microseconds time, InputDevice *device);                                  \
        void processHoldGestureBegin(int fingerCount, std::chrono::microseconds time, InputDevice *device);                      \
        void processHoldGestureEnd(std::chrono::microseconds time, InputDevice *device);                                         \
        void processHoldGestureCancelled(std::chrono::microseconds time, InputDevice *device);                                   \
        bool areButtonsPressed() const;                                                                                          \
    };                                                                                                                           \
    struct CursorImage                                                                                                           \
    {                                                                                                                            \
        PointerInputRedirection *m_pointer;                                                                                      \
        CursorSource *m_currentSource = nullptr;                                                                                 \
        std::unique_ptr<CursorSource> m_effectsCursor = std::make_unique<CursorSource>(), m_fallbackCursor = std::make_unique<CursorSource>(), \
                                      m_moveResizeCursor = std::make_unique<CursorSource>(), m_windowSelectionCursor = std::make_unique<CursorSource>(), \
                                      m_dragCursor = std::make_unique<CursorSource>();                                           \
        struct                                                                                                                   \
        {                                                                                                                        \
            std::unique_ptr<CursorSource> cursor = std::make_unique<CursorSource>();                                             \
        } m_decoration;                                                                                                          \
        struct                                                                                                                   \
        {                                                                                                                        \
            std::unique_ptr<CursorSource> surface = std::make_unique<CursorSource>();                                            \
            CursorSource *cursor = nullptr;                                                                                      \
        } m_serverCursor;                                                                                                        \
        struct                                                                                                                   \
        {                                                                                                                        \
            std::unique_ptr<CursorSource> shape = std::make_unique<CursorSource>();                                              \
            qreal lastHorizontalDelta = 0, lastVerticalDelta = 0;                                                                \
        } m_scrollCursor;                                                                                                        \
        void changed() { theLog << QStringLiteral("changed"); }                                                                  \
        void setSource(CursorSource *source);                                                                                    \
        void updateDragCursor();                                                                                                 \
        void updateScrollCursor(PointerAxis axis, qreal delta);                                                                  \
        void reevaluteSource();                                                                                                  \
        /* Which one it is, counted in the same way on both sides. */                                                            \
        int which() const                                                                                                        \
        {                                                                                                                        \
            const CursorSource *all[]{m_effectsCursor.get(), m_fallbackCursor.get(), m_moveResizeCursor.get(), m_windowSelectionCursor.get(), m_dragCursor.get(), \
                                      m_decoration.cursor.get(), m_serverCursor.surface.get(), m_scrollCursor.shape.get(), nullptr}; \
            return std::ranges::find(all, m_currentSource) - all;                                                                \
        }                                                                                                                        \
    };
namespace Before
{
CLASSES
#include "look-old.inc"
}
namespace After
{
CLASSES
#include "look-new.inc"
}

static Before::PointerInputRedirection firstPointer;
static After::PointerInputRedirection secondPointer;
static Before::CursorImage first{&firstPointer};
static After::CursorImage second{&secondPointer};

// The same for both.
static void both(const char *what, auto &&act)
{
    theLog.clear();
    act(first, firstPointer);
    const QStringList original = std::exchange(theLog, {});
    act(second, secondPointer);
    const bool same = original == theLog && first.which() == second.which() && first.m_dragCursor->shape == second.m_dragCursor->shape
        && first.m_scrollCursor.shape->shape == second.m_scrollCursor.shape->shape && first.m_scrollCursor.lastHorizontalDelta == second.m_scrollCursor.lastHorizontalDelta
        && first.m_scrollCursor.lastVerticalDelta == second.m_scrollCursor.lastVerticalDelta;
    if (!same && ++differences <= 12) {
        printf("differs: %s\n", what);
    }
}

int main()
{
    PointerInterface mouse{};
    AbstractDataSource source{};
    std::map<int, int> seen;
    long steps = 0;
    for (int bits = 0; bits < 1 << 12; ++bits, ++steps) {
        const auto bit = [bits](int which) { return bool(bits >> which & 1); };
        around = {bit(0), bit(1), bit(2), bit(3), bit(4), nullptr, bit(5) ? &mouse : nullptr};
        mouse.focused = bit(6);
        effects = bit(7) ? &around : nullptr;
        // While KWin starts there is none yet.
        theWorkspace = bit(8) ? &around : nullptr;
        both("who decides", [&](auto &image, auto &pointer) {
            pointer.framed = bit(9), pointer.scrolls = bit(10);
            image.m_serverCursor.cursor = bit(11) ? image.m_serverCursor.surface.get() : nullptr;
            image.reevaluteSource();
        });
        seen[second.which()]++;
    }
    differences += seen.size() != 9;
    for (int round = 0; round < 200000; ++round, ++steps) {
        source = {bool(roll(4)), DnDAction(roll(4) ? 1 << roll(3) : 0)};
        around.source = roll(8) ? &source : nullptr;
        around.dragging = roll(2), around.locked = roll(8) == 0;
        both("dragging", [](auto &image, auto &) { image.updateDragCursor(); });
        const PointerAxis axis = PointerAxis(roll(2));
        const double delta = roll(3) ? roll(-20.0, 20.0) : roll(8) ? 0 : roll(2) ? -0.0 : std::numeric_limits<double>::quiet_NaN();
        if (delta == delta) {
            both("scrolling", [&](auto &image, auto &) { image.updateScrollCursor(axis, delta); });
        }

        const std::chrono::microseconds time(roll(1 << 30));
        const int gesture = roll(11), fingers = roll(6);
        const QPointF way(roll(-50.0, 50.0), roll(-50.0, 50.0));
        const double scale = roll(0.1, 3.0), angle = roll(-90.0, 90.0);
        const bool ready = roll(8);
        both("fingers on a touchpad", [&](auto &, auto &pointer) {
            pointer.ready = ready;
            switch (gesture) {
            case 0: pointer.processSwipeGestureBegin(fingers, time, nullptr); break;
            case 1: pointer.processSwipeGestureUpdate(way, time, nullptr); break;
            case 2: pointer.processSwipeGestureEnd(time, nullptr); break;
            case 3: pointer.processSwipeGestureCancelled(time, nullptr); break;
            case 4: pointer.processPinchGestureBegin(fingers, time, nullptr); break;
            case 5: pointer.processPinchGestureUpdate(scale, angle, way, time, nullptr); break;
            case 6: pointer.processPinchGestureEnd(time, nullptr); break;
            case 7: pointer.processPinchGestureCancelled(time, nullptr); break;
            case 8: pointer.processHoldGestureBegin(fingers, time, nullptr); break;
            case 9: pointer.processHoldGestureEnd(time, nullptr); break;
            case 10: pointer.processHoldGestureCancelled(time, nullptr); break;
            }
        });
        const uint32_t button = 272 + roll(4);
        const PointerButtonState state = PointerButtonState(roll(4) == 0);
        both("held buttons", [&](auto &, auto &pointer) {
            pointer.m_buttons[button] = state;
            theLog << QString::number(pointer.areButtonsPressed());
        });
    }
    printf("%ld situations and gestures, %d differ\n\n", steps, differences);

    printTimesHeader();
    around = {}, effects = &around, theWorkspace = &around;
    around.mouse = &mouse, mouse.focused = true;
    printTimes("who decides", nanoseconds([] { first.reevaluteSource(); }), nanoseconds([] { second.reevaluteSource(); }));
    return differences != 0;
}
