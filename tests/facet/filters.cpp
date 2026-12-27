// Sends the same events through KWin's original input filters and through ours: which window gets what and when the focus
// changes, what clicks and wheels do to windows and title bars, touches on frames, swipes with three fingers, popups,
// dragging, choosing a window and the lock screen. The filters are cut out of input.cpp and popup_input_filter.cpp, and
// what they ask of windows and devices out of window.cpp and the files for each device. See tests/facet/compare.sh.
//
// The original asks the effects about a cancelled touch even when there are none, so there are always effects here
// when that happens. It also forgets to cancel a swipe and can leave a frame pressed after cancellation or loss of
// the decoration. compare.sh corrects those two mistakes on the original side so later touches still match.
#include <QtCore>
#include <QtGui>
#include <functional>
#include <linux/input.h>

#define KWIN_BUILD_TABBOX 1
#define KWIN_BUILD_X11 1
#include "compare.h"
#include "core/rect.h"
#include "effect/globals.h"
#include "facet/click.h"
#include "facet/filter.h"
#include "facet/target.h"

namespace Facet = KWin::Facet;
using KWin::PointerAxisDirection, KWin::Rect, KWin::RectF;
using KWin::PointerAxisDown, KWin::PointerAxisLeft, KWin::PointerAxisRight, KWin::PointerAxisUp;
using namespace std::literals;

struct InputDevice
{
    QString name() const { return QString(); }
};
struct InputDeviceTabletTool
{
};
#include "filters-events.inc"

// What a finger is for Qt.
struct Finger
{
    int id;
    QRectF area;
    double pressure;
    QEventPoint::State state;
};

constexpr int COUNT = 7;
struct WindowFacts
{
    int kind, application, pulled; // a Wayland, X11 or internal window; nothing, moved or resized
    bool deleted, client, minimized, hidden, desktopShown, onDesktop, onActivity, ready, lockScreen, inputMethod, overlay, surface, handle, popup, decorated, recent, movable, focusable, wantsInput;
    Qt::WindowFrameSection section;
    RectF frame, inside;
};
struct Facts
{
    WindowFacts windows[COUNT];
    int active, moved, dragged, dragOver, pointerFocus, keyboardFocus, qtFocus;
    int drag, finger, titlebar, titlebarTwice, commands[17];
    bool locked, touching, windowDrag, pressed, constrained, inhibited, shortcutsOff, unknownSurface, warps, xwayland, method, methodGrab;
    bool effectTakes, effectKeys, effectMouse, switching, stays, shortcut, accepts, clickRaise, borderMaximizes, meta;
    qint64 now;
    InputDeviceTabletTool *tool;
    QSize millimeters;
    Rect screen;
    Qt::KeyboardModifiers modifiers;
};
static Facts facts;

// What the filters did, in order.
struct Deed
{
    std::string_view what;
    std::array<double, 12> numbers{};
    bool operator==(const Deed &other) const
    {
        // On a screen without pixels, a finger moves by no number at all
        const auto same = [](double a, double b) { return a == b || std::isnan(a) && std::isnan(b); };
        return what == other.what && std::ranges::equal(numbers, other.numbers, same);
    }
};
static std::vector<Deed> deeds;
static bool quiet = false; // to measure the time
template<typename T> void put(double *&to, const T &value)
{
    if constexpr (requires { value.number; }) {
        *to++ = value.number;
    } else if constexpr (requires { value.data()->number; }) {
        put(to, value.data());
    } else if constexpr (std::is_pointer_v<T>) {
        if constexpr (requires { value->number; }) {
            *to++ = value ? value->number : -1;
        } else {
            *to++ = value ? 1 : -1;
        }
    } else if constexpr (requires { value.x(); value.y(); }) {
        *to++ = value.x(), *to++ = value.y();
    } else if constexpr (requires { value.toInt(); }) {
        *to++ = value.toInt();
    } else {
        *to++ = double(value);
    }
}
template<typename... T> void did(std::string_view what, const T &...values)
{
    if (!quiet) {
        double *to = deeds.emplace_back(what).numbers.data();
        (put(to, values), ...);
    }
}

namespace Before
{
#include "filters-world.h"
#include "filters-old.inc"
}
namespace After
{
#include "filters-world.h"
#include "filters-new.inc"
}

// The filters and devices of one side, as they are when somebody logs in.
#define SIDE                                                                                                                                              \
    std::unique_ptr<InputRedirection> input = std::make_unique<InputRedirection>();                                                                       \
    std::unique_ptr<PointerInputRedirection> pointer;                                                                                                     \
    std::unique_ptr<TabletInputRedirection> tablet;                                                                                                       \
    std::unique_ptr<TouchInputRedirection> touch;                                                                                                         \
    std::vector<std::unique_ptr<InputEventFilter>> filters;                                                                                               \
    WindowSelectorFilter *selector;                                                                                                                       \
    PopupInputFilter *popups;                                                                                                                             \
    ~Side() { theInput = nullptr; }                                                                                                                       \
    Side()                                                                                                                                                \
    {                                                                                                                                                     \
        theInput = input.get();                                                                                                                           \
        for (int i = 0; i < COUNT; ++i) {                                                                                                                 \
            for (Window *window : {static_cast<Window *>(&internalWindows[i]), static_cast<Window *>(&x11Windows[i]), static_cast<Window *>(&waylandWindows[i])}) { \
                window->number = window->own.number = window->frame.number = window->frame.deco.number = theWindows[i].number = i;                        \
                window->m_decoration.doubleClickTimer.invalidate();                                                                                       \
            }                                                                                                                                             \
        }                                                                                                                                                 \
        pointer = std::make_unique<PointerInputRedirection>(), tablet = std::make_unique<TabletInputRedirection>();                                       \
        touch = std::make_unique<TouchInputRedirection>(nullptr);                                                                                         \
        touch->setInited(true);                                                                                                                           \
        input->thePointer = pointer.get(), input->theTablet = tablet.get(), input->theTouch = touch.get();                                                \
        filters.push_back(std::make_unique<LockScreenFilter>()), filters.push_back(std::make_unique<DragAndDropInputFilter>());                           \
        filters.push_back(std::make_unique<WindowSelectorFilter>());                                                                                      \
        selector = static_cast<WindowSelectorFilter *>(filters.back().get());                                                                             \
        input->selecting = [this] { return selector->isActive(); };                                                                                       \
        filters.push_back(std::make_unique<TabBoxInputFilter>()), filters.push_back(std::make_unique<GlobalShortcutFilter>());                            \
        filters.push_back(std::make_unique<EffectsFilter>()), filters.push_back(std::make_unique<MoveResizeFilter>());                                    \
        filters.push_back(std::make_unique<PopupInputFilter>());                                                                                          \
        popups = static_cast<PopupInputFilter *>(filters.back().get());                                                                                   \
        filters.push_back(std::make_unique<DecorationEventFilter>()), filters.push_back(std::make_unique<WindowActionInputFilter>());                     \
        filters.push_back(std::make_unique<InternalWindowEventFilter>()), filters.push_back(std::make_unique<LastFilter>());                              \
        for (const auto &filter : filters) {                                                                                                              \
            input->filters.push_back(filter.get());                                                                                                       \
        }                                                                                                                                                 \
        const int order[]{InputFilterOrder::LockScreen, InputFilterOrder::DragAndDrop, InputFilterOrder::WindowSelector, InputFilterOrder::TabBox,        \
                          InputFilterOrder::GlobalShortcut, InputFilterOrder::Effects, InputFilterOrder::InteractiveMoveResize, InputFilterOrder::Popup,  \
                          InputFilterOrder::Decoration, InputFilterOrder::WindowAction, InputFilterOrder::InternalWindow, InputFilterOrder::Forward};     \
        for (size_t i = 0; i < filters.size(); ++i) {                                                                                                     \
            if (filters[i]->weight() != order[i]) {                                                                                                       \
                std::abort();                                                                                                                             \
            }                                                                                                                                             \
        }                                                                                                                                                 \
    }                                                                                                                                                     \
    void stack(const QList<int> &numbers, bool withEffects)                                                                                               \
    {                                                                                                                                                     \
        theWorkspace.stack.clear();                                                                                                                       \
        for (int number : numbers) {                                                                                                                      \
            theWorkspace.stack << windowOf(number);                                                                                                       \
        }                                                                                                                                                 \
        effects = withEffects ? &theEffects : nullptr;                                                                                                    \
    }                                                                                                                                                     \
    Window *window(int number) { return windowOf(number); }                                                                                               \
    void choose(bool place)                                                                                                                               \
    {                                                                                                                                                     \
        if (place) {                                                                                                                                      \
            selector->start([](const QPoint &at) { did("chosen place", at); });                                                                           \
        } else {                                                                                                                                          \
            selector->start([](Window *window) { did("chosen", window); });                                                                               \
        }                                                                                                                                                 \
    }                                                                                                                                                     \
    void cancelTouch() { input->processFilters(&InputEventFilter::touchCancel); }                                                                         \
    void startDrag() { theServer.theSeat.started(); }

namespace Before
{
struct Side
{
    SIDE
};
}
namespace After
{
struct Side
{
    SIDE
};
}

static bool rarely(int often) { return roll(often) == 0; }
static int someWindow(int often) { return rarely(often) ? roll(COUNT) : -1; }

static QPointF somewhere() { return roll(4) ? QPointF(roll(1200), roll(900)) : QPointF(roll(-50., 1200.), roll(-50., 900.)); }

static WindowFacts someFacts()
{
    WindowFacts window{};
    window.kind = roll(4) ? 0 : 1 + roll(2);
    window.application = roll(4), window.pulled = roll(3);
    window.deleted = rarely(16), window.client = !rarely(16), window.minimized = rarely(16), window.hidden = rarely(16), window.desktopShown = rarely(16);
    window.onDesktop = !rarely(16), window.onActivity = !rarely(16), window.ready = !rarely(16), window.lockScreen = rarely(3), window.inputMethod = rarely(8), window.overlay = rarely(8);
    window.surface = !rarely(12), window.handle = !rarely(8), window.popup = rarely(3), window.decorated = roll(3), window.recent = roll(2), window.movable = !rarely(4);
    window.focusable = !rarely(4), window.wantsInput = !rarely(6);
    window.section = Qt::WindowFrameSection(roll(10));
    window.frame = RectF(roll(800), roll(500), 100 + roll(500), 80 + roll(500));
    window.inside = window.decorated ? window.frame.adjusted(4, 30, -4, -4) : window.frame;
    return window;
}

static void change(Facts &facts)
{
    const auto flip = [](bool &what, int often) { what = rarely(often); };
    facts.active = roll(COUNT + 1) - 1;
    facts.moved = someWindow(8), facts.dragged = someWindow(2), facts.dragOver = someWindow(2);
    facts.qtFocus = someWindow(2);
    if (rarely(3)) {
        facts.drag = rarely(4) ? 1 + roll(3) : 0;
    }
    facts.finger = roll(5) - 1;
    facts.titlebar = 1 << roll(4), facts.titlebarTwice = 5000 + roll(20);
    for (int &command : facts.commands) {
        command = roll(29);
    }
    flip(facts.locked, 16), flip(facts.touching, 8), flip(facts.windowDrag, 3), flip(facts.pressed, 4), flip(facts.constrained, 4), flip(facts.inhibited, 4), flip(facts.shortcutsOff, 5);
    flip(facts.unknownSurface, 12), flip(facts.warps, 2), flip(facts.xwayland, 3), flip(facts.method, 2), flip(facts.methodGrab, 3);
    flip(facts.effectTakes, 8), flip(facts.effectKeys, 8), flip(facts.effectMouse, 12), flip(facts.switching, 10), flip(facts.stays, 2), flip(facts.shortcut, 8);
    flip(facts.accepts, 3), flip(facts.clickRaise, 2), flip(facts.borderMaximizes, 2), flip(facts.meta, 2);
    static InputDeviceTabletTool tools[2];
    facts.tool = &tools[roll(2)];
    static const QSize sizes[]{QSize(310, 170), QSize(600, 340), QSize(), QSize(0, 0), QSize(190, 0)};
    facts.millimeters = sizes[rarely(4) ? roll(5) : 0];
    facts.screen = rarely(12) ? Rect() : Rect(0, 0, 1280, 800 + roll(2) * 200);
    static const Qt::KeyboardModifiers modifiers[]{Qt::NoModifier, Qt::AltModifier, Qt::MetaModifier, Qt::MetaModifier | Qt::ShiftModifier, Qt::ControlModifier};
    facts.modifiers = modifiers[roll(5)];
}

static double someTurn() { return rarely(12) ? 0. : roll(3) ? (roll(2) ? 15. : -15.) : roll(-20., 20.); }

static std::map<std::string, long> taken;

// Lets both sides do the same, and compares what they did and what is different afterwards.
template<typename F> static void both(Before::Side &before, After::Side &after, const char *name, F &&act)
{
    const Facts start = facts;
    deeds.clear();
    act(before);
    static std::vector<Deed> original;
    std::swap(original, deeds);
    const Facts middle = std::exchange(facts, start);
    deeds.clear();
    act(after);
    const auto left = [](const Facts &facts) {
        std::array<int, 7 + COUNT> ret{facts.drag, facts.moved, facts.dragOver, facts.pointerFocus, facts.keyboardFocus, facts.switching};
        std::ranges::transform(facts.windows, ret.begin() + 7, &WindowFacts::pulled);
        return ret;
    };
    if (original != deeds || left(middle) != left(facts)) {
        if (++differences <= 8) {
            printf("%s differs:\n", name);
            for (size_t i = 0; i < std::max(original.size(), deeds.size()); ++i) {
                const auto line = [&](const std::vector<Deed> &deeds) {
                    QString ret = i < deeds.size() ? QString::fromUtf8(deeds[i].what) : QString();
                    for (int number = 0; i < deeds.size() && number < 7; ++number) {
                        ret += QStringLiteral(" %1").arg(deeds[i].numbers[number]);
                    }
                    return ret;
                };
                if (line(original) != line(deeds)) {
                    printf("    %-60s instead of %s\n", qPrintable(line(deeds)), qPrintable(line(original)));
                    break;
                }
            }
        }
    }
    static const char *const names[]{"lock screen", "drag", "selecting", "switcher", "shortcuts", "effects", "pulling", "popups", "frames", "clicks", "internal", "end"};
    if (!deeds.empty() && deeds.back().what == "taken by") {
        ++taken[names[int(deeds.back().numbers[0])]];
    }
}

int main()
{
    long events = 0;
    for (int round = 0; round < 40000; ++round) {
        facts = Facts{};
        facts.pointerFocus = facts.keyboardFocus = -1;
        facts.now = 1000;
        for (WindowFacts &window : facts.windows) {
            window = someFacts();
        }
        change(facts);
        Before::Side before;
        After::Side after;
        QList<int> order;
        for (int i = 0; i < COUNT; ++i) {
            order.insert(roll(order.size() + 1), i);
        }
        std::chrono::microseconds time = 1s;
        QPointF pointer = somewhere(), fingers[6];
        const auto twice = [&](const char *name, auto &&act) { both(before, after, name, act), ++events; };
        for (int step = 0; step < 60; ++step) {
            const int kind = roll(24);
            const bool cancels = kind >= 13 && kind != 21 && kind != 22, withEffects = cancels || !rarely(12);
            before.stack(order, withEffects), after.stack(order, withEffects);
            if (rarely(3)) {
                change(facts);
            }
            if (rarely(8)) {
                const int which = roll(COUNT), same = facts.windows[which].kind; // it stays the same object
                facts.windows[which] = someFacts();
                facts.windows[which].kind = same;
                order.move(roll(COUNT), roll(COUNT));
                continue;
            }
            // Fingers land close to each other in time and place, or not, or just at the limit
            time += std::chrono::microseconds(roll(3) ? roll(90000) : roll(3) ? roll(500000) : 249998 + roll(5));
            facts.now += roll(3) ? roll(300) : 390 + roll(20);
            if (!rarely(3)) {
                pointer = roll(2) ? somewhere() : pointer + QPointF(roll(-8., 8.), roll(-8., 8.));
            }
            const auto state = roll(2) ? PointerButtonState::Pressed : PointerButtonState::Released;
            const auto button = Qt::MouseButton(1 << roll(5));
            const auto buttons = Qt::MouseButtons(rarely(2) ? 0 : roll(8));
            const auto global = rarely(4) ? Qt::KeyboardModifiers() : facts.modifiers;
            const double turn = someTurn();
            const int v120 = roll(3) ? int(turn * 8) : 0;
            const auto across = rarely(4) ? Qt::Horizontal : Qt::Vertical;
            const bool inverted = rarely(4), pressed = roll(2), warp = rarely(6);
            const int id = roll(6), number = roll(COUNT), count = 1 + roll(5);
            const auto tool = facts.tool;
            switch (kind) {
            case 0: case 1: case 2:
                twice("pointer motion", [&](auto &side) {
                    side.pointer->m_pos = pointer;
                    side.pointer->update();
                    PointerMotionEvent event{.position = pointer, .delta = QPointF(1, 2), .warp = warp, .buttons = buttons, .modifiers = facts.modifiers, .modifiersRelevantForShortcuts = global, .timestamp = time};
                    side.input->processFilters(&std::remove_pointer_t<typename decltype(side.input->filters)::value_type>::pointerMotion, &event);
                });
                break;
            case 3: case 4: case 5: case 6: case 7:
                twice("pointer button", [&](auto &side) {
                    side.pointer->update();
                    PointerButtonEvent event{.position = side.pointer->m_pos, .state = state, .button = button, .nativeButton = quint32(BTN_LEFT + id), .buttons = buttons, .modifiers = facts.modifiers, .modifiersRelevantForShortcuts = global, .timestamp = time};
                    using Filter = std::remove_pointer_t<typename decltype(side.input->filters)::value_type>;
                    side.input->processFilters(&Filter::pointerButton, &event);
                    side.input->processFilters(&Filter::pointerFrame);
                });
                break;
            case 8: case 9: case 10:
                twice("wheel", [&](auto &side) {
                    side.pointer->update();
                    PointerAxisEvent event{.position = side.pointer->m_pos, .delta = turn, .deltaV120 = v120, .orientation = across, .source = PointerAxisSource::Wheel, .buttons = buttons, .modifiers = global, .modifiersRelevantForGlobalShortcuts = facts.modifiers, .inverted = inverted, .timestamp = time};
                    side.input->processFilters(&std::remove_pointer_t<typename decltype(side.input->filters)::value_type>::pointerAxis, &event);
                });
                break;
            case 11: case 12: {
                static const Qt::Key keys[]{Qt::Key_A, Qt::Key_Escape, Qt::Key_Return, Qt::Key_Enter, Qt::Key_Space, Qt::Key_Left, Qt::Key_Right, Qt::Key_Up, Qt::Key_Down, Qt::Key_PowerOff};
                const auto key = keys[roll(10)];
                const auto keyState = KeyboardKeyState(roll(3));
                twice("key", [&](auto &side) {
                    KeyboardKeyEvent event{.state = keyState, .key = key, .nativeScanCode = 30, .nativeVirtualKey = 40, .text = QStringLiteral("a"), .modifiers = facts.modifiers, .modifiersRelevantForGlobalShortcuts = global, .timestamp = time, .serial = 9};
                    side.input->processFilters(&std::remove_pointer_t<typename decltype(side.input->filters)::value_type>::keyboardKey, &event);
                });
                break;
            }
            case 13: case 14: case 15:
                fingers[id] = roll(3) ? pointer + QPointF(roll(-120., 120.), roll(-120., 120.)) : somewhere();
                twice("finger down", [&](auto &side) { side.touch->processDown(id, fingers[id], time); });
                break;
            case 16: case 17:
                fingers[id] += QPointF(roll(-20., 20.), roll(-20., 20.));
                twice("finger motion", [&](auto &side) { side.touch->processMotion(id, fingers[id], time); });
                break;
            case 18: case 19:
                twice("finger up", [&](auto &side) { side.touch->processUp(id, time); });
                break;
            case 20:
                if (rarely(3)) {
                    twice("touch cancelled", [&](auto &side) { side.touch->cancel(); });
                }
                twice("touch frame", [&](auto &side) { side.input->processFilters(&std::remove_pointer_t<typename decltype(side.input->filters)::value_type>::touchFrame); });
                break;
            case 21:
                twice("touchpad", [&](auto &side) {
                    using Filter = std::remove_pointer_t<typename decltype(side.input->filters)::value_type>;
                    PointerSwipeGestureBeginEvent begin{count, time};
                    PointerSwipeGestureUpdateEvent update{pointer, time};
                    PointerPinchGestureBeginEvent pinch{count, time};
                    PointerPinchGestureUpdateEvent wider{1.5, 3, pointer, time};
                    PointerSwipeGestureEndEvent end{time};
                    PointerSwipeGestureCancelEvent cancel{time};
                    PointerPinchGestureEndEvent pinchEnd{time};
                    PointerPinchGestureCancelEvent pinchCancel{time};
                    PointerHoldGestureBeginEvent hold{count, time};
                    PointerHoldGestureEndEvent holdEnd{time};
                    PointerHoldGestureCancelEvent holdCancel{time};
                    auto &chain = *side.input;
                    if (pressed) {
                        chain.processFilters(&Filter::swipeGestureBegin, &begin), chain.processFilters(&Filter::swipeGestureUpdate, &update);
                        warp ? chain.processFilters(&Filter::swipeGestureEnd, &end) : chain.processFilters(&Filter::swipeGestureCancelled, &cancel);
                    } else {
                        chain.processFilters(&Filter::pinchGestureBegin, &pinch), chain.processFilters(&Filter::pinchGestureUpdate, &wider);
                        warp ? chain.processFilters(&Filter::pinchGestureEnd, &pinchEnd) : chain.processFilters(&Filter::pinchGestureCancelled, &pinchCancel);
                    }
                    chain.processFilters(&Filter::holdGestureBegin, &hold);
                    warp ? chain.processFilters(&Filter::holdGestureEnd, &holdEnd) : chain.processFilters(&Filter::holdGestureCancelled, &holdCancel);
                });
                break;
            case 22:
                twice("tablet", [&](auto &side) {
                    using Filter = std::remove_pointer_t<typename decltype(side.input->filters)::value_type>;
                    side.tablet->m_pos = pointer;
                    side.tablet->update();
                    TabletToolProximityEvent near{.type = pressed ? TabletToolProximityEvent::EnterProximity : TabletToolProximityEvent::LeaveProximity, .position = pointer, .timestamp = time, .tool = tool};
                    TabletToolAxisEvent motion{.position = pointer, .buttons = buttons, .pressure = 0.5, .xTilt = 1, .yTilt = 2, .timestamp = time, .tool = tool};
                    TabletToolTipEvent tip{.type = pressed ? TabletToolTipEvent::Press : TabletToolTipEvent::Release, .position = pointer, .pressure = 0.5, .timestamp = time, .tool = tool};
                    TabletToolButtonEvent press{.button = uint(warp ? BTN_STYLUS2 : BTN_STYLUS), .pressed = pressed, .tool = tool, .time = time};
                    auto &chain = *side.input;
                    chain.processFilters(&Filter::tabletToolProximityEvent, &near), chain.processFilters(&Filter::tabletToolAxisEvent, &motion);
                    chain.processFilters(&Filter::tabletToolTipEvent, &tip), chain.processFilters(&Filter::tabletToolButtonEvent, &press);
                    TabletPadButtonEvent pad{.button = 3, .pressed = pressed, .time = time};
                    TabletPadStripEvent strip{.number = 1, .position = 0.5, .time = time};
                    TabletPadRingEvent ring{.number = 1, .position = 0.5, .time = time};
                    TabletPadDialEvent dial{.number = 1, .delta = 5, .time = time};
                    chain.processFilters(&Filter::tabletPadButtonEvent, &pad), chain.processFilters(&Filter::tabletPadStripEvent, &strip);
                    chain.processFilters(&Filter::tabletPadRingEvent, &ring), chain.processFilters(&Filter::tabletPadDialEvent, &dial);
                });
                break;
            default:
                if (rarely(4)) {
                    twice("focus of the keyboard", [&](auto &side) { side.input->keyboard()->update(); });
                } else if (rarely(4) && facts.drag) {
                    twice("drag", [&](auto &side) { side.startDrag(); });
                } else if (rarely(3)) {
                    if (!before.selector->isActive()) {
                        twice("choosing starts", [&](auto &side) { side.choose(pressed); });
                    }
                } else if (facts.windows[number].popup) {
                    twice("popup", [&](auto &side) { side.popups->handleWindowAdded(side.window(number)); });
                } else {
                    // Alone, because in the chain a decoration rarely gets that far, and several times for double clicks
                    const QPointF local = pointer - facts.windows[number].frame.topLeft();
                    for (int clicks = roll(4); clicks >= 0; --clicks) {
                        twice("click on a frame", [&](auto &side) {
                            auto *window = side.window(number);
                            did("handled", window->processDecorationButtonPress(local, pointer, clicks ? Qt::LeftButton : button, warp), window->titlebarPositionUnderMouse());
                        });
                        facts.now += roll(410);
                    }
                }
            }
        }
    }
    printf("%ld events, taken by:", events);
    for (const auto &[name, times] : taken) {
        printf(" %s %ld,", name.c_str(), times);
    }
    printf(" %d differ\n\n", differences);

    printTimesHeader();
    facts = Facts{};
    facts.active = facts.moved = facts.dragged = facts.dragOver = facts.pointerFocus = facts.keyboardFocus = facts.qtFocus = -1;
    for (int i = 0; i < COUNT; ++i) {
        facts.windows[i] = WindowFacts{.client = true, .onDesktop = true, .onActivity = true, .ready = true, .surface = true, .handle = true, .movable = true, .focusable = true, .wantsInput = true,
                                       .frame = RectF(i * 100, 0, 100, 100), .inside = RectF(i * 100, 0, 100, 100)};
    }
    facts.meta = true;
    Before::Side before;
    After::Side after;
    before.stack({0, 1, 2, 3, 4, 5, 6}, true), after.stack({0, 1, 2, 3, 4, 5, 6}, true);
    quiet = true;
    const auto timed = [&](const char *name, auto &&act) {
        printTimes(name, nanoseconds([&] { act(before); }), nanoseconds([&] { act(after); }));
    };
    timed("motion over the lowest window", [](auto &side) {
        side.pointer->m_pos = QPointF(50, 50);
        side.pointer->update();
        PointerMotionEvent event{.position = QPointF(50, 50), .delta = QPointF(1, 1), .timestamp = 1s};
        side.input->processFilters(&std::remove_pointer_t<typename decltype(side.input->filters)::value_type>::pointerMotion, &event);
    });
    timed("click", [](auto &side) {
        PointerButtonEvent event{.position = QPointF(50, 50), .state = PointerButtonState::Pressed, .button = Qt::LeftButton, .timestamp = 1s};
        side.input->processFilters(&std::remove_pointer_t<typename decltype(side.input->filters)::value_type>::pointerButton, &event);
    });
    timed("wheel", [](auto &side) {
        PointerAxisEvent event{.position = QPointF(50, 50), .delta = 15, .deltaV120 = 120, .orientation = Qt::Vertical, .timestamp = 1s};
        side.input->processFilters(&std::remove_pointer_t<typename decltype(side.input->filters)::value_type>::pointerAxis, &event);
    });
    timed("finger down, moved and up", [](auto &side) {
        side.touch->processDown(1, QPointF(50, 50), 1s), side.touch->processMotion(1, QPointF(60, 60), 1s), side.touch->processUp(1, 1s);
    });
    return differences != 0;
}
