// Drives one side of the comparison: KWin's original remote input or ours. See remote.cpp.
#include "remote-world.h"
#include <QSocketNotifier>
#include <QTimer>
#ifndef KWin
#include "facet/remote.h"
#endif
#define private public
#define protected public
#include "eisbackend.h"
#include "eiscontext.h"
#include "eisdevice.h"
#include "eisinputcapture.h"
#include "eisinputcapturefilter.h"
#include "eisinputcapturemanager.h"
#undef private
#undef protected

namespace KWin
{
struct OneSide : Side
{
    std::unique_ptr<InputRedirection> redirection;
    std::unique_ptr<EisBackend> backend;
    std::unique_ptr<EisInputCaptureManager> manager;
    std::vector<EisDevice *> devices;
    int number = 0;

#ifdef KWin
    // What was pressed during a capture: for the other computer, and in all
    struct Pressed
    {
        QList<uint> buttons, keys, touches;
    } sent, kept;
    bool passesFrame = false;

    // Before the original ends a capture
    void letGo()
    {
        const EisInputCapture *capture = manager->activeCapture();
        for (uint button : std::as_const(sent.buttons)) {
            if (capture->pointer()) {
                eis_device_button_button(capture->pointer(), button, false);
            }
        }
        for (uint key : std::as_const(sent.keys)) {
            if (capture->keyboard()) {
                eis_device_keyboard_key(capture->keyboard(), key, false);
            }
        }
        manager->m_inputFilter->touchCancel();
        for (eis_device *device : {capture->pointer(), capture->absoluteDevice(), capture->keyboard()}) {
            if (device) {
                eis_device_frame(device, std::chrono::microseconds(std::chrono::steady_clock::now().time_since_epoch() / std::chrono::microseconds(1)).count());
            }
        }
        sent = kept = {}, passesFrame = false;
    }
    // After the original's filter: whether an event stays there
    bool mended(const InputEvent &event, bool stays)
    {
        const EisInputCapture *capture = manager->activeCapture();
        if (!capture) {
            return stays;
        }
        const auto change = [](QList<uint> &all, uint code, bool down) {
            const bool was = all.removeOne(code);
            if (down) {
                all.append(code);
            }
            return down || was;
        };
        switch (event.what) {
        case Input::Button:
            if (capture->pointer() && (event.state % 2 == 0 || !sent.buttons.contains(event.code))) {
                change(sent.buttons, event.code, event.state % 2);
            }
            stays = change(kept.buttons, event.code, event.state % 2);
            passesFrame |= !stays;
            break;
        case Input::Key:
            if (capture->keyboard() && (event.state == 0 || !sent.keys.contains(event.id))) {
                change(sent.keys, event.id, event.state);
            }
            stays = event.state == 2 || change(kept.keys, event.id, event.state);
            break;
        case Input::TouchDown:
            kept.touches.append(event.id);
            break;
        case Input::TouchUp:
            stays = kept.touches.removeAll(event.id);
            passesFrame |= !stays;
            break;
        case Input::TouchCancel:
            kept.touches.clear(), stays = false;
            break;
        case Input::Frame:
        case Input::TouchFrame:
            stays = !std::exchange(passesFrame, false);
            break;
        default:
            break;
        }
        return stays;
    }
#else
    bool mended(const InputEvent &, bool stays) { return stays; }
#endif

    void begin() override
    {
        redirection = std::make_unique<InputRedirection>();
        theInput = redirection.get();
        backend = std::make_unique<EisBackend>();
        number = 0;
        QObject::connect(backend.get(), &InputBackend::deviceAdded, [this](InputDevice *device) {
            devices.push_back(static_cast<EisDevice *>(device));
            listen(device, ++number);
        });
        QObject::connect(backend.get(), &InputBackend::deviceRemoved, [this](InputDevice *device) {
            did("removed", device->name());
            std::erase(devices, device);
        });
        backend->initialize();
        manager = std::make_unique<EisInputCaptureManager>();
#ifdef KWin
        sent = kept = {}, passesFrame = false;
        world.ending = [this] {
            letGo();
        };
#endif
    }
    void end() override { manager.reset(), backend.reset(), theInput = nullptr, redirection.reset(), devices.clear(); }

    void listen(InputDevice *device, int id)
    {
        did("added", device->name());
        did("it is", id, device->isEnabled(), device->isKeyboard(), device->isPointer(), device->isTouch(), device->isTouchpad(), device->isTabletTool(), device->isTabletPad(), device->isTabletModeSwitch(), device->isLidSwitch());
        using Time = std::chrono::microseconds;
        QObject::connect(device, &InputDevice::keyChanged, [id](quint32 key, KeyboardKeyState state, Time time) { did("key", key, int(state), id, isNow(time)); });
        QObject::connect(device, &InputDevice::pointerButtonChanged, [id](quint32 button, PointerButtonState state, Time time) { did("button", button, int(state), id, isNow(time)); });
        QObject::connect(device, &InputDevice::pointerMotionAbsolute, [id](QPointF at, Time time) { did("at", id, at.x(), at.y(), isNow(time)); });
        QObject::connect(device, &InputDevice::pointerMotion, [id](QPointF by, QPointF raw, Time time) { did("by", id, by.x(), by.y(), raw.x(), raw.y(), isNow(time)); });
        QObject::connect(device, &InputDevice::pointerAxisChanged, [id](PointerAxis axis, qreal by, qint32 clicks, PointerAxisSource source, bool inverted, bool automatic, Time time) {
            did("axis", id, int(axis), by, clicks, int(source), inverted, automatic, isNow(time));
        });
        QObject::connect(device, &InputDevice::pointerFrame, [id] { did("frame", id); });
        QObject::connect(device, &InputDevice::touchFrame, [id] { did("touch frame", id); });
        QObject::connect(device, &InputDevice::touchCanceled, [id] { did("touch cancel", id); });
        QObject::connect(device, &InputDevice::touchDown, [id](qint32 touch, QPointF at, Time time) { did("touch down", id, touch, at.x(), at.y(), isNow(time)); });
        QObject::connect(device, &InputDevice::touchUp, [id](qint32 touch, Time time) { did("touch up", id, touch, isNow(time)); });
        QObject::connect(device, &InputDevice::touchMotion, [id](qint32 touch, QPointF at, Time time) { did("touch motion", id, touch, at.x(), at.y(), isNow(time)); });
    }

    void process(eis *context) override
    {
        for (const auto &one : backend->m_contexts) {
            if (one->m_eisContext == context) {
                return one->handleEvents();
            }
        }
        for (const auto &one : manager->m_inputCaptures) {
            if (one->m_eis == context) {
                return one->handleEvents();
            }
        }
    }
    int connect(int capabilities) override
    {
        int cookie = 0;
        did("connected", backend->connectToEIS(capabilities, cookie).number);
        return cookie;
    }
    void disconnect(int cookie) override { backend->disconnect(cookie); }
    void screens() override { backend->updateScreens(); }
    void timeOut(int which) override
    {
        if (!devices.empty()) {
            QTimer *timer = devices[which % devices.size()]->m_releaseTimer.get();
            did("timer", timer->isActive(), timer->interval(), timer->isSingleShot());
            if (timer->isActive()) {
                timer->stop();
                QMetaObject::invokeMethod(timer, "timeout");
            }
        }
    }

    void addCapture(uint capabilities) override
    {
        did("path", manager->addInputCapture(capabilities).path());
        EisInputCapture *capture = manager->m_inputCaptures.back().get();
        QObject::connect(capture, &EisInputCapture::disabled, [] { did("disabled"); });
        QObject::connect(capture, &EisInputCapture::activated, [](uint activation, uint id, const QPointF &at) { did("activated", activation, id, at.x(), at.y()); });
        QObject::connect(capture, &EisInputCapture::deactivated, [](uint activation) { did("deactivated", activation); });
    }
    size_t captures() override { return manager->m_inputCaptures.size(); }
    void removeCapture(size_t which) override { manager->removeInputCapture(which < captures() ? QDBusObjectPath(manager->m_inputCaptures[which]->dbusPath()) : QDBusObjectPath(QStringLiteral("/no"))); }
    void connectCapture(size_t which) override { did("connected", manager->m_inputCaptures[which]->connectToEIS().number); }
    void enable(size_t which, const std::vector<std::array<int, 5>> &lines) override
    {
        QList<std::tuple<uint, QPoint, QPoint>> list;
        for (const auto &[id, x1, y1, x2, y2] : lines) {
            list.append({uint(id), {x1, y1}, {x2, y2}});
        }
        manager->m_inputCaptures[which]->enable(list);
    }
    void disable(size_t which) override { manager->m_inputCaptures[which]->disable(); }
    void release(size_t which, QPointF to, bool apply) override { manager->m_inputCaptures[which]->release(to, apply); }

    void input(const InputEvent &event) override
    {
        PointerMotionEvent motion{event.position, event.delta};
        PointerButtonEvent button{PointerButtonState(event.state % 2), quint32(event.code)};
        PointerAxisEvent axis{event.distance, event.clicks, event.horizontal ? Qt::Horizontal : Qt::Vertical};
        KeyboardKeyEvent key{KeyboardKeyState(event.state), Qt::Key(event.code), quint32(event.id), Qt::KeyboardModifiers::fromInt(event.modifiers), event.time};
        TouchDownEvent down{event.id, event.position};
        TouchMotionEvent move{down};
        TouchUpEvent up{event.id};
        for (InputEventSpy *spy : QList(redirection->spies)) {
            if (event.what == Input::Motion) {
                spy->pointerMotion(&motion);
            } else if (event.what == Input::Key) {
                spy->keyboardKey(&key);
            }
        }
        // The filter is there without having been installed too, and then has to let everything through
        auto filters = redirection->filters;
        if (filters.empty()) {
            filters.append(manager->m_inputFilter.get());
        }
        for (InputEventFilter *filter : filters) {
            bool kept = false;
            switch (event.what) {
            case Input::Motion:
                kept = filter->pointerMotion(&motion);
                break;
            case Input::Button:
                kept = filter->pointerButton(&button);
                break;
            case Input::Frame:
                kept = filter->pointerFrame();
                break;
            case Input::Axis:
                kept = filter->pointerAxis(&axis);
                break;
            case Input::Key:
                kept = filter->keyboardKey(&key);
                break;
            case Input::TouchDown:
                kept = filter->touchDown(&down);
                break;
            case Input::TouchMotion:
                kept = filter->touchMotion(&move);
                break;
            case Input::TouchUp:
                kept = filter->touchUp(&up);
                break;
            case Input::TouchCancel:
                kept = filter->touchCancel();
                break;
            case Input::TouchFrame:
                kept = filter->touchFrame();
                break;
            case Input::Gesture:
                did("gestures", filter->pinchGestureBegin(nullptr), filter->pinchGestureUpdate(nullptr), filter->pinchGestureEnd(nullptr), filter->pinchGestureCancelled(nullptr), //
                    filter->swipeGestureBegin(nullptr), filter->swipeGestureUpdate(nullptr), filter->swipeGestureEnd(nullptr), filter->swipeGestureCancelled(nullptr), //
                    filter->holdGestureBegin(nullptr), filter->holdGestureEnd(nullptr), filter->holdGestureCancelled(nullptr));
                break;
            }
            did("kept", mended(event, kept));
        }
    }

    void gone(const QString &service) override
    {
        Q_EMIT backend->m_serviceWatcher->serviceUnregistered(service);
        Q_EMIT manager->m_serviceWatcher->serviceUnregistered(service);
    }
    void keymap() override
    {
        Q_EMIT redirection->keys.layout.layoutsReconfigured();
        Q_EMIT redirection->keys.layout.layoutChanged(world.layout);
    }
    void modifiers() override { Q_EMIT redirection->keys.keys.modifierStateChanged(); }
};
}

std::unique_ptr<Side> MAKE_SIDE() { return std::make_unique<KWin::OneSide>(); }
