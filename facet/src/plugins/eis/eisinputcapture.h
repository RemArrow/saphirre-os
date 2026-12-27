/*
    SPDX-FileCopyrightText: 2024 David Redondo <kde@david-redondo.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#pragma once

#include <QDBusContext>
#include <QDBusUnixFileDescriptor>
#include <QObject>
#include <QSocketNotifier>

#include "eisinputcapturemanager.h"
#include "facet/remote.h"

#include <libeis.h>

#include <memory>

namespace KWin
{

class EisInputCapture : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.kde.KWin.EIS.InputCapture")

public:
    EisInputCapture(EisInputCaptureManager *manager, const QString &dbusService, QFlags<eis_device_capability> allowedCapabilities);
    ~EisInputCapture();

    const QString dbusService;

    const QList<Facet::RemoteBarrier> &barriers() const;
    QString dbusPath() const;

    eis_device *device(Facet::RemoteDevice kind) const;

    void activate(uint id, const QPointF &position);
    // The keyboard must be there.
    void sendModifiers();

    Q_INVOKABLE QDBusUnixFileDescriptor connectToEIS();
    Q_INVOKABLE void enable(const QList<std::tuple<uint, QPoint, QPoint>> &barriers);
    Q_INVOKABLE void disable();
    Q_INVOKABLE void release(const QPointF &cursorPosition, bool applyPosition);
Q_SIGNALS:
    void disabled();
    void activated(uint activationId, uint id, const QPointF &cursorPosition);
    void deactivated(uint activationId);

private:
    void handleEvents();
    void deactivate(const std::optional<QPointF> &releasePosition);

    EisInputCaptureManager *m_manager;
    QList<Facet::RemoteBarrier> m_barriers;
    QString m_dbusPath;
    QFlags<eis_device_capability> m_allowedCapabilities;
    eis *m_eis;
    QSocketNotifier m_socketNotifier;
    eis_client *m_client = nullptr;
    eis_seat *m_seat = nullptr;
    std::array<eis_device *, Facet::RemoteText> m_devices{}; // all but text
    uint m_activationId = 0;
};

}
