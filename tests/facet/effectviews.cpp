// Compares what KWin's original effects do when they are switched on and off by gestures, touched and clicked with what ours
// do, and where they put their pictures. Qt's windows and the rest of KWin are made up and write down what they are told.
// Ours corrects these mistakes of the original, and they aren't compared:
// - When an effect lets go of the pointer while it is told about it, the original reads behind the end of its list. Ours tells
//   each of the others once.
// - When a window can't be drawn into its picture, the original throws the picture away but goes on drawing to it.
// - A view that should be an image crashes if Qt draws with OpenGL.
// - Whether animations need the whole screen again was never set before the first one.
// - Each movement of a pen above a quick effect lost some memory.
#include "opengl.h"

#include "core/region.h"
#include "effect/effecttogglablestate.h"
#include "facet/animate.h"
#include "facet/effectview.h"
#include "facet/screen.h"

#include <private/qeventpoint_p.h>

namespace KWin
{

static std::string text(const QPointF &point) { return std::to_string(point.x()) + "," + std::to_string(point.y()); }
static std::string text(const Rect &rect) { return std::to_string(rect.left()) + "," + std::to_string(rect.top()) + "," + std::to_string(rect.right()) + "," + std::to_string(rect.bottom()); }

// What a side made of the gestures it asked for
struct Gesture
{
    QAction *action;
    std::function<void(qreal)> progress;
    std::function<void(ElectricBorder, const QPointF &, const LogicalOutput *)> pull;
    ElectricBorder border;
};
struct World
{
    Effect *whole = nullptr;
    bool isLocked = false;
    double factor = 1;
    std::vector<Gesture> gestures;

    bool isScreenLocked() const { return isLocked; }
    bool hasActiveFullScreenEffect() const { return whole; }
    Effect *activeFullScreenEffect() const { return whole; }
    double animationTimeFactor() const { return factor; }
    void add(const char *name, int way, uint fingers, QAction *action, const std::function<void(qreal)> &progress)
    {
        told(name, way, fingers);
        gestures.push_back({action, progress, {}, {}});
    }
    void registerTouchpadPinchShortcut(PinchDirection way, uint fingers, QAction *action, const std::function<void(qreal)> &progress) { add("pinch", int(way), fingers, action, progress); }
    void registerTouchpadSwipeShortcut(SwipeDirection way, uint fingers, QAction *action, const std::function<void(qreal)> &progress) { add("swipe", int(way), fingers, action, progress); }
    void registerTouchscreenSwipeShortcut(SwipeDirection way, uint fingers, QAction *action, const std::function<void(qreal)> &progress) { add("touch", int(way), fingers, action, progress); }
    void registerRealtimeTouchBorder(ElectricBorder border, QAction *action, const auto &pull)
    {
        told("border", border);
        gestures.push_back({action, {}, pull, border});
    }
    void unregisterTouchBorder(ElectricBorder border, QAction *)
    {
        told("no border", border);
        std::erase_if(gestures, [border](const Gesture &gesture) { return gesture.pull && gesture.border == border; });
    }
};
static World *effects = nullptr;

struct InputDevice
{
    bool touchpad;
    bool isTouchpad() const { return touchpad; }
};
struct InputDeviceTabletTool
{
    quint64 uniqueId() const { return 5; }
};
enum class PointerButtonState { Released, Pressed };
enum class PointerAxisSource { Unknown };
#include "effectviews-events.inc"

static std::string text(const auto &event) { return text(event.position) + " " + std::to_string(event.buttons.toInt()) + " " + std::to_string(event.modifiers.toInt()) + " " + std::to_string(event.timestamp.count()); }

struct QQuickWindow
{
    QPointF mapFromGlobal(const QPointF &at) const { return at - QPointF(100, 50.5); }
    QPoint mapFromGlobal(const QPoint &at) const { return at - QPoint(100, 50); }
};
struct QTimer
{
    void start() { told("timer"); }
    void stop() { told("no timer"); }
};
struct Item
{
    void scheduleFrame() { told("frame"); }
};
struct QQuickRenderControl { };
struct EglSwapchain { };
struct EglSwapchainSlot { };
struct ImageItem { };
struct SurfaceItem { };
struct GLTexture { };
struct DrmDevice { };
struct FormatModifierMap { };
struct QGuiApplication
{
    int mouseDoubleClickInterval() const { return 400; }
    static const QGuiApplication *styleHints()
    {
        static const QGuiApplication hints;
        return &hints;
    }
};
struct QCoreApplication
{
    static void sendEvent(QQuickWindow *, QEvent *event)
    {
        const auto *input = static_cast<QPointerEvent *>(event);
        told("event", event->type(), event->isAccepted(), input->timestamp(), input->modifiers().toInt(), input->device()->name().toStdString());
        if (const auto *mouse = dynamic_cast<QMouseEvent *>(event)) {
            told("mouse", text(mouse->position()), text(mouse->globalPosition()), mouse->button(), mouse->buttons().toInt());
        }
        for (const QEventPoint &point : input->points()) {
            told("point", point.id(), point.state(), text(point.position()), text(point.scenePosition()), text(point.globalPosition()), text(point.globalLastPosition()));
        }
        event->setAccepted(card->lucky(2));
    }
};

struct QuickSceneView
{
    int number;
    Rect place;
    Rect geometry() const { return place; }
    void forwardPointerMotionEvent(PointerMotionEvent *event) { told("motion", number, text(*event), event->warp); }
    void forwardPointerButtonEvent(PointerButtonEvent *event) { told("button", number, text(*event), event->state, event->button); }
    void forwardPointerAxisEvent(PointerAxisEvent *event) { told("axis", number, text(*event), event->delta); }
    bool forwardTouchDown(qint32 id, const QPointF &at, std::chrono::microseconds time) { return told("down", number, id, text(at), time.count()), card->lucky(2); }
    bool forwardTouchMotion(qint32 id, const QPointF &at, std::chrono::microseconds time) { return told("move", number, id, text(at), time.count()), card->lucky(2); }
    bool forwardTouchUp(qint32 id, std::chrono::microseconds time) { return told("up", number, id, time.count()), card->lucky(2); }
    void forwardTouchCancel() { told("cancel", number); }
};
template<typename T> using QPointer = T *;

struct Effect : Thing
{
    int number = 0;
    bool says(const char *name, auto... values) const { return told(name, number, values...), card->lucky(6); }
    void pointerMotion(PointerMotionEvent *) { says("motion to"); }
    void pointerButton(PointerButtonEvent *) { says("button to"); }
    void pointerAxis(PointerAxisEvent *) { says("axis to"); }
    bool touchDown(qint32 id, const QPointF &at, std::chrono::microseconds time) { return says("down to", id, text(at), time.count()); }
    bool touchMotion(qint32 id, const QPointF &at, std::chrono::microseconds time) { return says("move to", id, text(at), time.count()); }
    bool touchUp(qint32 id, std::chrono::microseconds time) { return says("up to", id, time.count()); }
    bool tabletToolProximity(TabletToolProximityEvent *) { return says("near to"); }
    bool tabletToolAxis(TabletToolAxisEvent *) { return says("pen to"); }
    bool tabletToolTip(TabletToolTipEvent *) { return says("tip to"); }
    bool tabletToolButtonEvent(uint button, bool pressed, quint64 tool) { return says("tool to", button, pressed, tool); }
    bool tabletPadButtonEvent(uint button, bool pressed, void *device) { return says("pad to", button, pressed, device); }
    bool tabletPadStripEvent(int number, qreal position, bool isFinger, void *device) { return says("strip to", number, position, isFinger, device); }
    bool tabletPadRingEvent(int number, qreal position, bool isFinger, void *device) { return says("ring to", number, position, isFinger, device); }
    bool tabletPadDialEvent(int number, double delta, void *device) { return says("dial to", number, delta, device); }
};
using EffectPair = std::pair<QString, Effect *>;

struct RootItem
{
    QSizeF whole, implicit;
    QSizeF size() const { return whole; }
    double implicitWidth() const { return implicit.width(); }
    double implicitHeight() const { return implicit.height(); }
};
struct KConfigGroup
{
    int number;
    int readEntry(const QString &, int) const { return number; }
};
struct EffectWindow
{
    RectF frame;
    RectF frameGeometry() const { return frame; }
    QSizeF size() const { return frame.size(); }
    double x() const { return frame.x(); }
    double y() const { return frame.y(); }
    double width() const { return frame.width(); }
    double height() const { return frame.height(); }
};
struct WindowPaintData
{
    QVector2D scale{1, 1}, by;
    void setXScale(double to) { scale.setX(to); }
    void setYScale(double to) { scale.setY(to); }
    void setXTranslation(double to) { by.setX(to); }
    void setYTranslation(double to) { by.setY(to); }
    double xScale() const { return scale.x(); }
    double yScale() const { return scale.y(); }
};
struct OldPicture
{
    RectF frameGeometryAtCapture;
};
}

// What both sides have, with functions of their own
#define CLASSES \
    static void react(EffectTogglableState &state) \
    { \
        static int depth = 0; \
        if (depth < 3 && card->lucky(12)) { \
            ++depth; \
            const int what = card->luck() % 5; \
            what == 0 ? state.stop() : what == 1 ? state.activate() : what == 2 ? state.deactivate() : what == 3 ? state.toggle() : state.setThreshold(card->luck() % 100 / 80.0); \
            --depth; \
        } \
    } \
    void EffectTogglableState::inProgressChanged() { told("in progress", m_inProgress), react(*this); } \
    void EffectTogglableState::partialActivationFactorChanged() { told("part", m_partialActivationFactor), react(*this); } \
    void EffectTogglableState::activated() { told("activated"), react(*this); } \
    void EffectTogglableState::deactivated() { told("deactivated"), react(*this); } \
    void EffectTogglableState::statusChanged(Status status) { told("status", status), react(*this); } \
    struct OffscreenQuickView \
    { \
        class Private; \
        std::unique_ptr<Private> d; \
        OffscreenQuickView(); \
        ~OffscreenQuickView(); \
        void sceneChanged() { told("new scene"); } \
        void renderRequested() { told("new picture"); } \
        void set(bool visible, bool repaints, bool frames); \
        void handleSceneChanged(); \
        void handleRenderRequested(); \
        void forwardPointerMotionEvent(PointerMotionEvent *event); \
        void forwardPointerButtonEvent(PointerButtonEvent *event); \
        bool forwardTouchDown(qint32 id, const QPointF &pos, std::chrono::microseconds time); \
        bool forwardTouchMotion(qint32 id, const QPointF &pos, std::chrono::microseconds time); \
        bool forwardTouchUp(qint32 id, std::chrono::microseconds time); \
        void forwardTouchCancel(); \
    }; \
    struct QuickSceneEffectPrivate \
    { \
        std::map<LogicalOutput *, std::unique_ptr<QuickSceneView>> views; \
        QPointer<QuickSceneView> mouseImplicitGrab = nullptr; \
    }; \
    struct QuickSceneEffect \
    { \
        std::unique_ptr<QuickSceneEffectPrivate> d = std::make_unique<QuickSceneEffectPrivate>(); \
        void activateView(QuickSceneView *view) { told("activate", view->number); } \
        QuickSceneView *viewAt(const QPoint &pos) const; \
        QuickSceneView *pointerView(const QPointF &position, Qt::MouseButtons buttons); \
        void pointerMotion(PointerMotionEvent *event); \
        void pointerButton(PointerButtonEvent *event); \
        void pointerAxis(PointerAxisEvent *event); \
        bool tabletToolAxis(TabletToolAxisEvent *event); \
        bool tabletToolTip(TabletToolTipEvent *event); \
        bool touchDown(qint32 id, const QPointF &pos, std::chrono::microseconds time); \
        bool touchMotion(qint32 id, const QPointF &pos, std::chrono::microseconds time); \
        bool touchUp(qint32 id, std::chrono::microseconds time); \
        void touchCancel(); \
    }; \
    struct EffectsHandler \
    { \
        QList<EffectPair> loaded_effects; \
        QList<Effect *> m_grabbedMouseEffects; \
        bool pointerMotion(PointerMotionEvent *event); \
        bool pointerButton(PointerButtonEvent *event); \
        bool pointerAxis(PointerAxisEvent *event); \
        bool touchDown(qint32 id, const QPointF &pos, std::chrono::microseconds time); \
        bool touchMotion(qint32 id, const QPointF &pos, std::chrono::microseconds time); \
        bool touchUp(qint32 id, std::chrono::microseconds time); \
        bool tabletToolProximityEvent(TabletToolProximityEvent *event); \
        bool tabletToolAxisEvent(TabletToolAxisEvent *event); \
        bool tabletToolTipEvent(TabletToolTipEvent *event); \
        bool tabletToolButtonEvent(uint button, bool pressed, InputDeviceTabletTool *tool, std::chrono::microseconds time); \
        bool tabletPadButtonEvent(uint button, bool pressed, std::chrono::microseconds time, InputDevice *device); \
        bool tabletPadStripEvent(int number, qreal position, bool isFinger, std::chrono::microseconds time, InputDevice *device); \
        bool tabletPadRingEvent(int number, qreal position, bool isFinger, std::chrono::microseconds time, InputDevice *device); \
        bool tabletPadDialEvent(int number, double delta, std::chrono::microseconds time, InputDevice *device); \
    }; \
    struct Frame \
    { \
        RootItem *root; \
        bool m_static; \
        QPoint m_point; \
        Qt::Alignment m_alignment; \
        Rect place; \
        RootItem *rootItem() const { return root; } \
        Rect geometry() const { return place; } \
        void setGeometry(const Rect &to) { place = to; } \
        void reposition(); \
    }; \
    static std::chrono::milliseconds animationTime(std::chrono::milliseconds defaultTime);
#define VIEW \
    OffscreenQuickView::OffscreenQuickView() \
        : d(new Private) \
    { \
        static Item item; \
        d->m_item = &item; \
        d->m_view = std::make_unique<QQuickWindow>(); \
        d->m_repaintTimer = std::make_unique<QTimer>(); \
        d->mouseDevice = std::make_unique<QPointingDevice>(QStringLiteral("mouse"), 0, QInputDevice::DeviceType::Mouse, QPointingDevice::PointerType::Generic, QInputDevice::Capability::Position, 1, 0); \
        d->touchpadDevice = std::make_unique<QPointingDevice>(QStringLiteral("touchpad"), 0, QInputDevice::DeviceType::TouchPad, QPointingDevice::PointerType::Finger, QInputDevice::Capability::Position, 10, 3); \
        d->touchDevice = std::make_unique<QPointingDevice>(QStringLiteral("screen"), 0, QInputDevice::DeviceType::TouchScreen, QPointingDevice::PointerType::Finger, QInputDevice::Capability::Position, 10, 0); \
    } \
    OffscreenQuickView::~OffscreenQuickView() = default; \
    void OffscreenQuickView::set(bool visible, bool repaints, bool frames) { d->m_visible = visible, d->m_automaticRepaint = repaints, d->m_automaticFrame = frames; }

namespace KWin::Original
{
using KWin::AnimationEffect;
#include "effectviews-state.inc"
CLASSES
#include "effectviews-old.inc"
VIEW
}
namespace KWin
{
CLASSES
#include "effectviews-new.inc"
VIEW
}
using namespace KWin;

static double number(double most) { return roll(4) ? roll(-most, most) : double(roll(int(most) * 2) - int(most)); }
static QPointF randomPoint() { return QPointF(number(3000), number(2000)); }
static RectF randomRectF() { return RectF(randomPoint(), QSizeF(1 + std::abs(number(3000)), 1 + std::abs(number(2000)))); }
static Rect randomRect() { return Rect(roll(4000) - 2000, roll(3000) - 1500, 1 + roll(3000), 1 + roll(2000)); }

template<typename State, typename Gestures, typename Border, typename View, typename Quick, typename Handler>
struct Side
{
    Card gl;
    World world;
    Effect parent;
    std::unique_ptr<State> state;
    std::unique_ptr<View> view = std::make_unique<View>();
    Quick quick;
    Handler handler;
    std::vector<Effect> loaded;

    Side(unsigned seed)
        : loaded(5)
    {
        gl.luck.seed(seed);
        for (int i = 0; i < 5; ++i) {
            loaded[i].number = i;
            handler.loaded_effects.append({QString::number(i), &loaded[i]});
        }
    }
    void use() { card = &gl, effects = &world; }
    void show() { told("now", state->status(), state->inProgress(), state->partialActivationFactor(), state->threshold()); }
};
using Before = Side<Original::EffectTogglableState, Original::EffectTogglableGesture, Original::EffectTogglableTouchBorder, Original::OffscreenQuickView, Original::QuickSceneEffect, Original::EffectsHandler>;
using After = Side<KWin::EffectTogglableState, KWin::EffectTogglableGesture, KWin::EffectTogglableTouchBorder, KWin::OffscreenQuickView, KWin::QuickSceneEffect, KWin::EffectsHandler>;

template<typename State, typename Gestures, typename Border, typename... T>
static void fill(Side<State, Gestures, Border, T...> &side, const std::vector<int> &ways, const std::vector<Rect> &places, const QList<int> &borders)
{
    side.state = std::make_unique<State>(&side.parent);
    auto gestures = std::make_unique<Gestures>(side.state.get());
    for (const int way : ways) {
        way % 3 == 0 ? gestures->addTouchpadPinchGesture(PinchDirection(way / 3 % 2), way) : way % 3 == 1 ? gestures->addTouchpadSwipeGesture(SwipeDirection(way / 3 % 5), way) : gestures->addTouchscreenSwipeGesture(SwipeDirection(way / 3 % 5), way);
    }
    auto border = std::make_unique<Border>(side.state.get());
    border->setBorders(borders);
    border->setBorders(borders);
    border.release(); // It would let go of its borders. The state is its parent.
    for (size_t i = 0; i < places.size(); ++i) {
        side.quick.d->views[reinterpret_cast<LogicalOutput *>(i + 1)] = std::make_unique<QuickSceneView>(int(i), places[i]);
    }
}

template<typename T> static void compare(const char *what, const T &before, const T &after)
{
    if (memcmp(&before, &after, sizeof(T)) != 0 && ++differences <= 10) {
        printf("%s differs\n", what);
    }
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 4000;
    size_t lines = 0, turned = 0, clicks = 0;
    for (int round = 0; round < rounds; ++round) {
        const unsigned seed = dice();
        Before before(seed);
        After after(seed);
        const auto both = [&](auto &&work) { before.use(), work(before), after.use(), work(after); };
        std::vector<int> ways;
        std::vector<Rect> places;
        for (int i = roll(4); i >= 0; --i) {
            ways.push_back(roll(300)), places.push_back(randomRect());
        }
        const QList<int> borders = {roll(8), roll(8)};
        both([&](auto &side) { fill(side, ways, places, borders); });
        qint64 time = 1'000'000'000;
        InputDevice devices[2] = {{false}, {true}};
        for (int step = 0; step < 60; ++step) {
            time += roll(300'000);
            const double part = roll(-0.1, 1.2);
            const int which = roll(1000), id = roll(4);
            const QPointF at = roll(3) ? randomPoint() : QPointF(places[0].center());
            const auto now = std::chrono::microseconds(time);
            const Qt::MouseButtons buttons(roll(2) ? 0 : 1 << roll(3));
            const Qt::KeyboardModifiers modifiers(roll(3) ? 0 : 0x02000000);
            InputDevice *const device = roll(6) ? &devices[roll(2)] : nullptr;
            PointerMotionEvent motion{device, at, {}, {}, bool(roll(2)), buttons, modifiers, modifiers, now};
            PointerButtonEvent button{device, at, PointerButtonState(roll(3) > 0), Qt::MouseButton(1 << roll(2)), 0, buttons, modifiers, modifiers, now};
            PointerAxisEvent axis{device, at, part, 0, Qt::Vertical, {}, buttons, modifiers, modifiers, false, now, false};
            switch (roll(12)) {
            case 0:
                both([&, locked = !roll(8), other = roll(6)](auto &side) {
                    side.world.isLocked = locked;
                    side.world.whole = other == 0 ? &side.loaded[0] : other == 1 ? &side.parent : nullptr;
                });
                break;
            case 1:
                both([&](auto &side) {
                    auto &state = *side.state;
                    switch (which % 6) {
                    case 0:
                        state.toggleAction()->trigger();
                        break;
                    case 1:
                        state.setThreshold(part);
                        break;
                    case 2:
                        which % 12 ? state.activate() : state.stop();
                        break;
                    case 3:
                        state.deactivate();
                        break;
                    }
                });
                break;
            case 2:
            case 3:
            case 4:
            case 5:
                both([&](auto &side) {
                    const Gesture gesture = side.world.gestures[which % side.world.gestures.size()];
                    gesture.pull ? gesture.pull(gesture.border, at / 4, nullptr) : gesture.progress(part);
                    if (which % 3 == 0) {
                        gesture.action->trigger();
                    }
                    side.show();
                });
                break;
            case 6:
                both([&](auto &side) {
                    side.view->set(which & 1, which & 2, which & 4);
                    which & 8 ? side.view->handleSceneChanged() : side.view->handleRenderRequested();
                });
                break;
            case 7:
                both([&](auto &side) {
                    side.view->forwardPointerMotionEvent(&motion);
                    side.view->forwardPointerButtonEvent(&button);
                    if (which % 2) {
                        side.view->forwardPointerButtonEvent(&button);
                    }
                });
                break;
            case 8:
                both([&](auto &side) {
                    which % 4 == 0 ? side.view->forwardTouchDown(id, at, now) : which % 4 == 1 ? side.view->forwardTouchMotion(id, at, now) : side.view->forwardTouchUp(id, now);
                });
                break;
            case 9:
            case 10: {
                TabletToolAxisEvent pen{};
                pen.device = device, pen.position = at, pen.buttons = buttons, pen.timestamp = now;
                TabletToolTipEvent tip{};
                tip.type = TabletToolTipEvent::Type(roll(2)), tip.device = device, tip.position = at, tip.timestamp = now;
                both([&](auto &side) {
                    switch (which % 9) {
                    case 0:
                        side.quick.touchDown(id, at, now);
                        break;
                    case 1:
                        side.quick.touchMotion(id, at, now);
                        break;
                    case 2:
                        side.quick.touchUp(id, now);
                        break;
                    case 3:
                        side.quick.touchCancel();
                        break;
                    case 4:
                        side.quick.pointerMotion(&motion);
                        break;
                    case 5:
                        side.quick.pointerButton(&button);
                        break;
                    case 6:
                        side.quick.pointerAxis(&axis);
                        break;
                    case 7:
                        side.quick.tabletToolAxis(&pen);
                        break;
                    case 8:
                        side.quick.tabletToolTip(&tip);
                        break;
                    }
                });
                break;
            }
            case 11:
                both([&](auto &side) {
                    auto &handler = side.handler;
                    InputDeviceTabletTool tool;
                    auto &grabbed = handler.m_grabbedMouseEffects;
                    Effect *const effect = &side.loaded[which % 5];
                    bool is = false;
                    switch (which % 13) {
                    case 0:
                        grabbed.contains(effect) ? void(grabbed.removeAll(effect)) : grabbed.append(effect);
                        break;
                    case 1:
                        is = handler.pointerMotion(&motion);
                        break;
                    case 2:
                        is = handler.pointerButton(&button);
                        break;
                    case 3:
                        is = handler.pointerAxis(&axis);
                        break;
                    case 4:
                        is = handler.touchDown(id, at, now);
                        break;
                    case 5:
                        is = handler.touchMotion(id, at, now);
                        break;
                    case 6:
                        is = handler.touchUp(id, now);
                        break;
                    case 7:
                        is = handler.tabletToolProximityEvent(nullptr) | handler.tabletToolAxisEvent(nullptr);
                        break;
                    case 8:
                        is = handler.tabletToolTipEvent(nullptr);
                        break;
                    case 9:
                        is = handler.tabletToolButtonEvent(which, id & 1, &tool, now);
                        break;
                    case 10:
                        is = handler.tabletPadButtonEvent(which, id & 1, now, nullptr);
                        break;
                    case 11:
                        is = handler.tabletPadStripEvent(which, part, id & 1, now, nullptr);
                        break;
                    case 12:
                        is = handler.tabletPadRingEvent(which, part, id & 1, now, nullptr) | handler.tabletPadDialEvent(which, part, now, nullptr);
                        break;
                    }
                    told("taken", is);
                });
                break;
            }
        }
        compareLogs("effects", before.gl, after.gl);
        lines += before.gl.log.size();
        const auto count = [&](const std::string &start) { return std::ranges::count_if(before.gl.log, [&](const std::string &line) { return line.starts_with(start); }); };
        turned += count("activated") + count("deactivated"), clicks += count("event " + std::to_string(QEvent::MouseButtonDblClick));
        before.use(), before.state.reset();
        after.use(), after.state.reset();
    }
    printf("%d rounds, %zu lines, switched on or off %zu times, %zu double clicks\n", rounds, lines, turned, clicks);

    World world;
    effects = &world;
    for (int i = 0; i < rounds * 50; ++i) {
        EffectWindow window{randomRectF()};
        const Rect place = randomRect();
        const auto aspect = Qt::AspectRatioMode(roll(3));
        WindowPaintData data[2];
        Rect areas[2];
        Original::setPositionTransformations(data[0], areas[0], &window, place, aspect);
        KWin::setPositionTransformations(data[1], areas[1], &window, place, aspect);
        compare("fit", data[0], data[1]);
        compare("fit area", areas[0], areas[1]);

        const OldPicture old{randomRectF()};
        const RectF expanded = roll(3) ? window.frame.adjusted(-number(60), -number(60), number(60), number(60)) : window.frame;
        compare("old picture", Original::oldPicture(expanded, window.frame, &old), KWin::oldPicture(expanded, window.frame, &old));

        RootItem root{QSizeF(roll(600), roll(300)), QSizeF(std::abs(number(600)), std::abs(number(300)))};
        const Qt::Alignment alignment(roll(256));
        const QPoint at(roll(2000) - 100, roll(2000) - 100);
        const bool isStatic = roll(2);
        Original::Frame before{&root, isStatic, at, alignment, {}};
        KWin::Frame after{&root, isStatic, at, alignment, {}};
        before.reposition(), after.reposition();
        compare("frame", before.place, after.place);

        world.factor = roll(5) ? roll(0.0, 4.0) : 0;
        const KConfigGroup group{roll(2) ? roll(500) : 0};
        const std::chrono::milliseconds usual(roll(1000));
        compare("time", Original::animationTime(group, {}, usual), KWin::animationTime(group, {}, usual));
    }
    for (int i = 0; i < 20; ++i) {
        const Facet::Text name = Facet::facet_animation_name(i);
        differences += Original::attributeString(AnimationEffect::Attribute(i)) != QLatin1StringView(name.data, name.size);
    }
    printf("%d places\n%d differ\n", rounds * 50, differences);

    printTimesHeader();
    EffectWindow window{RectF(10, 20, 300, 200)};
    const auto fit = [&](auto &&work) {
        return nanoseconds([&] {
            WindowPaintData data;
            Rect area;
            work(data, area, &window, Rect(0, 0, 150, 150), Qt::KeepAspectRatio);
            keep(area);
        });
    };
    printTimes("a window into a place", fit(Original::setPositionTransformations), fit(KWin::setPositionTransformations));
    Before before(1);
    After after(1);
    const auto pull = [&](auto &side) {
        side.use();
        side.gl.writes = false;
        fill(side, {4}, {}, {});
        return nanoseconds([&] { side.world.gestures[0].progress(0.4), side.world.gestures[0].action->trigger(); });
    };
    printTimes("a gesture", pull(before), pull(after));
    return differences != 0;
}
