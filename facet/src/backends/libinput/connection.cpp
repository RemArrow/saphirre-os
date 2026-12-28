/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "connection.h"
#include "context.h"
#include "core/backendoutput.h"
#include "device.h"
#include "events.h"

#include "core/output.h"
#include "core/outputbackend.h"
#include "core/session.h"
#include "input_event.h"
#include "libinput_logging.h"
#include "main.h"
#include "utils/realtime.h"
#include "utils/udev.h"
#include "window.h"
#include "workspace.h"

#include <QDBusConnection>
#include <QMutexLocker>
#include <QSocketNotifier>
#include <QTimer>

#include <libinput.h>
#include <optional>
#include <ranges>

namespace KWin
{
namespace LibInput
{

class ConnectionAdaptor : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.kde.KWin.InputDeviceManager")
    Q_PROPERTY(QStringList devicesSysNames READ devicesSysNames CONSTANT)

private:
    Connection *m_con;

public:
    ConnectionAdaptor(Connection *con)
        : QObject(con)
        , m_con(con)
    {
        connect(con, &Connection::deviceAdded, this, [this](LibInput::Device *inputDevice) {
            Q_EMIT deviceAdded(inputDevice->sysName());
        });
        connect(con, &Connection::deviceRemoved, this, [this](LibInput::Device *inputDevice) {
            Q_EMIT deviceRemoved(inputDevice->sysName());
        });

        QDBusConnection::sessionBus().registerObject(QStringLiteral("/org/kde/KWin/InputDevice"),
                                                     QStringLiteral("org.kde.KWin.InputDeviceManager"),
                                                     this,
                                                     QDBusConnection::ExportAllProperties | QDBusConnection::ExportAllSignals | QDBusConnection::ExportScriptableContents);
    }

    ~ConnectionAdaptor() override
    {
        QDBusConnection::sessionBus().unregisterObject(QStringLiteral("/org/kde/KWin/InputDeviceManager"));
    }

    QStringList devicesSysNames()
    {
        return m_con->devicesSysNames();
    }

    Q_SCRIPTABLE QStringList ListPointers() const
    {
        return m_con->ListPointers();
    }
    Q_SCRIPTABLE QStringList ListKeyboards() const
    {
        return m_con->ListKeyboards();
    }
    Q_SCRIPTABLE QStringList ListTouch() const
    {
        return m_con->ListTouch();
    }

Q_SIGNALS:
    void deviceAdded(QString sysName);
    void deviceRemoved(QString sysName);
};

Connection *Connection::create(Session *session)
{
    std::unique_ptr<Udev> udev = std::make_unique<Udev>();
    if (!udev->isValid()) {
        qCWarning(KWIN_LIBINPUT) << "Failed to initialize udev";
        return nullptr;
    }
    std::unique_ptr<Context> context = std::make_unique<Context>(session, std::move(udev));
    if (!context->isValid()) {
        qCWarning(KWIN_LIBINPUT) << "Failed to create context from udev";
        return nullptr;
    }
    if (!context->initialize()) {
        qCWarning(KWIN_LIBINPUT) << "Failed to initialize context";
        return nullptr;
    }
    return new Connection(std::move(context));
}

Connection::Connection(std::unique_ptr<Context> &&input)
    : m_notifier(nullptr)
    , m_connectionAdaptor(std::make_unique<ConnectionAdaptor>(this))
    , m_input(std::move(input))
{
    Q_ASSERT(m_input);
    // need to connect to KGlobalSettings as the mouse KCM does not emit a dedicated signal
    QDBusConnection::sessionBus().connect(QString(), QStringLiteral("/KGlobalSettings"), QStringLiteral("org.kde.KGlobalSettings"),
                                          QStringLiteral("notifyChange"), this, SLOT(slotKGlobalSettingsNotifyChange(int, int)));
}

Connection::~Connection()
{
    m_eventQueue.clear();
    qDeleteAll(m_devices);
    qDeleteAll(m_tools);
}

void Connection::setup()
{
    // NOTE We need the initial device list for the startup of other parts of KWin,
    // like tablet mode and output configuration
    QMetaObject::invokeMethod(this, &Connection::doSetup, Qt::BlockingQueuedConnection);
    QMutexLocker locker(&m_mutex);
    for (auto it = m_eventQueue.begin(); it != m_eventQueue.end();) {
        auto &event = *it;
        if (event->type() == LIBINPUT_EVENT_DEVICE_ADDED) {
            addDevice(event->nativeDevice());
            it = m_eventQueue.erase(it);
        } else {
            it++;
        }
    }
}

void Connection::doSetup()
{
    Q_ASSERT(!m_notifier);

    gainRealTime();

    m_notifier = std::make_unique<QSocketNotifier>(m_input->fileDescriptor(), QSocketNotifier::Read);
    connect(m_notifier.get(), &QSocketNotifier::activated, this, &Connection::handleEvent);

    auto again = new QTimer(this);
    again->setSingleShot(true);
    const auto resume = [this, again]() {
        m_input->resume();
        if (m_input->isSuspended()) {
            // without any input device, nobody can leave the session and come back to get another try
            again->start(std::chrono::seconds(1));
        }
    };
    connect(again, &QTimer::timeout, this, resume);
    connect(m_input->session(), &Session::activeChanged, this, [this, again, resume](bool active) {
        if (active) {
            if (!m_input->isSuspended()) {
                return;
            }
            resume();
        } else {
            again->stop();
            deactivate();
        }
    });
    handleEvent();
}

void Connection::deactivate()
{
    if (m_input->isSuspended()) {
        return;
    }
    m_input->suspend();
    handleEvent();
}

void Connection::handleEvent()
{
    QMutexLocker locker(&m_mutex);
    const bool wasEmpty = m_eventQueue.empty();
    do {
        m_input->dispatch();
        std::unique_ptr<Event> event = m_input->event();
        if (!event) {
            break;
        }
        m_eventQueue.push_back(std::move(event));
    } while (true);
    if (wasEmpty && !m_eventQueue.empty()) {
        Q_EMIT eventsRead();
    }
}

// The part of the desktop that is on a screen, if any.
static const LogicalOutput *desktopOn(const BackendOutput *output)
{
    return output && workspace() ? workspace()->findOutput(output) : nullptr;
}

static QPointF devicePointToGlobalPosition(const QPointF &devicePos, const BackendOutput *output, const LogicalOutput *logicalOutput)
{
    const Facet::DeviceGround ground{
        .turned = output->transform().kind(),
        .mode = output->modeSize(),
        .offset = output->deviceOffset(),
        .scale = output->scale(),
        .area = logicalOutput->geometryF(),
    };
    return Facet::facet_device_place(ground, devicePos);
}

// Nowhere if the screen below the finger is off or gone.
static std::optional<QPointF> touchPosition(TouchEvent *event)
{
    const BackendOutput *output = event->device()->output();
    if (const auto logicalOutput = desktopOn(output)) {
        return devicePointToGlobalPosition(event->absolutePos(output->modeSize()), output, logicalOutput);
    }
    return std::nullopt;
}

static QPointF tabletToolPosition(TabletToolEvent *event)
{
    if (event->device()->isMapToWorkspace()) {
        return workspace()->geometry().topLeft() + event->transformedPosition(workspace()->geometry().size());
    }
    const BackendOutput *output = event->device()->output();
    const LogicalOutput *logicalOutput = desktopOn(output);
    if (!logicalOutput) {
        // Also if the screen of the pen is off. Without a place to go, a pen that is down could never go up.
        logicalOutput = workspace()->activeOutput();
        output = logicalOutput->backendOutput();
    }
    return devicePointToGlobalPosition(event->transformedPosition(output->modeSize()), output, logicalOutput);
}

static void applyPressureRange(TabletToolEvent *event)
{
    if (libinput_tablet_tool_config_pressure_range_is_available(event->tool())) {
        event->device()->setSupportsPressureRange(true);
        libinput_tablet_tool_config_pressure_range_set(event->tool(), event->device()->pressureRangeMin(), event->device()->pressureRangeMax());
    }
}

static void scroll(const PointerEvent *event, PointerAxisSource source)
{
    Device *device = event->device();
    const auto axes = event->axis();
    for (const PointerAxis &axis : axes) {
        Q_EMIT device->pointerAxisChanged(axis,
                                          event->scrollValue(axis),
                                          source == PointerAxisSource::Wheel ? event->scrollValueV120(axis) : 0,
                                          source,
                                          device->isNaturalScroll(),
                                          source == PointerAxisSource::Continuous && device->isScrollOnButtonDown(),
                                          event->time(),
                                          device);
    }
    Q_EMIT device->pointerFrame(device);
}

TabletTool *Connection::getOrCreateTool(libinput_tablet_tool *handle)
{
    for (TabletTool *tool : std::as_const(m_tools)) {
        if (tool->handle() == handle) {
            return tool;
        }
    }

    auto tool = new TabletTool(handle);
    tool->moveToThread(thread());
    m_tools.append(tool);

    return tool;
}

void Connection::processEvents()
{
    QMutexLocker locker(&m_mutex);
    while (m_eventQueue.size() != 0) {
        std::unique_ptr<Event> event = std::move(m_eventQueue.front());
        m_eventQueue.pop_front();
        switch (event->type()) {
        case LIBINPUT_EVENT_DEVICE_ADDED: {
            addDevice(event->nativeDevice());
            break;
        }
        case LIBINPUT_EVENT_DEVICE_REMOVED: {
            auto it = std::ranges::find_if(std::as_const(m_devices), [&event](Device *d) {
                return event->device() == d;
            });
            if (it == m_devices.cend()) {
                // we don't know this device
                break;
            }
            auto device = *it;
            m_devices.erase(it);
            Q_EMIT deviceRemoved(device);
            // it may come back with the same name before it is deleted
            device->withdraw();
            device->deleteLater();
            break;
        }
        case LIBINPUT_EVENT_KEYBOARD_KEY: {
            KeyEvent *ke = static_cast<KeyEvent *>(event.get());
            const int seatKeyCount = libinput_event_keyboard_get_seat_key_count(*ke);
            const int keyState = libinput_event_keyboard_get_key_state(*ke);
            if (!Facet::facet_device_press_counts(keyState == LIBINPUT_KEY_STATE_PRESSED, seatKeyCount)) {
                break;
            }
            Q_EMIT ke->device()->keyChanged(ke->key(), ke->state(), ke->time(), ke->device());
            break;
        }
        case LIBINPUT_EVENT_POINTER_SCROLL_WHEEL:
            scroll(static_cast<PointerEvent *>(event.get()), PointerAxisSource::Wheel);
            break;
        case LIBINPUT_EVENT_POINTER_SCROLL_FINGER:
            scroll(static_cast<PointerEvent *>(event.get()), PointerAxisSource::Finger);
            break;
        case LIBINPUT_EVENT_POINTER_SCROLL_CONTINUOUS:
            scroll(static_cast<PointerEvent *>(event.get()), PointerAxisSource::Continuous);
            break;
        case LIBINPUT_EVENT_POINTER_BUTTON: {
            PointerEvent *pe = static_cast<PointerEvent *>(event.get());
            const int seatButtonCount = libinput_event_pointer_get_seat_button_count(*pe);
            const int buttonState = libinput_event_pointer_get_button_state(*pe);
            if (!Facet::facet_device_press_counts(buttonState == LIBINPUT_BUTTON_STATE_PRESSED, seatButtonCount)) {
                break;
            }
            Q_EMIT pe->device()->pointerButtonChanged(pe->button(), pe->buttonState(), pe->time(), pe->device());
            Q_EMIT pe->device()->pointerFrame(pe->device());
            break;
        }
        case LIBINPUT_EVENT_POINTER_MOTION: {
            PointerEvent *pe = static_cast<PointerEvent *>(event.get());
            auto delta = pe->delta();
            auto deltaNonAccel = pe->deltaUnaccelerated();
            auto latestTime = pe->time();
            auto it = m_eventQueue.begin();
            while (it != m_eventQueue.end()) {
                if ((*it)->type() == LIBINPUT_EVENT_POINTER_MOTION) {
                    std::unique_ptr<PointerEvent> p{static_cast<PointerEvent *>(it->release())};
                    delta += p->delta();
                    deltaNonAccel += p->deltaUnaccelerated();
                    latestTime = p->time();
                    it = m_eventQueue.erase(it);
                } else {
                    break;
                }
            }
            Q_EMIT pe->device()->pointerMotion(delta, deltaNonAccel, latestTime, pe->device());
            Q_EMIT pe->device()->pointerFrame(pe->device());
            break;
        }
        case LIBINPUT_EVENT_POINTER_MOTION_ABSOLUTE: {
            PointerEvent *pe = static_cast<PointerEvent *>(event.get());
            if (workspace()) {
                Q_EMIT pe->device()->pointerMotionAbsolute(pe->absolutePos(workspace()->geometry().size()), pe->time(), pe->device());
                Q_EMIT pe->device()->pointerFrame(pe->device());
            }
            break;
        }
        case LIBINPUT_EVENT_TOUCH_DOWN: {
            TouchEvent *te = static_cast<TouchEvent *>(event.get());
            if (const auto globalPos = touchPosition(te)) {
                Q_EMIT te->device()->touchDown(te->id(), *globalPos, te->time(), te->device());
            } else {
                qCWarning(KWIN_LIBINPUT) << "Touch down received for device without an output that is on";
            }
            break;
        }
        case LIBINPUT_EVENT_TOUCH_UP: {
            TouchEvent *te = static_cast<TouchEvent *>(event.get());
            const auto *output = te->device()->output();
            if (!output) {
                break;
            }
            Q_EMIT te->device()->touchUp(te->id(), te->time(), te->device());
            break;
        }
        case LIBINPUT_EVENT_TOUCH_MOTION: {
            TouchEvent *te = static_cast<TouchEvent *>(event.get());
            if (const auto globalPos = touchPosition(te)) {
                Q_EMIT te->device()->touchMotion(te->id(), *globalPos, te->time(), te->device());
            }
            break;
        }
        case LIBINPUT_EVENT_TOUCH_CANCEL: {
            Q_EMIT event->device()->touchCanceled(event->device());
            break;
        }
        case LIBINPUT_EVENT_TOUCH_FRAME: {
            Q_EMIT event->device()->touchFrame(event->device());
            break;
        }
        case LIBINPUT_EVENT_GESTURE_PINCH_BEGIN: {
            PinchGestureEvent *pe = static_cast<PinchGestureEvent *>(event.get());
            Q_EMIT pe->device()->pinchGestureBegin(pe->fingerCount(), pe->time(), pe->device());
            break;
        }
        case LIBINPUT_EVENT_GESTURE_PINCH_UPDATE: {
            PinchGestureEvent *pe = static_cast<PinchGestureEvent *>(event.get());
            Q_EMIT pe->device()->pinchGestureUpdate(pe->scale(), pe->angleDelta(), pe->delta(), pe->time(), pe->device());
            break;
        }
        case LIBINPUT_EVENT_GESTURE_PINCH_END: {
            PinchGestureEvent *pe = static_cast<PinchGestureEvent *>(event.get());
            if (pe->isCancelled()) {
                Q_EMIT pe->device()->pinchGestureCancelled(pe->time(), pe->device());
            } else {
                Q_EMIT pe->device()->pinchGestureEnd(pe->time(), pe->device());
            }
            break;
        }
        case LIBINPUT_EVENT_GESTURE_SWIPE_BEGIN: {
            SwipeGestureEvent *se = static_cast<SwipeGestureEvent *>(event.get());
            Q_EMIT se->device()->swipeGestureBegin(se->fingerCount(), se->time(), se->device());
            break;
        }
        case LIBINPUT_EVENT_GESTURE_SWIPE_UPDATE: {
            SwipeGestureEvent *se = static_cast<SwipeGestureEvent *>(event.get());
            Q_EMIT se->device()->swipeGestureUpdate(se->delta(), se->time(), se->device());
            break;
        }
        case LIBINPUT_EVENT_GESTURE_SWIPE_END: {
            SwipeGestureEvent *se = static_cast<SwipeGestureEvent *>(event.get());
            if (se->isCancelled()) {
                Q_EMIT se->device()->swipeGestureCancelled(se->time(), se->device());
            } else {
                Q_EMIT se->device()->swipeGestureEnd(se->time(), se->device());
            }
            break;
        }
        case LIBINPUT_EVENT_GESTURE_HOLD_BEGIN: {
            HoldGestureEvent *he = static_cast<HoldGestureEvent *>(event.get());
            Q_EMIT he->device()->holdGestureBegin(he->fingerCount(), he->time(), he->device());
            break;
        }
        case LIBINPUT_EVENT_GESTURE_HOLD_END: {
            HoldGestureEvent *he = static_cast<HoldGestureEvent *>(event.get());
            if (he->isCancelled()) {
                Q_EMIT he->device()->holdGestureCancelled(he->time(), he->device());
            } else {
                Q_EMIT he->device()->holdGestureEnd(he->time(), he->device());
            }
            break;
        }
        case LIBINPUT_EVENT_SWITCH_TOGGLE: {
            SwitchEvent *se = static_cast<SwitchEvent *>(event.get());
            Q_EMIT se->device()->switchToggle(se->state(), se->time(), se->device());
            break;
        }
        case LIBINPUT_EVENT_TABLET_TOOL_AXIS: {
            auto *tte = static_cast<TabletToolEvent *>(event.get());
            applyPressureRange(tte);
            if (event->device()->tabletToolIsRelative()) {
                Q_EMIT event->device()->tabletToolAxisEventRelative(tte->delta(),
                                                                    tte->device()->pressureCurve().valueForProgress(tte->pressure()),
                                                                    tte->xTilt(),
                                                                    tte->yTilt(),
                                                                    tte->rotation(),
                                                                    tte->distance(),
                                                                    tte->isTipDown(),
                                                                    tte->sliderPosition(),
                                                                    getOrCreateTool(tte->tool()),
                                                                    tte->time(),
                                                                    tte->device());
            } else {
                Q_EMIT event->device()->tabletToolAxisEvent(tabletToolPosition(tte),
                                                            tte->device()->pressureCurve().valueForProgress(tte->pressure()),
                                                            tte->xTilt(),
                                                            tte->yTilt(),
                                                            tte->rotation(),
                                                            tte->distance(),
                                                            tte->isTipDown(),
                                                            tte->sliderPosition(),
                                                            getOrCreateTool(tte->tool()),
                                                            tte->time(),
                                                            tte->device());
            }
            break;
        }
        case LIBINPUT_EVENT_TABLET_TOOL_PROXIMITY: {
            auto *tte = static_cast<TabletToolEvent *>(event.get());
            applyPressureRange(tte);
            Q_EMIT event->device()->tabletToolProximityEvent(tabletToolPosition(tte),
                                                             tte->xTilt(),
                                                             tte->yTilt(),
                                                             tte->rotation(),
                                                             tte->distance(),
                                                             tte->isNearby(),
                                                             tte->sliderPosition(),
                                                             getOrCreateTool(tte->tool()),
                                                             tte->time(),
                                                             tte->device());
            break;
        }
        case LIBINPUT_EVENT_TABLET_TOOL_TIP: {
            auto *tte = static_cast<TabletToolEvent *>(event.get());
            applyPressureRange(tte);
            Q_EMIT event->device()->tabletToolTipEvent(tabletToolPosition(tte),
                                                       tte->device()->pressureCurve().valueForProgress(tte->pressure()),
                                                       tte->xTilt(),
                                                       tte->yTilt(),
                                                       tte->rotation(),
                                                       tte->distance(),
                                                       tte->isTipDown(),
                                                       tte->sliderPosition(),
                                                       getOrCreateTool(tte->tool()),
                                                       tte->time(),
                                                       tte->device());
            break;
        }
        case LIBINPUT_EVENT_TABLET_TOOL_BUTTON: {
            auto *tabletEvent = static_cast<TabletToolButtonEvent *>(event.get());
            Q_EMIT event->device()->tabletToolButtonEvent(tabletEvent->buttonId(),
                                                          tabletEvent->isButtonPressed(),
                                                          getOrCreateTool(tabletEvent->tool()), tabletEvent->time(), tabletEvent->device());
            break;
        }
        case LIBINPUT_EVENT_TABLET_PAD_BUTTON: {
            auto *tabletEvent = static_cast<TabletPadButtonEvent *>(event.get());
            Q_EMIT event->device()->tabletPadButtonEvent(tabletEvent->buttonId(),
                                                         tabletEvent->isButtonPressed(),
                                                         tabletEvent->group(),
                                                         tabletEvent->mode(),
                                                         tabletEvent->isModeSwitch(),
                                                         tabletEvent->time(), tabletEvent->device());
            break;
        }
        case LIBINPUT_EVENT_TABLET_PAD_RING: {
            auto *tabletEvent = static_cast<TabletPadRingEvent *>(event.get());
            Q_EMIT event->device()->tabletPadRingEvent(tabletEvent->number(),
                                                       tabletEvent->position(),
                                                       tabletEvent->source() == LIBINPUT_TABLET_PAD_RING_SOURCE_FINGER,
                                                       tabletEvent->group(),
                                                       tabletEvent->mode(),
                                                       tabletEvent->time(), tabletEvent->device());
            break;
        }
        case LIBINPUT_EVENT_TABLET_PAD_STRIP: {
            auto *tabletEvent = static_cast<TabletPadStripEvent *>(event.get());
            Q_EMIT event->device()->tabletPadStripEvent(tabletEvent->number(),
                                                        tabletEvent->position(),
                                                        tabletEvent->source() == LIBINPUT_TABLET_PAD_STRIP_SOURCE_FINGER,
                                                        tabletEvent->group(),
                                                        tabletEvent->mode(),
                                                        tabletEvent->time(), tabletEvent->device());
            break;
        }
        case LIBINPUT_EVENT_TABLET_PAD_DIAL: {
            auto *tabletEvent = static_cast<TabletPadDialEvent *>(event.get());
            Q_EMIT event->device()->tabletPadDialEvent(tabletEvent->number(), tabletEvent->delta(), tabletEvent->group(), tabletEvent->time(), tabletEvent->device());
            break;
        }
        default:
            // nothing
            break;
        }
    }
}

void Connection::addDevice(libinput_device *nativeDevice)
{
    auto device = new Device(nativeDevice);
    device->moveToThread(thread());
    m_devices << device;

    applyDeviceConfig(device);
    applyScreenToDevice(device);

    connect(device, &Device::outputNameChanged, this, [this, device] {
        // If the output name changes from something to empty we need to
        // re-run the assignment heuristic so that an output is assigned
        if (device->outputName().isEmpty()) {
            applyScreenToDevice(device);
        }
    });

    Q_EMIT deviceAdded(device);
}

void Connection::updateScreens()
{
    QMutexLocker locker(&m_mutex);
    for (auto device : std::as_const(m_devices)) {
        applyScreenToDevice(device);
    }
}

void Connection::applyScreenToDevice(Device *device)
{
    QMutexLocker locker(&m_mutex);
    const QList<BackendOutput *> outputs = kwinApp()->outputBackend()->outputs();
    if ((!device->isTouch() && !device->isTabletTool()) || outputs.isEmpty()) {
        return;
    }

    // The texts have to stay for as long as the question takes.
    QStringList names;
    for (const BackendOutput *output : outputs) {
        names << output->uuid() << output->name();
    }
    QList<Facet::DeviceScreen> screens;
    for (int i = 0; i < outputs.size(); ++i) {
        screens.append({
            .uuid = names[2 * i],
            .name = names[2 * i + 1],
            .internal = outputs[i]->isInternal(),
            .used = desktopOn(outputs[i]) != nullptr,
            .size = outputs[i]->physicalSize(),
        });
    }
    const QString uuid = device->outputUuid(), name = device->outputName();
    device->setOutput(outputs.value(Facet::facet_device_screen({uuid, name, device->isTouch(), device->size()}, screens.constData(), screens.size())));
}

void Connection::applyDeviceConfig(Device *device)
{
    KConfigGroup defaults = m_config->group(QStringLiteral("Libinput")).group(QStringLiteral("Defaults"));
    if (defaults.isValid()) {
        const QString kinds[] = {QStringLiteral("Keyboard"), QStringLiteral("Touchpad"), QStringLiteral("Pointer")};
        const int kind = Facet::facet_device_group(device->kinds(), {defaults.hasGroup(kinds[0]), defaults.hasGroup(kinds[1]), defaults.hasGroup(kinds[2])});
        device->setDefaultConfig(kind < 0 ? defaults : defaults.group(kinds[kind]));
    }

    // pass configuration to Device
    device->setConfig(m_config->group(QStringLiteral("Libinput")).group(QString::number(device->vendor())).group(QString::number(device->product())).group(device->name()));
    device->loadConfiguration();
}

void Connection::slotKGlobalSettingsNotifyChange(int type, int arg)
{
    if (type == 3 /**SettingsChanged**/ && arg == 0 /** SETTINGS_MOUSE */) {
        m_config->reparseConfiguration();
        for (Device *device : std::as_const(m_devices)) {
            if (device->isPointer()) {
                applyDeviceConfig(device);
            }
        }
    }
}

QList<Device *> Connection::devices() const
{
    return m_devices;
}

QStringList Connection::devicesSysNames() const
{
    QStringList sl;
    for (Device *d : std::as_const(m_devices)) {
        sl.append(d->sysName());
    }
    return sl;
}

QStringList Connection::ListPointers() const
{
    return m_devices
        | std::views::filter(&Device::isPointer)
        | std::views::transform(&Device::sysName)
        | std::ranges::to<QStringList>();
}

QStringList Connection::ListKeyboards() const
{
    return m_devices
        | std::views::filter(&Device::isKeyboard)
        | std::views::transform(&Device::sysName)
        | std::ranges::to<QStringList>();
}

QStringList Connection::ListTouch() const
{
    return m_devices
        | std::views::filter(&Device::isTouch)
        | std::views::transform(&Device::sysName)
        | std::ranges::to<QStringList>();
}

}
}

#include "connection.moc"

#include "moc_connection.cpp"
