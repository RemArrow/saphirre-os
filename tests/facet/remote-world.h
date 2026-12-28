// Stand-ins for everything of KWin's and D-Bus's that remote input needs, for both sides. See remote.cpp.
#pragma once
#include "remote.h"

#include <QHash>
#include <QKeyCombination>
#include <QKeySequence>
#include <QLoggingCategory>
#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QVariant>

#include <xkbcommon/xkbcommon-keysyms.h>
#include <xkbcommon/xkbcommon.h>

#undef KWIN_BUILD_X11
#define KWIN_BUILD_X11 0
#define EIS_HAVE_16 1
#define EIS_HAVE_GET_CLIENT_PID 1

Q_DECLARE_LOGGING_CATEGORY(KWIN_EIS)
Q_DECLARE_LOGGING_CATEGORY(KWIN_INPUTCAPTURE)

class QAction : public QObject
{
public:
    using QObject::QObject;
    void setText(const QString &text) { did("action", text); }
};
namespace KWin
{
using Rect = QRect;

struct QDBusConnection
{
    enum Option {
        ExportAllInvokables = 1,
        ExportAllSignals = 2,
    };
    static QDBusConnection sessionBus() { return {}; }
    bool registerObject(const QString &path, const QString &interface, QObject *, int options)
    {
        did("bus", path + u' ' + interface), did("bus options", options);
        return true;
    }
};
struct QDBusMessage
{
    QString service() const { return world.caller; }
};
struct QDBusContext
{
    QDBusMessage message() const { return {}; }
};
struct QDBusUnixFileDescriptor
{
    int number = -1;
};
struct QDBusObjectPath
{
    QString text;
    QString path() const { return text; }
};
template<typename T> void qDBusRegisterMetaType() {}

class QDBusServiceWatcher : public QObject
{
    Q_OBJECT
public:
    enum Mode {
        WatchForUnregistration,
    };
    QDBusServiceWatcher(QObject *parent) : QObject(parent) {}
    void setConnection(const QDBusConnection &) {}
    void setWatchMode(Mode) {}
    void addWatchedService(const QString &service) { did("watch", service); }
    void removeWatchedService(const QString &service) { did("don't watch", service); }
Q_SIGNALS:
    void serviceUnregistered(const QString &service);
};

struct KGlobalAccel
{
    static KGlobalAccel *self()
    {
        static KGlobalAccel accel;
        return &accel;
    }
    QList<QKeySequence> shortcut(const QAction *) const { return world.escape ? QList{QKeySequence(QKeyCombination::fromCombined(world.escape))} : QList<QKeySequence>(); }
    static bool setGlobalShortcut(QAction *, const QKeySequence &keys) { return did("shortcut", keys.toString()), true; }
};
inline QString i18nc(const char *, const char *text) { return QString::fromLatin1(text); }

// The keymap goes to other programs in a file that is only in memory
class RamFile
{
public:
    enum class Flag {
        SealWrite,
    };
    RamFile() = default;
    RamFile(const char *name, const void *data, int size, Flag) : text(static_cast<const char *>(data), size) { did("file", QString::fromLatin1(name)); }
    bool isValid() const { return !text.isEmpty(); }
    int fd() const { return text.back(); }
    int size() const { return text.size(); }

private:
    QByteArray text;
};

enum class PointerButtonState : quint32 {
    Released,
    Pressed,
};
enum class KeyboardKeyState : quint32 {
    Released,
    Pressed,
    Repeated,
};
enum class PointerAxis {
    Vertical,
    Horizontal,
};
enum class PointerAxisSource {
    Unknown,
    Wheel,
};

class InputDevice : public QObject
{
    Q_OBJECT
public:
    using QObject::QObject;
    virtual QString name() const = 0;
    virtual bool isEnabled() const = 0;
    virtual void setEnabled(bool enabled) = 0;
    virtual bool isKeyboard() const = 0;
    virtual bool isPointer() const = 0;
    virtual bool isTouchpad() const = 0;
    virtual bool isTouch() const = 0;
    virtual bool isTabletTool() const = 0;
    virtual bool isTabletPad() const = 0;
    virtual bool isTabletModeSwitch() const = 0;
    virtual bool isLidSwitch() const = 0;
Q_SIGNALS:
    void keyChanged(quint32 key, KeyboardKeyState, std::chrono::microseconds time, InputDevice *device);
    void pointerButtonChanged(quint32 button, PointerButtonState state, std::chrono::microseconds time, InputDevice *device);
    void pointerMotionAbsolute(const QPointF &position, std::chrono::microseconds time, InputDevice *device);
    void pointerMotion(const QPointF &delta, const QPointF &deltaNonAccelerated, std::chrono::microseconds time, InputDevice *device);
    void pointerAxisChanged(PointerAxis axis, qreal delta, qint32 deltaV120, PointerAxisSource source, bool inverted, bool autoscroll, std::chrono::microseconds time, InputDevice *device);
    void pointerFrame(InputDevice *device);
    void touchFrame(InputDevice *device);
    void touchCanceled(InputDevice *device);
    void touchDown(qint32 id, const QPointF &absolutePos, std::chrono::microseconds time, InputDevice *device);
    void touchUp(qint32 id, std::chrono::microseconds time, InputDevice *device);
    void touchMotion(qint32 id, const QPointF &absolutePos, std::chrono::microseconds time, InputDevice *device);
};
class InputBackend : public QObject
{
    Q_OBJECT
public:
    using QObject::QObject;
    virtual void initialize() {}
    virtual void updateScreens() {}
Q_SIGNALS:
    void deviceAdded(InputDevice *device);
    void deviceRemoved(InputDevice *device);
};

class Xkb : public QObject
{
    Q_OBJECT
public:
    struct KeyCode
    {
        xkb_keycode_t keyCode = 0;
        uint level = 0;
        xkb_mod_mask_t modifiers = 0;
    };
    struct ModifierState
    {
        xkb_mod_index_t depressed, latched, locked;
    };
    static constexpr uint scratchKeycode = 194;
    std::optional<KeyCode> keycodeFromKeysym(xkb_keysym_t symbol)
    {
        return symbol % 4 == 3 && symbol < 0xff00 ? std::nullopt : std::optional(KeyCode{symbol % 97 + 1, 0, symbol % 5});
    }
    xkb_state *state() const { return nullptr; }
    ModifierState modifierState() const { return {world.depressed, world.latched, world.locked}; }
    quint32 currentLayout() const { return world.layout; }
    QByteArray keymapContents() const { return world.keymap; }
    void updateModifiers(uint32_t depressed, uint32_t latched, uint32_t locked, uint32_t group)
    {
        did("modifiers", depressed, latched, locked, group);
        world.depressed = depressed, world.latched = latched, world.locked = locked, world.layout = group;
    }
    bool updateToKeymapForKeySym(xkb_keycode_t code, xkb_keysym_t symbol) { return did("own keymap", code, symbol), world.depressed = 0, world.scratchWorks; }
    void reconfigure() { did("usual keymap"); }
Q_SIGNALS:
    void modifierStateChanged();
};
class KeyboardLayout : public QObject
{
    Q_OBJECT
Q_SIGNALS:
    void layoutsReconfigured();
    void layoutChanged(uint index);
};
struct KeyboardInputRedirection
{
    Xkb keys;
    KeyboardLayout layout;
    Xkb *xkb() { return &keys; }
    KeyboardLayout *keyboardLayout() { return &layout; }
    QList<uint32_t> pressedKeys() const { return QList<uint32_t>(world.others.begin(), world.others.end()); }
};
struct PointerInputRedirection
{
    void warp(const QPointF &to) { did("warp", to.x(), to.y()); }
};

struct PointerMotionEvent
{
    QPointF position, delta;
};
struct PointerButtonEvent
{
    PointerButtonState state;
    quint32 nativeButton;
};
struct PointerAxisEvent
{
    qreal delta;
    qint32 deltaV120;
    Qt::Orientation orientation;
};
struct KeyboardKeyEvent
{
    KeyboardKeyState state;
    Qt::Key key;
    quint32 nativeScanCode;
    Qt::KeyboardModifiers modifiers;
    std::chrono::microseconds timestamp;
};
struct TouchDownEvent
{
    qint32 id;
    QPointF pos;
};
struct TouchMotionEvent : TouchDownEvent
{
};
struct TouchUpEvent
{
    qint32 id;
};
struct PointerPinchGestureBeginEvent
{
};
struct PointerPinchGestureUpdateEvent
{
};
struct PointerPinchGestureEndEvent
{
};
struct PointerPinchGestureCancelEvent
{
};
struct PointerSwipeGestureBeginEvent
{
};
struct PointerSwipeGestureUpdateEvent
{
};
struct PointerSwipeGestureEndEvent
{
};
struct PointerSwipeGestureCancelEvent
{
};
struct PointerHoldGestureBeginEvent
{
};
struct PointerHoldGestureEndEvent
{
};
struct PointerHoldGestureCancelEvent
{
};
struct InputFilterOrder
{
    enum Order {
        EisInput = 5,
    };
};
struct InputEventFilter
{
    InputEventFilter(InputFilterOrder::Order) {}
    virtual ~InputEventFilter() = default;
    virtual bool pointerMotion(PointerMotionEvent *) = 0;
    virtual bool pointerButton(PointerButtonEvent *) = 0;
    virtual bool pointerFrame() = 0;
    virtual bool pointerAxis(PointerAxisEvent *) = 0;
    virtual bool keyboardKey(KeyboardKeyEvent *) = 0;
    virtual bool touchDown(TouchDownEvent *) = 0;
    virtual bool touchMotion(TouchMotionEvent *) = 0;
    virtual bool touchUp(TouchUpEvent *) = 0;
    virtual bool touchCancel() = 0;
    virtual bool touchFrame() = 0;
    virtual bool pinchGestureBegin(PointerPinchGestureBeginEvent *) = 0;
    virtual bool pinchGestureUpdate(PointerPinchGestureUpdateEvent *) = 0;
    virtual bool pinchGestureEnd(PointerPinchGestureEndEvent *) = 0;
    virtual bool pinchGestureCancelled(PointerPinchGestureCancelEvent *) = 0;
    virtual bool swipeGestureBegin(PointerSwipeGestureBeginEvent *) = 0;
    virtual bool swipeGestureUpdate(PointerSwipeGestureUpdateEvent *) = 0;
    virtual bool swipeGestureEnd(PointerSwipeGestureEndEvent *) = 0;
    virtual bool swipeGestureCancelled(PointerSwipeGestureCancelEvent *) = 0;
    virtual bool holdGestureBegin(PointerHoldGestureBeginEvent *) = 0;
    virtual bool holdGestureEnd(PointerHoldGestureEndEvent *) = 0;
    virtual bool holdGestureCancelled(PointerHoldGestureCancelEvent *) = 0;
};
struct InputEventSpy
{
    virtual ~InputEventSpy() = default;
    virtual void pointerMotion(PointerMotionEvent *) {}
    virtual void keyboardKey(KeyboardKeyEvent *) {}
};
struct InputRedirection
{
    KeyboardInputRedirection keys;
    PointerInputRedirection mouse;
    QList<InputEventFilter *> filters;
    QList<InputEventSpy *> spies;
    KeyboardInputRedirection *keyboard() { return &keys; }
    PointerInputRedirection *pointer() { return &mouse; }
    void installInputEventFilter(InputEventFilter *filter) { did("filter"), filters.append(filter); }
    void uninstallInputEventFilter(InputEventFilter *filter) { did("no filter"), filters.removeOne(filter); }
    void installInputEventSpy(InputEventSpy *spy) { did("spy"), spies.append(spy); }
    void uninstallInputEventSpy(InputEventSpy *spy) { did("no spy"), spies.removeOne(spy); }
};
inline InputRedirection *theInput = nullptr;
inline InputRedirection *input() { return theInput; }

struct Cursors
{
    static Cursors *self()
    {
        static Cursors cursors;
        return &cursors;
    }
    void hideCursor() { did("hide"); }
    void showCursor() { did("show"); }
};
struct LogicalOutput
{
    Screen screen;
    Rect geometry() const { return screen.place; }
    double scale() const { return screen.scale; }
    QString name() const { return screen.name; }
};
struct Workspace
{
    QList<LogicalOutput *> outputs() const
    {
        static std::vector<LogicalOutput> all;
        all.clear();
        for (const Screen &screen : world.screens) {
            all.push_back({screen});
        }
        QList<LogicalOutput *> list;
        for (LogicalOutput &output : all) {
            list.push_back(&output);
        }
        return list;
    }
};
inline Workspace *workspace()
{
    static Workspace workspace;
    return &workspace;
}
struct InputMethod
{
    void sendText(const QString &text) { did("text", text); }
};
struct Application
{
    InputMethod method;
    InputMethod *inputMethod() { return &method; }
};
inline Application *kwinApp()
{
    static Application application;
    return &application;
}
}
