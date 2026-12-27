// Sends the same events through KWin's original input method and through ours, and compares everything that they send to
// text fields, to the keyboard's program, to windows and to others, in order: focus, touches and keys, settings, the
// keyboard's window that comes and goes, text on its way, crashes. So do tablet mode with its devices and settings, and
// idle time. The functions are cut out of the files, see method.sh. Where the keyboard goes is in shell.cpp.
//
// Nothing differs on purpose. The original negates the number that says where to delete, which isn't defined for the
// smallest one there is, so that one only has a test in Rust.
//
// Besides chance there are the days of a laptop that folds: a touch into a text field, a real key, the lock screen. For
// those it's also written down here when the keyboard has to be seen, so that both can't be wrong together.
#include <QtCore>
#include <list>
#include <xkbcommon/xkbcommon.h>
#include "compare.h"
#include "facet/method.h"
#include "wayland/textinput.h"

namespace QtWaylandServer
{
struct zwp_text_input_v1
{
    enum Style {
#include "styles.inc"
    };
};
}

struct Write
{
    std::string_view name;
    int64_t a, b, c;
    QString text, other;
    bool operator==(const Write &) const = default;
};
static std::vector<Write> trace;
static void record(std::string_view name, int64_t a = 0, int64_t b = 0, int64_t c = 0, const QString &text = {}, const QString &other = {})
{
    trace.push_back({name, a, b, c, text, other});
}
struct Timer
{
    int interval = 0;
    void setInterval(int value) { interval = value; }
    void start() { record("start", interval); }
    void start(int value, void *) { record("start", value); }
    void stop() { record("timer stop"); }
};

// QPointer without the need for a QObject.
template<class T>
struct Handle
{
    T *to = nullptr;
    void clear() { to = nullptr; }
    Handle &operator=(T *other) { to = other; return *this; }
    T *operator->() const { return to; }
    operator T *() const { return to; }
};

namespace KWin
{
#include "states.inc"
struct FieldEnums
{
#include "fields.inc"
};
struct SurfaceInterface
{
    bool inhibits;
    bool inhibitsIdle() const { return inhibits; }
    auto client() { return this; }
};
struct Field
{
    using UpdateReason = FieldEnums::UpdateReason;
    using PreeditHint = FieldEnums::PreeditHint;
    int version;
    bool enabled = false, supports = false, implicit = false;
    int cursor = 0, anchor = 0, hints = 0, purpose = 0;
    QString text;
    RectF rect;

    bool isEnabled() const { return enabled; }
    bool clientSupportsTextInput(SurfaceInterface *client) const { return client && supports; }
    bool implicitShowPanelRequired() const { return implicit; }
    RectF cursorRectangle() const { return rect; }
    QString surroundingText() const { return text; }
    QString preferredLanguage() const { return QStringLiteral("fr"); }
    TextInputContentHints contentHints() const { return TextInputContentHints::fromInt(hints); }
    TextInputContentPurpose contentPurpose() const { return TextInputContentPurpose(purpose); }
    int cursorPosition() const { return cursor; }
    int anchorPosition() const { return anchor; }
    int surroundingTextCursorPosition() const { return cursor; }
    int surroundingTextSelectionAnchor() const { return anchor; }
    void commitString(const QString &s) { record("commit", version, 0, 0, s); }
    void preEdit(const QString &s, const QString &commit) { record("preedit", version, 0, 0, s, commit); }
    void preEditStyling(uint i, uint n, uint style) { record("style", i, n, style); }
    void setPreEditCursor(int i) { record("cursor", i); }
    void sendPreEditString(const QString &s, uint a, uint b) { record("preedit", version, a, b, s); }
    void sendPreEditHint(uint a, uint b, PreeditHint hint) { record("hint", a, b, int(hint)); }
    void done() { record("done"); }
    void deleteSurroundingText(uint a, uint b) { record("delete", version, a, b); }
    void handleDeleteSurroundingText(uint a, uint b) { deleteSurroundingText(a, b); }
    void handleCommitString(const QString &s) { commitString(s); }
    void handlePreeditText(const QString &s, int a, int b) { record("internal", a, b, 0, s); }
    void keysymPressed(uint sym, uint mods) { record("press", sym, mods); }
    void keysymReleased(uint sym, uint mods) { record("release", sym, mods); }
    void setInputPanelState(bool shown, Rect rect)
    {
        record("panel state", shown, rect.left(), rect.top());
        record("bottom right", rect.right(), rect.bottom());
    }
};
using TextInputV2Interface = Field;
using TextInputV3Interface = Field;
using InternalInputMethodContext = Field;
}
using namespace KWin;

struct Window
{
    bool internal, unmanaged, shown, current;
    SurfaceInterface *client;
    RectF frame, buffer, reserved;
    bool isInternal() const { return internal; }
    bool isUnmanaged() const { return unmanaged; }
    bool isShown() const { return shown; }
    bool isOnCurrentDesktop() const { return current; }
    auto surface() { return client; }
    RectF frameGeometry() const { return frame; }
    RectF bufferGeometry() const { return buffer; }
    QPointF mapToLocal(QPointF p) const { return p - buffer.topLeft(); }
    void setVirtualKeyboardGeometry(RectF r) { reserved = r; record("reserve", r.isEmpty()); }
};

struct Xkb
{
    struct KeyCode { uint keyCode = 0, modifiers = 0; };
    static constexpr uint scratchKeycode = 194;
    static QList<uint> textToKeySyms(const QString &text) { QList<uint> keys; for (auto c : text.toUcs4()) keys << uint(c); return keys; }
    std::optional<KeyCode> keycodeFromKeysym(uint sym)
    {
        return sym % 3 ? std::optional(KeyCode{sym + 2, sym % 7}) : std::nullopt;
    }
    uint toKeysym(uint key) { return key - 2; }
    QByteArray keymapContentsForKeysym(uint, uint sym) { return sym % 2 ? "temporary" : ""; }
    QByteArray keymapContents() { return "original"; }
    void forwardModifiers() { record("restore"); }
    int currentLayout() { return 3; }
    struct Modifiers { uint depressed = 1, latched = 2, locked = 4; };
    Modifiers modifierState() { return {}; }
};
struct InputMethodGrabV1
{
    void sendModifiers(uint serial, uint d, uint l, uint k, uint group) { record("modifiers", serial, d + 10*l + 100*k, group); }
    void sendRepeatInfo(int rate, int delay) { record("repeat", rate, delay); }
    void sendKeymap(QByteArray map) { record("grab map", map.size()); }
};

struct InputDevice
{
    bool touch, pointer, nativeDevice, ignored, hasUdev, tabletSwitch;
    bool isTabletModeSwitch() const { return tabletSwitch; }
    bool isTouch() const { return touch; }
    bool isPointer() const { return pointer; }
    auto native() { return nativeDevice ? this : nullptr; }
    auto device() { return this; }
};
struct SwitchEvent { InputDevice *device; SwitchState state; };
static auto libinput_device_get_udev_device(InputDevice *d) { return d->hasUdev ? d : nullptr; }
static bool udev_device_has_tag(InputDevice *d, const char *) { return d->ignored; }
static void udev_device_unref(InputDevice *) {}
static QString settingValue;

struct World
{
    int focus = -1; // which of the surfaces
    bool active = false, grab = false, repeats = false, hasSwitch = false;
    int last = 0, rate = 0;
    uint serial = 0;
    Field two{2}, three{3}, internal{0};
    SurfaceInterface surfaces[2]{};
    Window windows[2]{};
    Xkb keys;
    InputMethodGrabV1 keyboardGrab;
    QList<InputDevice *> attached;

    auto seat() { return this; }
    auto inputMethod() { return this; }
    auto display() { return this; }
    auto keyboard() { return this; }
    auto context() { return active ? this : nullptr; }
    auto textInputV2() { return &two; }
    auto textInputV3() { return &three; }
    auto focusedSurface() { return focus < 0 ? nullptr : &surfaces[focus]; }
    auto focusedTextInputSurface() { return focusedSurface(); }
    auto findWindow(SurfaceInterface *s) { return s ? &windows[s - surfaces] : nullptr; }
    auto xkb() { return &keys; }
    auto devices() { return attached; }
    bool hasTabletModeSwitch() { return hasSwitch; }
    int lastInputHandler() { return last; }
    int touch() { return 1; }
    int tablet() { return 2; }
    uint nextSerial() { return ++serial; }
    bool hasKeyboardGrab() { return grab; }
    int keyRepeatRate() { return rate; }
    int keyRepeatDelay() { return 400; }
    bool clientUseCompositorRepetition(SurfaceInterface *) { return repeats; }
    void sendActivate() { active = true; record("activate"); }
    void sendDeactivate() { active = false; record("deactivate"); }
    void sendReset() { record("reset"); }
    void sendCommitState(uint n) { record("commit state", n); }
    void sendPreferredLanguage(const QString &s) { record("language", 0, 0, 0, s); }
    void sendContentType(TextInputContentHints hints, TextInputContentPurpose purpose) { record("type", hints.toInt(), int(purpose)); }
    void sendSurroundingText(const QString &s, uint a, uint b) { record("surrounding", a, b, 0, s); }
    void notifyKeyboardKey(uint key, KeyboardKeyState state, uint n) { record("key", key, int(state), n); }
    void notifyKeyboardModifiers(uint mods, uint, uint, uint layout) { record("mods", mods, layout); }
    void setKeymap(QByteArray map) { record("keymap", 0, 0, 0, QString::fromLatin1(map)); }
};
static World *effects;
static World *input() { return effects; }
static World *waylandServer() { return effects; }

namespace Original
{
#include "method-old.inc"
}
namespace Ours
{
#include "method-new.inc"
}

static int checks;
static void check(const char *what, bool same)
{
    ++checks;
    if (!same && ++differences <= 10) {
        printf("%s differs at check %d\n", what, checks);
    }
}
static bool coin() { return roll(2); }
static bool mostly() { return roll(5) != 0; }
static RectF rectangle()
{
    auto number = [] { return roll(3) ? roll(-800., 800.) : (roll(100) - 50) * .5; };
    return RectF(number(), number(), roll(4) ? std::abs(number()) : 0., std::abs(number()));
}
static QString text()
{
    static const QStringList samples = {QString(), QStringLiteral(""), QStringLiteral("âd🙂"), QStringLiteral("こんにちは"), QStringLiteral("hello")};
    return samples.at(roll(samples.size()));
}
static Field field(int version)
{
    return {version, coin(), mostly(), mostly(), int(dice()), int(dice()), roll(8192), roll(14), text(), rectangle()};
}

enum Device { MOUSE, FINGER, PEN, KEYS }; // as the numbers in World

template<class Method, class Panel, class Tablet, class Touch, class Switch, class Detector, class Inhibition>
struct Run
{
    World world;
    Method method;
    std::list<Panel> panels = std::list<Panel>(1); // a new one replaces the last one
    Tablet tablet;
    Detector idle;
    Inhibition inhibition;
    std::vector<Write> writes;

    Panel &panel() { return panels.back(); }
    void begin()
    {
        effects = &world;
        trace.clear();
        method.m_internalContext = &world.internal;
    }
    // The program with the focus changes, or the field in it.
    void focus(int to)
    {
        world.focus = to;
        method.handleFocusedSurfaceChanged();
    }

    void step(int event, uint seed)
    {
        begin();
        dice.seed(seed);
        auto &w = world;
        using Mode = typename Method::VirtualKeyboardVisibility;
        const int index = roll(5) ? roll(16) - 8 : int(dice());
        const uint length = roll(4) ? roll(12) : dice();
        const auto state = KeyboardKeyState(roll(3));
        switch (event) {
        case 0:
            method.init();
            method.m_serial = UINT32_MAX - 2;
            idle.m_mode = typename Detector::OperatingMode(roll(2));
            for (auto &window : w.windows) {
                window.frame = rectangle();
                window.buffer = rectangle();
            }
            break;
        case 1:
        case 2:
            w.two = field(2);
            w.three = field(3);
            w.internal = field(0);
            method.refreshActive();
            break;
        case 3:
            method.m_virtualKeyboardVisibility = Mode(roll(6) - 1);
            w.last = roll(5);
            method.show();
            break;
        case 4: method.hide(); break; // also what happens before the screen is locked
        case 5: method.setActive(mostly()); break;
        case 6: method.forceActivate(); break;
        case 7:
            panels.emplace_back();
            panel().m_mode = typename Panel::Mode(mostly() ? 1 : roll(3));
            panel().mapped = mostly();
            panel().ready = coin();
            panel().hidden = coin();
            panel().frame = panel().place = rectangle();
            method.setPanel(&panel());
            break;
        case 8:
            panel().place = rectangle();
            draw(mostly());
            break;
        case 9: method.surroundingTextChanged(); break;
        case 10: method.contentTypeChanged(); break;
        case 11: method.textInputInterfaceV2StateUpdated(dice(), Field::UpdateReason(roll(5))); break;
        case 12: method.textInputInterfaceV3EnabledChanged(); break;
        case 13: method.textInputInterfaceV3EnableRequested(); break;
        case 14: method.stateCommitted(dice()); break;
        case 15:
        case 16: method.sendText(text()); break;
        case 17: method.commitPendingText(); break;
        case 18:
        case 19: method.deleteSurroundingText(index == INT_MIN ? 0 : index, length); break;
        case 20:
        case 21:
            // Mostly so that a selection can come out of it.
            method.setPreeditCursor(mostly() ? roll(4) : index);
            for (int i = roll(6); i > 0; --i) {
                method.setPreeditStyling(mostly() ? roll(8) : dice(), roll(8), mostly() ? 4 + 2 * roll(2) : roll(10));
            }
            method.setPreeditString(dice(), text(), text());
            break;
        case 22: method.setPreeditCursor(index); break;
        case 23: method.setPreeditStyling(index, length, roll(10)); break;
        case 24: method.setPreeditString(dice(), text(), text()); break;
        case 25:
            w.grab = coin();
            method.keysymReceived(dice(), dice(), dice(), state, dice());
            break;
        case 26: method.key(dice(), dice(), dice(), state); break;
        case 27:
            w.rate = roll(100);
            w.repeats = coin();
            method.installKeyboardGrab(&w.keyboardGrab);
            break;
        case 28:
            method.m_hasPendingModifiers = coin();
            method.forwardModifiers(typename Method::ForwardModifiersForce(roll(2)));
            break;
        case 29:
            for (int i = roll(9); i > 0; --i) {
                method.finish(roll(5) ? QProcess::CrashExit : QProcess::NormalExit);
            }
            break;
        case 30: method.quiet(); break;
        case 31: {
            static const QStringList modes = {"auto", "on", "off", "On", "", "never", "o", "offf"};
            settingValue = modes.at(roll(modes.size()));
            tablet.refreshSettings();
            break;
        }
        case 32: {
            InputDevice devices[12];
            for (int i = roll(13); i > 0; --i) {
                auto &device = devices[i - 1];
                device = {coin(), !roll(3), roll(4) != 0, !roll(4), coin(), coin()};
                w.attached.append(&device);
            }
            Touch spy(&tablet);
            w.hasSwitch = coin();
            if (!w.attached.isEmpty()) {
                auto removed = w.attached.takeFirst();
                spy.refresh(removed);
            }
            w.attached.clear();
            break;
        }
        case 33: {
            InputDevice device{false, false, false, false, false, coin()};
            SwitchEvent toggle{&device, SwitchState(roll(2))};
            Switch(&tablet).switchEvent(&toggle);
            break;
        }
        case 34: idle.activity(); break;
        case 35: idle.setInhibited(coin()); break;
        case 36: idle.markAsIdle(); break;
        case 37: {
            SurfaceInterface surface{coin()};
            Window window{.internal = !roll(4), .unmanaged = !roll(4), .shown = roll(3) != 0, .current = roll(3) != 0, .client = roll(3) ? &surface : nullptr};
            inhibition.update(&window);
            break;
        }
        case 38: draw(mostly()); break;
        case 39: panel().settle(typename Panel::Mode(mostly() ? 1 : roll(3))); break;
        case 40:
            if (!roll(3) && method.m_panel) {
                panel().destroyWindow();
            }
            break;
        case 41:
        case 42:
        case 43: focus(mostly() ? roll(2) : -1); break;
        case 44: method.textInputInterfaceV2EnabledChanged(); break;
        }
        record("automatic", method.shouldShowOnActive(), method.m_visible, method.m_showRequested);
        record("state", method.m_serial, method.m_forceShowRequested, w.active, method.m_pendingText);
        record("crashes", method.m_inputMethodCrashes, method.m_inputMethodCrashTimer.interval, method.m_panel != nullptr);
        record("panel", panel().m_allowed, panel().m_requestedToBeShown, panel().wasUnmapped());
        record("tablet", tablet.isTabletModeAvailable(), tablet.effectiveTabletMode(), tablet.m_isTabletMode);
        record("idle", idle.m_isInhibited, idle.m_isIdle, method.m_hasPendingModifiers);
        trace.swap(writes);
    }

    // Whether somebody sees the keyboard, and the window that has made room for it, or -1.
    void expect(const char *what, bool seen, int window)
    {
        const bool shown = panel().isShown() && panel().mapped && panel().ready;
        check(what, shown == seen && method.m_visible == seen);
        for (int i : {0, 1}) {
            check(what, world.windows[i].reserved.isEmpty() == (i != window));
        }
    }
    // A program asks for the keyboard, because somebody goes to a text field in it.
    void open(int version, Device with)
    {
        world.last = with;
        if (version == 2) {
            world.two.enabled = true;
            method.textInputInterfaceV2EnabledChanged();
            method.textInputInterfaceV2StateUpdated(1, Field::UpdateReason::StateEnter);
            method.show();
        } else if (!world.three.enabled) {
            world.three.enabled = true;
            method.textInputInterfaceV3EnabledChanged();
        } else {
            method.textInputInterfaceV3EnableRequested();
        }
    }
    void leave(int version)
    {
        (version == 2 ? world.two : world.three).enabled = false;
        version == 2 ? method.textInputInterfaceV2EnabledChanged() : method.textInputInterfaceV3EnabledChanged();
    }
    // The keyboard's program draws its window, or takes it away.
    void draw(bool mapped)
    {
        panel().mapped = mapped;
        mapped ? panel().handleMapped() : panel().handleUnmapped();
    }
    void install()
    {
        panels.emplace_back();
        panel().place = RectF(0, 600, 1000, 400);
        method.setPanel(&panel());
        panel().settle(Panel::Mode::VirtualKeyboard);
        draw(true);
    }

    void day(int version, int setting, Device with)
    {
        begin();
        for (auto &window : world.windows) {
            window.frame = window.buffer = RectF(0, 0, 1000, 1000);
        }
        for (auto field : {&world.two, &world.three}) {
            field->supports = field->implicit = true;
        }
        method.m_virtualKeyboardVisibility = typename Method::VirtualKeyboardVisibility(setting);
        method.init();
        const bool comes = setting == 2 || setting == 1 && (with == FINGER || with == PEN);
        focus(0);
        open(version, with);
        install();
        expect("into a text field", comes, comes ? 0 : -1);
        // A real key goes to the keyboard's program, which takes its window away.
        world.last = KEYS;
        method.installKeyboardGrab(&world.keyboardGrab);
        method.forwardModifiers(Method::NoForce);
        draw(false);
        expect("a real key", false, -1);
        open(version, with);
        draw(true);
        expect("the text field again", comes, comes ? 0 : -1);
        method.setPreeditCursor(1);
        method.setPreeditString(0, QStringLiteral("so"), QStringLiteral("some"));
        method.commitPendingText();
        // The screen gets locked. Then the lock screen's field for the password has the focus.
        method.hide();
        expect("before the lock screen", false, -1);
        leave(version);
        focus(1);
        expect("on the lock screen", false, -1);
        open(version, with);
        expect("the password", comes, comes ? 1 : -1);
        leave(version);
        expect("after the password", false, -1);
        focus(0);
        // KWin never takes back that the keyboard is allowed. If its program leaves the window there, a real key is no
        // reason any more to keep it away.
        open(version, KEYS);
        expect("a real key later", comes, comes ? 0 : -1);
        leave(version);
        // Somebody insists, although there is no text field.
        method.forceActivate();
        expect("from the panel", true, 0);
        method.setActive(false);
        expect("away with it", false, -1);
        // The program crashes and comes back while somebody insists.
        panel().destroyWindow();
        method.finish(QProcess::CrashExit);
        world.last = MOUSE;
        method.forceActivate();
        install();
        expect("after a crash", true, 0);
        trace.swap(writes);
    }

    double typing()
    {
        begin();
        world.three.enabled = true;
        return nanoseconds([&] {
            trace.clear();
            method.setPreeditCursor(1);
            method.setPreeditStyling(4, 3, 4);
            method.setPreeditStyling(1, 3, 6);
            method.setPreeditString(0, QStringLiteral("example"), QStringLiteral("end"));
            method.commitPendingText();
            keep(trace);
        });
    }
    double tapping()
    {
        begin();
        world.three.supports = world.three.implicit = true;
        install();
        focus(0);
        return nanoseconds([&] {
            trace.clear();
            open(3, FINGER);
            leave(3);
            keep(trace);
        });
    }

    RectF cursor()
    {
        effects = &world;
        return method.cursorRectangle();
    }
};

#define RUN(side) Run<side::InputMethod, side::InputPanelV1Window, side::TabletModeManager, side::TabletModeTouchpadRemovedSpy, \
                      side::TabletModeSwitchEventSpy, side::IdleDetector, side::IdleInhibition>
int main()
{
    for (int version : {2, 3}) {
        for (int setting : {0, 1, 2}) {
            for (Device with : {MOUSE, FINGER, PEN, KEYS}) {
                RUN(Original) original;
                RUN(Ours) ours;
                original.day(version, setting, with);
                ours.day(version, setting, with);
                check("a whole day", original.writes == ours.writes);
            }
        }
    }
    const int days = checks;
    std::mt19937 events(20261224);
    int up = 0;
    for (int round = 0; round < 4000; ++round) {
        RUN(Original) original;
        RUN(Ours) ours;
        for (int step = 0; step < 100; ++step) {
            const int event = step ? 1 + events() % 44 : 0;
            const uint seed = events();
            original.step(event, seed);
            ours.step(event, seed);
            if (original.writes != ours.writes && differences < 10) {
                printf("round %d step %d event %d seed %u\n", round, step, event, seed);
            }
            check("messages and state", original.writes == ours.writes);
            for (int i : {0, 1}) {
                check("room for the keyboard", original.world.windows[i].reserved == ours.world.windows[i].reserved);
            }
            check("cursor", original.cursor() == ours.cursor());
            check("text that isn't final", original.method.preedit.cursor == ours.method.preedit.cursor
                      && original.method.preedit.highlightRanges == ours.method.preedit.highlightRanges);
            up += original.method.m_visible;
        }
    }
    printf("%d checks of 24 days and %d of 400000 events by chance, with the keyboard up after %d of them: %d differ\n", days, checks - days, up, differences);
    printTimesHeader();
    printTimes("a word with a selection", RUN(Original){}.typing(), RUN(Ours){}.typing());
    printTimes("into a text field and out again", RUN(Original){}.tapping(), RUN(Ours){}.tapping());
    return differences != 0;
}
