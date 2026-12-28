/*
    SPDX-FileCopyrightText: 2018 Marco Martin <notmart@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/
#include "plasmavirtualdesktop.h"
#include "display.h"
#include "tellall.h"
#include "wayland/quirks.h"

#include <QDebug>
#include <QSet>
#include <QTimer>

#include <qwayland-server-org-kde-plasma-virtual-desktop.h>
#include <wayland-server.h>

namespace KWin
{

static const quint32 s_version = 4;

class PlasmaVirtualDesktopInterfacePrivate : public QtWaylandServer::org_kde_plasma_virtual_desktop
{
public:
    PlasmaVirtualDesktopInterfacePrivate(PlasmaVirtualDesktopInterface *q);
    ~PlasmaVirtualDesktopInterfacePrivate();

    PlasmaVirtualDesktopInterface *q;
    QString id;
    QString name;
    uint position = 0;
    bool active = false;
    QSet<QString> activeOnOutputs;

protected:
    void org_kde_plasma_virtual_desktop_bind_resource(Resource *resource) override;
    void org_kde_plasma_virtual_desktop_request_activate(Resource *resource) override;
    void org_kde_plasma_virtual_desktop_request_enter_output(Resource *resource, const QString &output_name) override;
};

class PlasmaVirtualDesktopManagementInterfacePrivate : public QtWaylandServer::org_kde_plasma_virtual_desktop_management
{
public:
    PlasmaVirtualDesktopManagementInterfacePrivate(PlasmaVirtualDesktopManagementInterface *_q, Display *display);

    QTimer doneTimer;
    QList<PlasmaVirtualDesktopInterface *> desktops;
    quint32 rows = 0;
    quint32 columns = 0;
    PlasmaVirtualDesktopManagementInterface *q;

protected:
    void org_kde_plasma_virtual_desktop_management_get_virtual_desktop(Resource *resource, uint32_t id, const QString &desktop_id) override;
    void org_kde_plasma_virtual_desktop_management_request_create_virtual_desktop(Resource *resource, const QString &name, uint32_t position) override;
    void org_kde_plasma_virtual_desktop_management_request_remove_virtual_desktop(Resource *resource, const QString &desktop_id) override;
    void org_kde_plasma_virtual_desktop_management_bind_resource(Resource *resource) override;
};

void PlasmaVirtualDesktopManagementInterfacePrivate::org_kde_plasma_virtual_desktop_management_get_virtual_desktop(Resource *resource,
                                                                                                                   uint32_t id,
                                                                                                                   const QString &desktop_id)
{
    if (const auto desktop = q->desktop(desktop_id)) {
        desktop->d->add(resource->client(), id, resource->version());
    }
}

void PlasmaVirtualDesktopManagementInterfacePrivate::org_kde_plasma_virtual_desktop_management_request_create_virtual_desktop(Resource *resource,
                                                                                                                              const QString &name,
                                                                                                                              uint32_t position)
{
    Q_EMIT q->desktopCreateRequested(name, std::clamp<quint32>(position, 0, desktops.size()));
}

void PlasmaVirtualDesktopManagementInterfacePrivate::org_kde_plasma_virtual_desktop_management_request_remove_virtual_desktop(Resource *resource,
                                                                                                                              const QString &desktop_id)
{
    Q_EMIT q->desktopRemoveRequested(desktop_id);
}

PlasmaVirtualDesktopManagementInterfacePrivate::PlasmaVirtualDesktopManagementInterfacePrivate(PlasmaVirtualDesktopManagementInterface *_q, Display *display)
    : QtWaylandServer::org_kde_plasma_virtual_desktop_management(*display, s_version)
    , q(_q)
{
}

void PlasmaVirtualDesktopManagementInterfacePrivate::org_kde_plasma_virtual_desktop_management_bind_resource(Resource *resource)
{
    quint32 i = 0;
    for (const auto desktop : std::as_const(desktops)) {
        send_desktop_created(resource->handle, desktop->id(), i++);
    }

    if (resource->version() >= ORG_KDE_PLASMA_VIRTUAL_DESKTOP_MANAGEMENT_ROWS_SINCE_VERSION) {
        send_rows(resource->handle, rows);
    }

    send_done(resource->handle);
}

PlasmaVirtualDesktopManagementInterface::PlasmaVirtualDesktopManagementInterface(Display *display, QObject *parent)
    : QObject(parent)
    , d(new PlasmaVirtualDesktopManagementInterfacePrivate(this, display))
{
    d->doneTimer.setSingleShot(true);
    d->doneTimer.setInterval(0);
    connect(&d->doneTimer, &QTimer::timeout, this, [this]() {
        tellAll(*d, 1, [&](wl_resource *to) {
            d->send_done(to);
        });
    });
}

PlasmaVirtualDesktopManagementInterface::~PlasmaVirtualDesktopManagementInterface()
{
    while (!d->desktops.isEmpty()) {
        removeDesktop(d->desktops[0]->id());
    }
}

void PlasmaVirtualDesktopManagementInterface::setRows(quint32 rows)
{
    if (rows != 0 && isNews(d->rows, rows)) {
        tellAll(*d, ORG_KDE_PLASMA_VIRTUAL_DESKTOP_MANAGEMENT_ROWS_SINCE_VERSION, [&](wl_resource *to) {
            d->send_rows(to, rows);
        });
    }
}

PlasmaVirtualDesktopInterface *PlasmaVirtualDesktopManagementInterface::desktop(const QString &id)
{
    const auto it = std::ranges::find_if(d->desktops, [&](const auto desktop) {
        return desktop->id() == id;
    });
    return it != d->desktops.end() ? *it : nullptr;
}

PlasmaVirtualDesktopInterface *PlasmaVirtualDesktopManagementInterface::createDesktop(const QString &id, quint32 position)
{
    if (const auto known = desktop(id)) {
        return known;
    }

    position = std::min<quint32>(position, d->desktops.count());

    auto desktop = new PlasmaVirtualDesktopInterface();
    desktop->d->id = id;
    // activate the first desktop TODO: to be done here?
    desktop->d->active = d->desktops.isEmpty();
    d->desktops.insert(position, desktop);

    tellAll(*d, 1, [&](wl_resource *to) {
        d->send_desktop_created(to, id, position);
    });
    return desktop;
}

void PlasmaVirtualDesktopManagementInterface::removeDesktop(const QString &id)
{
    const auto gone = desktop(id);
    if (!gone) {
        return;
    }
    d->desktops.removeOne(gone);
    delete gone;
    tellAll(*d, 1, [&](wl_resource *to) {
        d->send_desktop_removed(to, id);
    });
}

void PlasmaVirtualDesktopManagementInterface::setActiveDesktopForOutput(const QString &previousDesktopId, const QString &activeDesktopId, const QString &outputName)
{
    if (const auto active = desktop(activeDesktopId)) {
        active->enterOutput(outputName);
    }
    if (const auto previous = desktop(previousDesktopId)) {
        previous->leaveOutput(outputName);
    }
}

QList<PlasmaVirtualDesktopInterface *> PlasmaVirtualDesktopManagementInterface::desktops() const
{
    return d->desktops;
}

void PlasmaVirtualDesktopManagementInterface::scheduleDone()
{
    d->doneTimer.start();
}

//// PlasmaVirtualDesktopInterface

void PlasmaVirtualDesktopInterfacePrivate::org_kde_plasma_virtual_desktop_request_activate(Resource *resource)
{
    Q_EMIT q->activateRequested();
}

void PlasmaVirtualDesktopInterfacePrivate::org_kde_plasma_virtual_desktop_request_enter_output(Resource *resource, const QString &output_name)
{
    Q_EMIT q->enterOutputRequested(output_name);
}

PlasmaVirtualDesktopInterfacePrivate::PlasmaVirtualDesktopInterfacePrivate(PlasmaVirtualDesktopInterface *q)
    : QtWaylandServer::org_kde_plasma_virtual_desktop()
    , q(q)
{
}

PlasmaVirtualDesktopInterfacePrivate::~PlasmaVirtualDesktopInterfacePrivate()
{
    tellAll(*this, 1, [&](wl_resource *to) {
        send_removed(to);
        wl_resource_destroy(to);
    });
}

void PlasmaVirtualDesktopInterfacePrivate::org_kde_plasma_virtual_desktop_bind_resource(Resource *resource)
{
    send_desktop_id(resource->handle, id);

    if (!name.isEmpty()) {
        send_name(resource->handle, truncate(name));
    }

    if (active) {
        send_activated(resource->handle);
    }

    if (resource->version() >= ORG_KDE_PLASMA_VIRTUAL_DESKTOP_POSITION_SINCE_VERSION) {
        send_position(resource->handle, position);
    }

    if (resource->version() >= ORG_KDE_PLASMA_VIRTUAL_DESKTOP_OUTPUT_ENTERED_SINCE_VERSION) {
        for (const auto &outputName : activeOnOutputs) {
            send_output_entered(resource->handle, outputName);
        }
    }

    send_done(resource->handle);
}

PlasmaVirtualDesktopInterface::PlasmaVirtualDesktopInterface()
    : d(new PlasmaVirtualDesktopInterfacePrivate(this))
{
}

PlasmaVirtualDesktopInterface::~PlasmaVirtualDesktopInterface()
{
}

QString PlasmaVirtualDesktopInterface::id() const
{
    return d->id;
}

void PlasmaVirtualDesktopInterface::setName(const QString &name)
{
    if (isNews(d->name, name)) {
        tellAll(*d, 1, [&](wl_resource *to) {
            d->send_name(to, truncate(name));
        });
    }
}

QString PlasmaVirtualDesktopInterface::name() const
{
    return d->name;
}

void PlasmaVirtualDesktopInterface::setActive(bool active)
{
    if (isNews(d->active, active)) {
        tellAll(*d, 1, [&](wl_resource *to) {
            active ? d->send_activated(to) : d->send_deactivated(to);
        });
    }
}

bool PlasmaVirtualDesktopInterface::isActive() const
{
    return d->active;
}

void PlasmaVirtualDesktopInterface::setPosition(uint position)
{
    if (isNews(d->position, position)) {
        tellAll(*d, ORG_KDE_PLASMA_VIRTUAL_DESKTOP_POSITION_SINCE_VERSION, [&](wl_resource *to) {
            d->send_position(to, position);
        });
    }
}

uint PlasmaVirtualDesktopInterface::position() const
{
    return d->position;
}

void PlasmaVirtualDesktopInterface::enterOutput(const QString &outputName)
{
    d->activeOnOutputs.insert(outputName);
    tellAll(*d, ORG_KDE_PLASMA_VIRTUAL_DESKTOP_OUTPUT_ENTERED_SINCE_VERSION, [&](wl_resource *to) {
        d->send_output_entered(to, outputName);
    });
}

void PlasmaVirtualDesktopInterface::leaveOutput(const QString &outputName)
{
    d->activeOnOutputs.remove(outputName);
}

void PlasmaVirtualDesktopInterface::sendDone()
{
    tellAll(*d, 1, [&](wl_resource *to) {
        d->send_done(to);
    });
}

}

#include "moc_plasmavirtualdesktop.cpp"
