// Stand-ins for everything around the input filters: they say what `facts` says and write down what they are told to do.
// filters.cpp includes this twice, once around KWin's original code and once around ours.
class Window;
struct SurfaceInterface;
struct QMetaObject
{
    struct Connection
    {
        bool there = false;
        operator bool() const { return there; }
    };
};
struct SeatInterface;
struct Display;
struct AbstractDataSource;
struct DragAndDropIcon;
struct QObject
{
    QObject(void * = nullptr) {}
    virtual ~QObject() = default;
    void destroyed() {}
    template<typename Sender, typename... Rest> static QMetaObject::Connection connect(const Sender &sender, Rest &&...) { return did("connect", sender), QMetaObject::Connection{true}; }
    template<typename Receiver, typename Slot> static QMetaObject::Connection connect(SeatInterface *, void (SeatInterface::*signal)(), Receiver *, Slot slot);
    template<typename Receiver, typename Slot> static QMetaObject::Connection connect(SeatInterface *, void (SeatInterface::*)(AbstractDataSource *, SurfaceInterface *, quint32, DragAndDropIcon *), Receiver *, Slot) { return {}; }
    template<typename... Rest> static void disconnect(Rest &&...) { did("disconnect"); }
};
template<typename T> struct QPointer
{
    T *to = nullptr;
    QPointer(T *to = nullptr) : to(to) {}
    T *data() const { return to; }
    operator T *() const { return to; }
    T *operator->() const { return to; }
};

namespace KDecoration3
{
struct Decoration
{
    int number;
    Qt::WindowFrameSection sectionUnderMouse() const { return facts.windows[number].section; }
};
}
namespace Decoration
{
struct DecoratedWindowImpl : QObject
{
    int number;
    KDecoration3::Decoration deco;
    Window *window() const;
    KDecoration3::Decoration *decoration() { return &deco; }
    void destroyed() {}
};
}
struct SurfaceInterface
{
    int number;
    int client() const { return number; }
    std::pair<SurfaceInterface *, QPointF> mapToInputSurface(const QPointF &at) { return {this, at}; }
    QPointF mapToMainSurface(const QPointF &at) const { return at; }
    SurfaceInterface *mainSurface() { return this; }
};

struct QElapsedTimer
{
    qint64 since = -1;
    bool isValid() const { return since >= 0; }
    void start() { since = facts.now; }
    void invalidate() { since = -1; }
    qint64 elapsed() const { return facts.now - since; }
};
struct QTimer : QObject
{
    bool active = false;
    void timeout() {}
    void setSingleShot(bool) {}
    void setInterval(int time) { did("interval", time); }
    void start() { active = true, did("timer starts"); }
    void stop() { active = false, did("timer stops"); }
    bool isActive() const { return active; }
};
struct QWindow
{
    int number;
    QPoint position() const { return facts.windows[number].frame.topLeft().toPoint(); }
};
struct QPointingDevice
{
    enum class PointerType { Finger, Pen };
    template<typename... T> explicit QPointingDevice(T &&...) {}
};
struct QWindowSystemInterface
{
    using TouchPoint = ::Finger;
    static void registerInputDevice(QPointingDevice *) {}
    static void handleMouseEvent(QWindow *window, const QPointF &local, const QPointF &global, Qt::MouseButtons buttons, Qt::MouseButton button, QEvent::Type type, Qt::KeyboardModifiers modifiers)
    {
        did("mouse for Qt", window, local, global, buttons, button, type, modifiers);
    }
    static void handleWheelEvent(QWindow *window, quint64 time, const QPointF &local, const QPointF &global, QPoint pixels, QPoint angle, Qt::KeyboardModifiers modifiers, Qt::ScrollPhase, Qt::MouseEventSource, bool inverted)
    {
        did("wheel for Qt", window, time, local, global, pixels, angle, modifiers, inverted);
    }
    static void handleTouchEvent(QWindow *window, QPointingDevice *, const QList<TouchPoint> &points, Qt::KeyboardModifiers modifiers)
    {
        did("touch for Qt", window, modifiers);
        for (const TouchPoint &point : points) {
            did("touch point", point.id, point.area.center(), point.pressure, point.state);
        }
    }
    static void handleTouchCancelEvent(QWindow *, QPointingDevice *) { did("touch cancelled for Qt"); }
    static void handleTabletEnterLeaveProximityEvent(QWindow *, QPointingDevice *, bool in) { did("tablet near for Qt", in); }
    template<typename... T> static void handleTabletEvent(QWindow *window, quint64 time, QPointingDevice *, T... rest) { did("tablet for Qt", window, time, rest...); }
    static void handleFocusWindowChanged(QWindow *window) { did("focus for Qt", window); }
    template<typename... T> static void handleExtendedKeyEvent(QWindow *window, QEvent::Type type, int key, Qt::KeyboardModifiers modifiers, T...) { did("key for Qt", window, type, key, modifiers); }
};
struct QStyleHints
{
    int mouseDoubleClickInterval() const { return 400; }
};
static QWindow theWindows[COUNT];
struct QGuiApplication
{
    static QStyleHints *styleHints()
    {
        static QStyleHints hints;
        return &hints;
    }
    static QWindow *focusWindow() { return facts.qtFocus < 0 ? nullptr : &theWindows[facts.qtFocus]; }
};
struct QCoreApplication
{
    static QCoreApplication *instance() { return nullptr; }
    template<typename T> static bool sendEvent(T *to, QEvent *event)
    {
        did("event", to, event->type());
        if (const auto mouse = dynamic_cast<QMouseEvent *>(event)) {
            did("mouse", mouse->position(), mouse->globalPosition(), mouse->button(), mouse->buttons(), mouse->modifiers(), mouse->timestamp());
        } else if (const auto hover = dynamic_cast<QHoverEvent *>(event)) {
            did("hover", hover->position(), hover->oldPosF());
        } else if (const auto wheel = dynamic_cast<QWheelEvent *>(event)) {
            did("wheel", wheel->position(), wheel->globalPosition(), wheel->angleDelta(), wheel->buttons(), wheel->modifiers());
        } else if (const auto key = dynamic_cast<QKeyEvent *>(event)) {
            did("key", key->key(), key->modifiers(), key->isAutoRepeat());
        }
        event->setAccepted(facts.accepts);
        return true;
    }
};

struct Options
{
#include "filters-options.inc"
    bool isClickRaise() const { return facts.clickRaise; }
    bool doubleClickBorderToMaximize() const { return facts.borderMaximizes; }
    WindowOperation operationTitlebarDblClick() const { return WindowOperation(facts.titlebarTwice); }
    MouseCommand operationTitlebarMouseWheel(double delta) const { return MouseCommand(delta < 0 ? facts.commands[0] : facts.commands[1]); }
    MouseCommand operationWindowMouseWheel(double delta) const { return MouseCommand(delta < 0 ? facts.commands[2] : facts.commands[3]); }
#define COMMAND(name, number) MouseCommand name() const { return MouseCommand(facts.commands[number]); }
    COMMAND(commandActiveTitlebar1, 4) COMMAND(commandActiveTitlebar2, 5) COMMAND(commandActiveTitlebar3, 6)
    COMMAND(commandInactiveTitlebar1, 7) COMMAND(commandInactiveTitlebar2, 8) COMMAND(commandInactiveTitlebar3, 9)
    COMMAND(commandWindow1, 10) COMMAND(commandWindow2, 11) COMMAND(commandWindow3, 12) COMMAND(commandWindowWheel, 13)
    COMMAND(commandAll1, 14) COMMAND(commandAll2, 15) COMMAND(commandAll3, 16)
#undef COMMAND
    Qt::KeyboardModifier commandAllModifier() const { return facts.meta ? Qt::MetaModifier : Qt::AltModifier; }
};
static Options theOptions, *options = &theOptions;

struct Rules
{
    bool checkAcceptFocus(bool focus) const { return focus; }
};
class Window : public QObject
{
public:
    int number = 0;
    SurfaceInterface own;
    Decoration::DecoratedWindowImpl frame;
    struct
    {
        QElapsedTimer doubleClickTimer;
    } m_decoration;
    const WindowFacts &it() const { return facts.windows[number]; }

    enum class SameApplicationCheck { RelaxedForActive };
    static bool belongToSameApplication(const Window *a, const Window *b) { return a->it().application == b->it().application; }
    bool isDeleted() const { return it().deleted; }
    bool isClient() const { return it().client; }
    bool isInternal() const { return it().kind == 2; }
    bool isMinimized() const { return it().minimized; }
    bool isHidden() const { return it().hidden; }
    bool isHiddenByShowDesktop() const { return it().desktopShown; }
    bool isOnCurrentDesktop() const { return it().onDesktop; }
    bool isOnCurrentActivity() const { return it().onActivity; }
    bool readyForPainting() const { return it().ready; }
    bool isLockScreen() const { return it().lockScreen; }
    bool isInputMethod() const { return it().inputMethod; }
    bool isLockScreenOverlay() const { return it().overlay; }
    bool hasPopupGrab() const { return it().popup; }
    bool isDecorated() const { return it().decorated; }
    bool isActive() const { return facts.active == number; }
    bool isMostRecentlyRaised() const { return it().recent; }
    bool isMovableAcrossScreens() const { return it().movable; }
    bool acceptsFocus() const { return it().focusable; }
    bool wantsInput() const { return it().wantsInput; }
    bool isInteractiveMove() const { return it().pulled == 1; }
    bool isInteractiveResize() const { return it().pulled == 2; }
    bool keepAbove() const { return it().recent; }
    const Rules *rules() const
    {
        static Rules rules;
        return &rules;
    }
    SurfaceInterface *surface() { return it().surface ? &own : nullptr; }
    KDecoration3::Decoration *decoration() const { return const_cast<KDecoration3::Decoration *>(&frame.deco); }
    Decoration::DecoratedWindowImpl *decoratedWindow() { return it().decorated ? &frame : nullptr; }
    Qt::Edge titlebarPosition() const { return Qt::Edge(facts.titlebar); }
    RectF bufferGeometry() const { return it().inside; }
    RectF clientGeometry() const { return it().inside; }
    QPointF pos() const { return it().frame.topLeft(); }
    double width() const { return it().frame.width(); }
    double height() const { return it().frame.height(); }
    QPointF mapToLocal(const QPointF &at) const { return at - it().inside.topLeft(); }
    bool hitTest(const QPointF &at) const { return it().frame.contains(at); }
    QMatrix4x4 inputTransformation() const { return QMatrix4x4(); }
    int mouseGravity() const { return int(it().section); }

    void closed() {}
    void surfaceChanged() {}
    void bufferGeometryChanged() {}
    void readyForPaintingChanged() {}
    void popupDone() { did("popup closes", this); }
    void pointerEnterEvent(const QPointF &at) { did("enter", this, at); }
    void pointerLeaveEvent() { did("leave", this); }
    void setLastUsageSerial(int serial) { did("used", this, serial); }
    void setKeepAbove(bool above) { did("above", this, above); }
    void move(const QPointF &to) { did("move", this, to); }
    void endInteractiveMoveResize() { did("pulling ends", this), facts.moved = -1; }
    void updateInteractiveMoveResize(const QPointF &to, Qt::KeyboardModifiers modifiers) { did("pulled", this, to, modifiers); }
    void keyPressEvent(QKeyCombination key) { did("key while pulled", this, key.toCombined()), facts.windows[number].pulled = facts.stays; }
    void processDecorationMove(const QPointF &local, const QPointF &global) { did("over the frame", this, local, global); }
    void processDecorationButtonRelease(Qt::MouseButton button) { did("frame let go", this, button); }
    void setInteractiveMoveResizeGravity(int gravity) { did("gravity", this, gravity); }
    void setInteractiveMoveResizePointerButtonDown(bool down) { did("button down", this, down); }
    void setInteractiveMoveResizeAnchor(const QPointF &at) { did("anchor", this, at); }
    void setInteractiveMoveResizeModifiers(Qt::KeyboardModifiers modifiers) { did("modifiers", this, modifiers); }
    void setInteractiveMoveOffset(const QPointF &at) { did("offset", this, at); }
    void setUnrestrictedInteractiveMoveResize(bool set) { did("unrestricted", this, set); }
    void startDelayedInteractiveMoveResize() { did("pulling starts later", this); }
    void updateInteractiveMoveResizeCursor() { did("cursor", this); }
    void dontInteractiveMoveResize() { did("no pulling", this); }
    void performMouseReleaseCommand(Options::MouseCommand command, const QPointF &at) { did("release command", this, command, at); }
    bool performMousePressCommand(Options::MouseCommand command, const QPointF &at)
    {
        const bool consumes = mousePressCommandConsumesEvent(command);
        did("command", this, command, at);
        return consumes;
    }

    std::optional<Options::MouseCommand> getMousePressCommand(Qt::MouseButton button) const;
    std::optional<Options::MouseCommand> getMouseReleaseCommand(Qt::MouseButton button) const;
    std::optional<Options::MouseCommand> getWheelCommand(Qt::Orientation orientation) const;
    bool mousePressCommandConsumesEvent(Options::MouseCommand command) const;
    bool titlebarPositionUnderMouse() const;
    bool processDecorationButtonPress(const QPointF &localPos, const QPointF &globalPos, Qt::MouseButton button, bool ignoreMenu = false);
};
struct InternalWindow : Window
{
    QWindow *handle() const { return it().handle ? &theWindows[number] : nullptr; }
};
struct WaylandWindow : Window
{
};
struct X11Window : Window
{
};
template<typename T> T qobject_cast(Window *window) { return dynamic_cast<T>(window); }

// Every window three times, because what it is changes from one round to the next.
static InternalWindow internalWindows[COUNT];
static WaylandWindow waylandWindows[COUNT];
static X11Window x11Windows[COUNT];
static Window *windowOf(int number)
{
    if (number < 0) {
        return nullptr;
    }
    const int kind = facts.windows[number].kind;
    return kind == 2 ? static_cast<Window *>(&internalWindows[number]) : kind == 1 ? static_cast<Window *>(&x11Windows[number]) : &waylandWindows[number];
}
Window *Decoration::DecoratedWindowImpl::window() const { return windowOf(number); }

struct AbstractDataSource : QObject
{
    void setKeyboardModifiers(Qt::KeyboardModifiers modifiers) { did("drag modifiers", modifiers); }
    void dndCancelled() {}
};
struct XdgToplevelInterface
{
    SurfaceInterface *surface() const { return &windowOf(facts.dragged)->own; }
};
struct XdgToplevelDragV1Interface : QObject
{
    XdgToplevelInterface top;
    void toplevelChanged() {}
    XdgToplevelInterface *toplevel() { return facts.dragged < 0 ? nullptr : &top; }
    QPointF offset() const { return QPointF(7, 3); }
};
struct AbstractDropHandler
{
    int number = 50;
};
struct TouchPoint
{
    int id;
    QPointF position;
    void setSurfacePosition(const QPointF &) {}
};
struct SeatInterface : QObject
{
    std::function<void()> started, ended;
    AbstractDataSource source;
    XdgToplevelDragV1Interface toplevelDrag;
    AbstractDropHandler handler;
    TouchPoint point;
    void dragRequested(AbstractDataSource *, SurfaceInterface *, quint32, DragAndDropIcon *) {}
    void dragStarted() {}
    void dragEnded() { std::abort(); }
    bool isDrag() const { return facts.drag != 0; }
    bool isDragPointer() const { return facts.drag == 1; }
    bool isDragTouch() const { return facts.drag == 2; }
    bool isDragTablet() const { return facts.drag == 3; }
    bool isTouchSequence() const { return facts.touching; }
    bool hasImplicitPointerGrab(quint32) const { return false; }
    template<typename... T> bool startPointerDrag(T &&...) { return false; }
    template<typename... T> bool startTouchDrag(T &&...) { return false; }
    template<typename... T> bool startTabletDrag(T &&...) { return false; }
    QPointF pointerPos() const { return QPointF(); }
    AbstractDataSource *dragSource() { return &source; }
    XdgToplevelDragV1Interface *xdgTopleveldrag() { return facts.windowDrag ? &toplevelDrag : nullptr; }
    std::optional<quint32> dragSerial() const { return 5; }
    Display *display();
    bool hasTouch() const { return true; }
    SurfaceInterface *dragSurface() const { return facts.dragOver < 0 ? nullptr : &windowOf(facts.dragOver)->own; }
    TouchPoint *touchPointByImplicitGrabSerial(quint32)
    {
        point.id = facts.finger;
        return facts.finger < 0 ? nullptr : &point;
    }
    AbstractDropHandler *dropHandlerForSurface(SurfaceInterface *) { return facts.accepts ? &handler : nullptr; }
    SurfaceInterface *focusedPointerSurface() const { return facts.pointerFocus < 0 ? nullptr : &windowOf(facts.pointerFocus)->own; }
    SurfaceInterface *focusedKeyboardSurface() const { return facts.keyboardFocus < 0 ? nullptr : &windowOf(facts.keyboardFocus)->own; }
    void setDragTarget(AbstractDropHandler *drop, SurfaceInterface *surface, const QPointF &at, const QMatrix4x4 &) { did("drag target", drop, surface, at), facts.dragOver = surface ? surface->number : -1; }
    void notifyDragMotion(const QPointF &at) { did("drag motion", at); }
    void endDrag() { did("drag ends"), facts.drag = 0, ended(); }
    void cancelDrag() { did("drag cancelled"), facts.drag = 0, ended(); }
    void setTimestamp(std::chrono::microseconds time) { did("time", time.count()); }
    void setFocusedKeyboardSurface(SurfaceInterface *surface, const QList<uint32_t> &keys = {}) { did("keyboard goes to", surface, keys.size()), facts.keyboardFocus = surface ? surface->number : -1; }
    void notifyPointerMotion(const QPointF &at) { did("pointer motion", at); }
    void notifyPointerButton(quint32 button, PointerButtonState state) { did("pointer button", button, state); }
    void notifyPointerAxis(Qt::Orientation orientation, double delta, int v120, PointerAxisSource source, bool inverted) { did("pointer axis", orientation, delta, v120, source, inverted); }
    void notifyPointerFrame() { did("pointer frame"); }
    void notifyKeyboardKey(quint32 key, KeyboardKeyState state, quint32 serial) { did("key", key, state, serial); }
    TouchPoint *notifyTouchDown(SurfaceInterface *surface, const QPointF &corner, int id, const QPointF &at) { return did("touch down", surface, corner, id, at), nullptr; }
    void notifyTouchMotion(int id, const QPointF &at) { did("touch motion", id, at); }
    void notifyTouchUp(int id) { did("touch up", id); }
    void notifyTouchCancel() { did("touch cancel"); }
};
template<typename Receiver, typename Slot> QMetaObject::Connection QObject::connect(SeatInterface *seat, void (SeatInterface::*signal)(), Receiver *, Slot slot)
{
    (signal == &SeatInterface::dragEnded ? seat->ended : seat->started) = slot;
    return {true};
}
struct TabletTool
{
    int number = 60;
    InputDeviceTabletTool *device() const { return facts.tool; }
};
using TabletToolV2Interface = TabletTool;
struct Display
{
    int serial() const { return 11; }
    int nextSerial() const { return 12; }
};
struct WaylandServer
{
    SeatInterface theSeat;
    Display theDisplay;
    TabletTool tool;
    bool isScreenLocked() const { return facts.locked; }
    bool isKeyboardShortcutsInhibited() const { return facts.inhibited; }
    SeatInterface *seat() { return &theSeat; }
    Display *display() { return &theDisplay; }
    Window *findWindow(SurfaceInterface *surface) const { return facts.unknownSurface ? nullptr : windowOf(surface->number); }
    // The manager and the seat of the tablets
    WaylandServer *tabletManagerV2() { return this; }
    WaylandServer *seat(SeatInterface *) { return this; }
    bool hasImplicitGrab(quint32) const { return false; }
    TabletTool *toolByImplicitGrabSerial(quint32) { return facts.finger < 0 ? nullptr : &tool; }
};
static WaylandServer theServer;
static WaylandServer *waylandServer() { return &theServer; }
Display *SeatInterface::display() { return &theServer.theDisplay; }

struct ScreenLocker
{
    struct Locker
    {
        int number = 70;
        static Locker *self()
        {
            static Locker locker;
            return &locker;
        }
        void userActivity() { did("activity"); }
    };
};
struct Effects
{
#define TAKES(name) template<typename... T> bool name(T &&...) { return did(#name), facts.effectTakes; }
    TAKES(pointerMotion) TAKES(pointerButton) TAKES(pointerAxis) TAKES(touchDown) TAKES(touchMotion) TAKES(touchUp) TAKES(tabletToolProximityEvent) TAKES(tabletToolAxisEvent)
    TAKES(tabletToolTipEvent) TAKES(tabletToolButtonEvent) TAKES(tabletPadButtonEvent) TAKES(tabletPadStripEvent) TAKES(tabletPadRingEvent) TAKES(tabletPadDialEvent)
#undef TAKES
    void touchCancel() { did("effects: touch cancel"); }
    bool hasKeyboardGrab() const { return facts.effectKeys; }
    bool isMouseInterception() const { return facts.effectMouse; }
    void grabbedKeyboardEvent(QKeyEvent *event) { did("effects: key", event->key(), event->type(), event->isAutoRepeat()); }
};
static Effects theEffects, *effects;

struct TabBox
{
    bool isGrabbed() const { return facts.switching; }
    template<typename T> bool pointerMotion(T *) { return did("switcher: motion"), facts.effectTakes; }
    template<typename T> bool pointerButton(T *) { return did("switcher: button"), facts.effectTakes; }
    template<typename T> bool pointerAxis(T *) { return did("switcher: axis"), facts.effectTakes; }
    void keyPress(const KeyboardKeyEvent &event) { did("switcher: key", event.key); }
    void modifiersReleased() { did("switcher: modifiers"), facts.switching = facts.stays; }
};
struct LogicalOutput
{
    QSize orientateSize(const QSize &size) const { return size; }
    QSize physicalSize() const { return facts.millimeters; }
    Rect geometry() const { return facts.screen; }
};
struct ScreenEdges
{
    ScreenEdges *gestureRecognizer() { return this; }
    void handlePointerMotion(const QPointF &at, std::chrono::microseconds) { did("edges: motion", at); }
    template<typename... T> bool touchDown(T...) { return false; }
    template<typename... T> bool touchMotion(T...) { return false; }
    bool touchUp(int) { return false; }
    void touchCancel() { did("edges: touch cancel"); }
};
struct Workspace : QObject
{
    QList<Window *> stack;
    TabBox box;
    LogicalOutput output;
    ScreenEdges edges;
    static Workspace *self();
    void windowAdded() {}
    void windowActivated() {}
    ScreenEdges *screenEdges() { return &edges; }
    const QList<Window *> &stackingOrder() const { return stack; }
    Window *activeWindow() const { return windowOf(facts.active); }
    Window *moveResizeWindow() const { return windowOf(facts.moved); }
    TabBox *tabbox() { return &box; }
    LogicalOutput *outputAt(const QPointF &) { return &output; }
    bool globalShortcutsDisabled() const { return facts.shortcutsOff; }
    void activateWindow(Window *window) { did("activate", window); }
    void raiseWindow(Window *window) { did("raise", window); }
    void requestFocus(Window *window) { did("request focus", window); }
    void setActiveOutput(const QPointF &at) { did("active screen", at); }
    void updateFocusMousePosition(const QPointF &at) { did("pointer for the focus", at); }
    void performWindowOperation(Window *window, Options::WindowOperation operation) { did("operation", window, operation); }
};
static Workspace theWorkspace;
Workspace *Workspace::self() { return &theWorkspace; }
static Workspace *workspace() { return &theWorkspace; }

struct Xwayland
{
    AbstractDropHandler handler{51};
    AbstractDropHandler *xwlDropHandler() { return &handler; }
    bool dragMoveFilter(Window *window, const QPointF &at) { return did("xwayland: drag", window, at), facts.effectTakes; }
};
struct InputMethod
{
    InputMethod *keyboardGrab() { return facts.methodGrab ? this : nullptr; }
    void sendKey(int, qint64 time, quint32 key, KeyboardKeyState state) { did("input method: key", time, key, state); }
    void commitPendingText() { did("input method: commit"); }
    Window *activeWindow() const { return windowOf(facts.active); }
};
struct Session
{
    QString seat() const { return QString(); }
};
struct Application
{
    Xwayland x;
    InputMethod method;
    Session theSession;
    Session *session() { return &theSession; }
    Xwayland *xwayland() { return facts.xwayland ? &x : nullptr; }
    InputMethod *inputMethod() { return facts.method ? &method : nullptr; }
};
static Application theApplication;
static Application *kwinApp() { return &theApplication; }

struct GlobalShortcutsManager : QObject
{
    bool processPointerPressed(Qt::KeyboardModifiers modifiers, Qt::MouseButtons buttons) { return did("shortcut: pointer", modifiers, buttons), facts.shortcut; }
    bool processAxis(Qt::KeyboardModifiers modifiers, PointerAxisDirection direction, double steps) { return did("shortcut: axis", modifiers, direction, steps), facts.shortcut; }
    bool processKey(Qt::KeyboardModifiers modifiers, int key, KeyboardKeyState state) { return did("shortcut: key", modifiers, key, state), facts.shortcut; }
    void processSwipeStart(DeviceType device, uint32_t fingers) { did("swipe starts", device, fingers); }
    void processSwipeUpdate(DeviceType device, const QPointF &delta) { did("swipe", device, delta); }
    void processSwipeCancel(DeviceType device) { did("swipe cancelled", device); }
    void processSwipeEnd(DeviceType device) { did("swipe ends", device); }
    void processPinchStart(uint32_t fingers) { did("pinch starts", fingers); }
    void processPinchUpdate(double scale, double angle, const QPointF &delta) { did("pinch", scale, angle, delta); }
    void processPinchCancel() { did("pinch cancelled"); }
    void processPinchEnd() { did("pinch ends"); }
    void cancelModiferOnlySequence() { did("modifier alone cancelled"); }
};

namespace InputFilterOrder
{
#include "filters-order.inc"
}
struct InputEventSpy
{
    void touchDown(TouchDownEvent *) {}
    void touchMotion(TouchMotionEvent *) {}
    void touchUp(TouchUpEvent *) {}
};
class InputEventFilter;
class InputRedirection;
static InputRedirection *input();
#include "filters-handler.inc"

struct PointerInputRedirection : InputDeviceHandler
{
    QPointF m_pos;
    PointerInputRedirection() : InputDeviceHandler(nullptr) { setInited(true); }
    QPointF position() const override { return m_pos; }
    QPointF pos() const { return m_pos; }
    bool isConstrained() const { return facts.constrained; }
    bool areButtonsPressed() const { return facts.pressed; }
    void removeWindowSelectionCursor() { did("no cursor for selecting"); }
    bool focusUpdatesBlocked() override;
    void cleanupDecoration(Decoration::DecoratedWindowImpl *old, Decoration::DecoratedWindowImpl *now) override { did("pointer: frame", old, now); }
    void focusUpdate(Window *old, Window *now) override { did("pointer: focus", old, now), facts.pointerFocus = now ? now->number : -1; }
};
struct TabletInputRedirection : InputDeviceHandler
{
    QPointF m_pos;
    TabletInputRedirection() : InputDeviceHandler(nullptr) { setInited(true); }
    QPointF position() const override { return m_pos; }
    bool haveImplicitGrab() const { return facts.pressed; }
    bool focusUpdatesBlocked() override;
    void cleanupDecoration(Decoration::DecoratedWindowImpl *old, Decoration::DecoratedWindowImpl *now) override { did("tablet: frame", old, now); }
    void focusUpdate(Window *old, Window *now) override { did("tablet: focus", old, now); }
};
#include "filters-touch.inc"

struct KeyboardInputRedirection
{
    bool m_inited = true;
    QList<uint32_t> unfilteredKeys() const { return {1, 2}; }
    void addFilteredKey(quint32 key) { did("filtered key", key); }
    void update();
    Window *pickFocus() const;
};

class InputRedirection : public QObject
{
public:
    std::vector<InputEventFilter *> filters;
    PointerInputRedirection *thePointer;
    TabletInputRedirection *theTablet;
    TouchInputRedirection *theTouch;
    KeyboardInputRedirection theKeyboard;
    GlobalShortcutsManager theShortcuts;
    std::function<bool()> selecting;
    void uninstallInputEventFilter(InputEventFilter *) {}
    void keyboardModifiersChanged() {}
    PointerInputRedirection *pointer() { return thePointer; }
    TabletInputRedirection *tablet() { return theTablet; }
    TouchInputRedirection *touch() { return theTouch; }
    KeyboardInputRedirection *keyboard() { return &theKeyboard; }
    GlobalShortcutsManager *shortcuts() { return &theShortcuts; }
    Window *findToplevel(const QPointF &pos);
    Qt::KeyboardModifiers keyboardModifiers() const { return facts.modifiers; }
    Qt::KeyboardModifiers modifiersRelevantForGlobalShortcuts() const { return facts.modifiers; }
    QPointF globalPointer() const { return thePointer->m_pos; }
    bool supportsPointerWarping() const { return facts.warps; }
    void warpPointer(const QPointF &to) { did("warp", to); }
    bool isSelectingWindow() const { return selecting(); }
    void setLastInputHandler(void *) {}
    void setLastInteractionSerial(int serial) { did("interaction", serial); }
    void processSpies(auto method, const auto &...) {}
    void processFilters(auto method, const auto &...args)
    {
        for (size_t i = 0; i < filters.size(); ++i) {
            if ((filters[i]->*method)(args...)) {
                did("taken by", i);
                return;
            }
        }
        did("taken by nobody");
    }
};
static InputRedirection *theInput;
static InputRedirection *input() { return theInput; }

// The end of the chain, which only passes events on.
struct LastFilter : InputEventFilter
{
    LastFilter() : InputEventFilter(InputFilterOrder::Forward) {}
    bool touchCancel() override { return did("clients: touch cancel"), true; }
};
