/*
    SPDX-FileCopyrightText: 2024 David Redondo <kde@david-redondo.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#include "eisinputcapture.h"

#include "eisinputcapturemanager.h"
#include "eisseat.h"
#include "inputcapture_logging.h"

#include "input.h"
#include "keyboard_input.h"
#include "xkb.h"

#include <QDBusConnection>
#include <QDBusMessage>

namespace KWin
{

static void eis_log_handler(eis *eis, eis_log_priority priority, const char *message, eis_log_context *context)
{
    switch (priority) {
    case EIS_LOG_PRIORITY_DEBUG:
        qCDebug(KWIN_INPUTCAPTURE) << "Libeis:" << message;
        break;
    case EIS_LOG_PRIORITY_INFO:
        qCInfo(KWIN_INPUTCAPTURE) << "Libeis:" << message;
        break;
    case EIS_LOG_PRIORITY_WARNING:
        qCWarning(KWIN_INPUTCAPTURE) << "Libeis:" << message;
        break;
    case EIS_LOG_PRIORITY_ERROR:
        qCritical(KWIN_INPUTCAPTURE) << "Libeis:" << message;
        break;
    }
}

EisInputCapture::EisInputCapture(EisInputCaptureManager *manager, const QString &dbusService, QFlags<eis_device_capability> allowedCapabilities)
    : dbusService(dbusService)
    , m_manager(manager)
    , m_allowedCapabilities(allowedCapabilities)
    , m_eis(eis_new(this))
    , m_socketNotifier(eis_get_fd(m_eis), QSocketNotifier::Read)
{
    eis_setup_backend_fd(m_eis);
    eis_log_set_priority(m_eis, EIS_LOG_PRIORITY_DEBUG);
    eis_log_set_handler(m_eis, eis_log_handler);
    connect(&m_socketNotifier, &QSocketNotifier::activated, this, &EisInputCapture::handleEvents);
    static int counter = 0;
    m_dbusPath = QStringLiteral("/org/kde/KWin/EIS/InputCapture/%1").arg(++counter);
    QDBusConnection::sessionBus().registerObject(m_dbusPath, "org.kde.KWin.EIS.InputCapture", this, QDBusConnection::ExportAllInvokables | QDBusConnection::ExportAllSignals);
}

EisInputCapture::~EisInputCapture()
{
    for (eis_device *device : m_devices) {
        if (device) {
            eis_device_unref(device);
        }
    }
    if (m_seat) {
        eis_seat_unref(m_seat);
    }
    if (m_client) {
        eis_client_disconnect(m_client);
    }
    eis_unref(m_eis);
}

QString EisInputCapture::dbusPath() const
{
    return m_dbusPath;
}

const QList<Facet::RemoteBarrier> &EisInputCapture::barriers() const
{
    return m_barriers;
}

eis_device *EisInputCapture::device(Facet::RemoteDevice kind) const
{
    return m_devices[kind];
}

// libei hears of them in this order
constexpr std::array activationOrder{Facet::RemotePointer, Facet::RemoteKeyboard, Facet::RemoteAbsolute};

void EisInputCapture::activate(uint id, const QPointF &position)
{
    Q_EMIT activated(++m_activationId, id, position);
    for (const auto kind : activationOrder) {
        if (m_devices[kind]) {
            eis_device_start_emulating(m_devices[kind], m_activationId);
            if (kind == Facet::RemoteKeyboard) {
                sendModifiers();
            }
        }
    }
}

void EisInputCapture::sendModifiers()
{
    const auto xkb = input()->keyboard()->xkb();
    const auto state = xkb->modifierState();
    eis_device_keyboard_send_xkb_modifiers(m_devices[Facet::RemoteKeyboard], state.depressed, state.latched, state.locked, xkb->currentLayout());
}

void EisInputCapture::deactivate(const std::optional<QPointF> &releasePosition)
{
    m_manager->deactivate(releasePosition);
    Q_EMIT deactivated(m_activationId);
    for (const auto kind : activationOrder) {
        if (m_devices[kind]) {
            eis_device_stop_emulating(m_devices[kind]);
        }
    }
}

void EisInputCapture::enable(const QList<std::tuple<uint, QPoint, QPoint>> &barriers)
{
    m_barriers.clear();
    m_barriers.reserve(barriers.size());
    for (const auto &[id, p1, p2] : barriers) {
        Facet::RemoteBarrier barrier{};
        if (Facet::facet_remote_barrier(id, p1, p2, barrier)) {
            m_barriers.push_back(barrier);
        }
    }
}

void EisInputCapture::disable()
{
    if (m_manager->activeCapture() == this) {
        deactivate(std::nullopt);
    }
    m_barriers.clear();
    Q_EMIT disabled();
}

void EisInputCapture::release(const QPointF &cursorPosition, bool applyPosition)
{
    if (m_manager->activeCapture() != this) {
        return;
    }
    deactivate(applyPosition ? cursorPosition : std::optional<QPointF>{});
}

QDBusUnixFileDescriptor EisInputCapture::connectToEIS()
{
    return QDBusUnixFileDescriptor(eis_backend_fd_add_client(m_eis));
}

void EisInputCapture::handleEvents()
{
    eis_dispatch(m_eis);
    while (eis_event *const event = eis_get_event(m_eis)) {
        switch (eis_event_get_type(event)) {
        case EIS_EVENT_CLIENT_CONNECT: {
            auto client = eis_event_get_client(event);
            const char *clientName = eis_client_get_name(client);
            if (eis_client_is_sender(client)) {
                qCWarning(KWIN_INPUTCAPTURE) << "disconnecting receiving client" << clientName;
                eis_client_disconnect(client);
                break;
            }
            if (m_client) {
                qCWarning(KWIN_INPUTCAPTURE) << "unexpected client connection" << clientName;
                eis_client_disconnect(client);
                break;
            }
            eis_client_connect(client);

            m_client = client;
            m_seat = newSeat(client, " input capture seat", m_allowedCapabilities);
            qCDebug(KWIN_INPUTCAPTURE) << "New eis client" << clientName;
            break;
        }
        case EIS_EVENT_CLIENT_DISCONNECT: {
            auto client = eis_event_get_client(event);
            if (client != m_client) {
                break;
            }
            qCDebug(KWIN_INPUTCAPTURE) << "Client disconnected" << eis_client_get_name(client);
            // Touches still need the client when they end
            if (m_manager->activeCapture() == this) {
                m_manager->deactivate();
            }
            eis_event_unref(event);
            eis_seat_unref(std::exchange(m_seat, nullptr));
            eis_client_unref(std::exchange(m_client, nullptr));
            m_manager->removeInputCapture(QDBusObjectPath(m_dbusPath));
            return;
        }
        case EIS_EVENT_SEAT_BIND: {
            auto seat = eis_event_get_seat(event);
            qCDebug(KWIN_INPUTCAPTURE) << "Client" << eis_client_get_name(eis_event_get_client(event)) << "bound to seat" << eis_seat_get_name(seat);
            for (uint32_t kind = 0; kind < m_devices.size(); ++kind) {
                auto &device = m_devices[kind];
                if (wantsDevice(event, Facet::facet_remote_kinds()[kind])) {
                    if (!device) {
                        device = newDevice(seat, "capture", Facet::facet_remote_kinds()[kind], m_manager->keyMap(), false);
                        eis_device_add(device);
                        eis_device_resume(device);
                    }
                } else if (device) {
                    eis_device_remove(device);
                    eis_device_unref(std::exchange(device, nullptr));
                }
            }
            break;
        }
        case EIS_EVENT_DEVICE_CLOSED: {
            auto device = eis_event_get_device(event);
            qCDebug(KWIN_INPUTCAPTURE) << "Device" << eis_device_get_name(device) << "closed by client";
            // It may have been given back a moment ago
            const auto ours = std::ranges::find(m_devices, device);
            if (ours != m_devices.end()) {
                *ours = nullptr;
                eis_device_remove(device);
                eis_device_unref(device);
            }
            break;
        }
        default:
            qCDebug(KWIN_INPUTCAPTURE) << "Unexpected event" << eis_event_get_type(event);
            break;
        }
        eis_event_unref(event);
    }
}

}
