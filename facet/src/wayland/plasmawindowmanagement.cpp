/*
    SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/
#include "plasmawindowmanagement.h"
#include "display.h"
#include "output.h"
#include "surface.h"
#include "tellall.h"
#include "utils/common.h"
#include "wayland/quirks.h"

#include <QFile>
#include <QHash>
#include <QIcon>
#include <QList>
#include <QPointer>
#include <QThreadPool>
#include <QUuid>

#include <qwayland-server-plasma-window-management.h>

#include <cerrno>
#include <cstring>
#include <fcntl.h>

namespace KWin
{

static const quint32 s_version = 21;
static const quint32 s_activationVersion = 1;

class PlasmaWindowManagementInterfacePrivate : public QtWaylandServer::org_kde_plasma_window_management
{
public:
    PlasmaWindowManagementInterfacePrivate(PlasmaWindowManagementInterface *_q, Display *display);
    void announce(wl_resource *resource, PlasmaWindowInterface *window);
    void sendStackingOrder(wl_resource *resource);
    void sendStackingOrderUuids(wl_resource *resource);
    void give(Resource *resource, uint32_t id, auto &&isIt);

    PlasmaWindowManagementInterface::ShowingDesktopState state = PlasmaWindowManagementInterface::ShowingDesktopState::Disabled;
    QList<PlasmaWindowInterface *> windows;
    quint32 windowIdCounter = 0;
    QList<quint32> stackingOrder;
    QList<QString> stackingOrderUuids;
    PlasmaWindowManagementInterface *q;

protected:
    void org_kde_plasma_window_management_bind_resource(Resource *resource) override;
    void org_kde_plasma_window_management_show_desktop(Resource *resource, uint32_t state) override;
    void org_kde_plasma_window_management_get_window(Resource *resource, uint32_t id, uint32_t internal_window_id) override;
    void org_kde_plasma_window_management_get_window_by_uuid(Resource *resource, uint32_t id, const QString &internal_window_uuid) override;
    void org_kde_plasma_window_management_get_stacking_order(Resource *resource, uint32_t id) override;
};

class PlasmaWindowInterfacePrivate : public QtWaylandServer::org_kde_plasma_window
{
public:
    PlasmaWindowInterfacePrivate(PlasmaWindowManagementInterface *wm, PlasmaWindowInterface *q);

    class PlasmaWindowResource : public QtWaylandServer::org_kde_plasma_window::Resource
    {
    public:
        QtWaylandServer::org_kde_plasma_window_management::Resource *wmResource = nullptr;
    };

    void setState(org_kde_plasma_window_management_state flag, bool set);
    void sendInitialState(Resource *resource);
    wl_resource *resourceForParent(PlasmaWindowInterface *parent, Resource *child) const;
    quint32 windowId = 0;
    QHash<SurfaceInterface *, Rect> minimizedGeometries;
    PlasmaWindowManagementInterface *wm;

    PlasmaWindowInterface *parentWindow = nullptr;
    QMetaObject::Connection parentWindowDestroyConnection;
    QStringList plasmaVirtualDesktops;
    QStringList plasmaActivities;
    Rect geometry;
    PlasmaWindowInterface *q;
    QString m_title;
    QString m_appId;
    quint32 m_pid = 0;
    QString m_themedIconName;
    QString m_appServiceName;
    QString m_appObjectPath;
    QIcon m_icon;
    quint32 m_state = 0;
    QString uuid;
    QString m_resourceName;
    Rect clientGeometry;
    bool mapped = false;

protected:
    Resource *org_kde_plasma_window_allocate() override;
    void org_kde_plasma_window_set_state(Resource *resource, uint32_t flags, uint32_t state) override;
    void org_kde_plasma_window_set_virtual_desktop(Resource *resource, uint32_t number) override;
    void org_kde_plasma_window_set_minimized_geometry(Resource *resource, wl_resource *panel, uint32_t x, uint32_t y, uint32_t width, uint32_t height) override;
    void org_kde_plasma_window_unset_minimized_geometry(Resource *resource, wl_resource *panel) override;
    void org_kde_plasma_window_close(Resource *resource) override;
    void org_kde_plasma_window_request_move(Resource *resource) override;
    void org_kde_plasma_window_request_resize(Resource *resource) override;
    void org_kde_plasma_window_destroy(Resource *resource) override;
    void org_kde_plasma_window_get_icon(Resource *resource, int32_t fd) override;
    void org_kde_plasma_window_request_enter_virtual_desktop(Resource *resource, const QString &id) override;
    void org_kde_plasma_window_request_enter_new_virtual_desktop(Resource *resource) override;
    void org_kde_plasma_window_request_leave_virtual_desktop(Resource *resource, const QString &id) override;
    void org_kde_plasma_window_request_enter_activity(Resource *resource, const QString &id) override;
    void org_kde_plasma_window_request_leave_activity(Resource *resource, const QString &id) override;
    void org_kde_plasma_window_send_to_output(Resource *resource, struct wl_resource *output) override;
};

PlasmaWindowManagementInterfacePrivate::PlasmaWindowManagementInterfacePrivate(PlasmaWindowManagementInterface *_q, Display *display)
    : QtWaylandServer::org_kde_plasma_window_management(*display, s_version)
    , q(_q)
{
}

void PlasmaWindowManagementInterfacePrivate::announce(wl_resource *resource, PlasmaWindowInterface *window)
{
    if (wl_resource_get_version(resource) >= ORG_KDE_PLASMA_WINDOW_MANAGEMENT_WINDOW_WITH_UUID_SINCE_VERSION) {
        send_window_with_uuid(resource, window->d->windowId, window->d->uuid);
    } else {
        send_window(resource, window->d->windowId);
    }
}

void PlasmaWindowManagementInterfacePrivate::sendStackingOrder(wl_resource *resource)
{
    if (wl_resource_get_version(resource) >= ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STACKING_ORDER_CHANGED_SINCE_VERSION
        && wl_resource_get_version(resource) < ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STACKING_ORDER_CHANGED_2_SINCE_VERSION) {
        send_stacking_order_changed(resource, QByteArray::fromRawData(reinterpret_cast<const char *>(stackingOrder.constData()), sizeof(uint32_t) * stackingOrder.size()));
    }
}

void PlasmaWindowManagementInterfacePrivate::sendStackingOrderUuids(wl_resource *resource)
{
    if (wl_resource_get_version(resource) >= ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STACKING_ORDER_UUID_CHANGED_SINCE_VERSION
        && wl_resource_get_version(resource) < ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STACKING_ORDER_CHANGED_2_SINCE_VERSION) {
        send_stacking_order_uuid_changed(resource, stackingOrderUuids.join(QLatin1Char(';')));
    }
}

void PlasmaWindowManagementInterfacePrivate::org_kde_plasma_window_management_bind_resource(Resource *resource)
{
    for (const auto window : std::as_const(windows)) {
        announce(resource->handle, window);
    }
    sendStackingOrder(resource->handle);
    sendStackingOrderUuids(resource->handle);
}

void PlasmaWindowManagementInterfacePrivate::org_kde_plasma_window_management_show_desktop(Resource *resource, uint32_t state)
{
    using enum PlasmaWindowManagementInterface::ShowingDesktopState;
    Q_EMIT q->requestChangeShowingDesktop(state == ORG_KDE_PLASMA_WINDOW_MANAGEMENT_SHOW_DESKTOP_ENABLED ? Enabled : Disabled);
}

void PlasmaWindowManagementInterfacePrivate::give(Resource *resource, uint32_t id, auto &&isIt)
{
    const auto it = std::ranges::find_if(windows, isIt);
    if (it != windows.end()) {
        auto windowResource = (*it)->d->add(resource->client(), id, resource->version());
        static_cast<PlasmaWindowInterfacePrivate::PlasmaWindowResource *>(windowResource)->wmResource = resource;
        (*it)->d->sendInitialState(windowResource);
    } else {
        // create a temp window just for the resource, bind then immediately delete it, sending an unmap event
        PlasmaWindowInterface window(q, q);
        window.d->sendInitialState(window.d->add(resource->client(), id, resource->version()));
    }
}

void PlasmaWindowManagementInterfacePrivate::org_kde_plasma_window_management_get_window(Resource *resource, uint32_t id, uint32_t internal_window_id)
{
    give(resource, id, [&](const PlasmaWindowInterface *window) {
        return window->d->windowId == internal_window_id;
    });
}

void PlasmaWindowManagementInterfacePrivate::org_kde_plasma_window_management_get_window_by_uuid(Resource *resource, uint32_t id, const QString &internal_window_uuid)
{
    give(resource, id, [&](const PlasmaWindowInterface *window) {
        return window->d->uuid == internal_window_uuid;
    });
}

void PlasmaWindowManagementInterfacePrivate::org_kde_plasma_window_management_get_stacking_order(Resource *resource, uint32_t id)
{
    wl_resource *stackingOrder = wl_resource_create(resource->client(), &org_kde_plasma_stacking_order_interface, resource->version(), id);
    for (const auto &uuid : std::as_const(stackingOrderUuids)) {
        org_kde_plasma_stacking_order_send_window(stackingOrder, uuid.toUtf8().constData());
    }
    org_kde_plasma_stacking_order_send_done(stackingOrder);
    wl_resource_destroy(stackingOrder);
}

PlasmaWindowManagementInterface::PlasmaWindowManagementInterface(Display *display, QObject *parent)
    : QObject(parent)
    , d(new PlasmaWindowManagementInterfacePrivate(this, display))
{
}

PlasmaWindowManagementInterface::~PlasmaWindowManagementInterface() = default;

void PlasmaWindowManagementInterface::setShowingDesktopState(PlasmaWindowManagementInterface::ShowingDesktopState state)
{
    if (isNews(d->state, state)) {
        const bool enabled = state == ShowingDesktopState::Enabled;
        tellAll(*d, 1, [&](wl_resource *to) {
            d->send_show_desktop_changed(to, enabled ? d->show_desktop_enabled : d->show_desktop_disabled);
        });
    }
}

PlasmaWindowInterface *PlasmaWindowManagementInterface::createWindow(QObject *parent, const QUuid &uuid)
{
    PlasmaWindowInterface *window = new PlasmaWindowInterface(this, parent);

    window->d->uuid = uuid.toString();
    window->d->windowId = ++d->windowIdCounter; // NOTE the window id is deprecated

    tellAll(*d, 1, [&](wl_resource *to) {
        d->announce(to, window);
    });
    d->windows << window;
    connect(window, &QObject::destroyed, this, [this, window] {
        d->windows.removeAll(window);
    });
    return window;
}

QList<PlasmaWindowInterface *> PlasmaWindowManagementInterface::windows() const
{
    return d->windows;
}

void PlasmaWindowManagementInterface::setStackingOrder(const QList<quint32> &stackingOrder)
{
    if (isNews(d->stackingOrder, stackingOrder)) {
        tellAll(*d, 1, [&](wl_resource *to) {
            d->sendStackingOrder(to);
        });
    }
}

void PlasmaWindowManagementInterface::setStackingOrderUuids(const QList<QString> &stackingOrderUuids)
{
    if (isNews(d->stackingOrderUuids, stackingOrderUuids)) {
        tellAll(*d, 1, [&](wl_resource *to) {
            d->sendStackingOrderUuids(to);
        });
        tellAll(*d, ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STACKING_ORDER_CHANGED_2_SINCE_VERSION, [&](wl_resource *to) {
            d->send_stacking_order_changed_2(to);
        });
    }
}

//////PlasmaWindow
PlasmaWindowInterfacePrivate::PlasmaWindowInterfacePrivate(PlasmaWindowManagementInterface *wm, PlasmaWindowInterface *q)
    : QtWaylandServer::org_kde_plasma_window()
    , wm(wm)
    , q(q)
{
}

QtWaylandServer::org_kde_plasma_window::Resource *PlasmaWindowInterfacePrivate::org_kde_plasma_window_allocate()
{
    return new PlasmaWindowResource;
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void PlasmaWindowInterfacePrivate::sendInitialState(Resource *resource)
{
    for (const auto &desk : std::as_const(plasmaVirtualDesktops)) {
        if (resource->version() >= ORG_KDE_PLASMA_WINDOW_VIRTUAL_DESKTOP_ENTERED_SINCE_VERSION) {
            send_virtual_desktop_entered(resource->handle, desk);
        }
    }
    for (const auto &activity : std::as_const(plasmaActivities)) {
        if (resource->version() >= ORG_KDE_PLASMA_WINDOW_ACTIVITY_ENTERED_SINCE_VERSION) {
            send_activity_entered(resource->handle, activity);
        }
    }
    if (!m_appId.isEmpty()) {
        send_app_id_changed(resource->handle, truncate(m_appId));
    }
    if (m_pid != 0 && resource->version() >= ORG_KDE_PLASMA_WINDOW_PID_CHANGED_SINCE_VERSION) {
        send_pid_changed(resource->handle, m_pid);
    }
    if (!m_title.isEmpty()) {
        send_title_changed(resource->handle, truncate(m_title));
    }
    if ((!m_appObjectPath.isEmpty() || !m_appServiceName.isEmpty()) && resource->version() >= ORG_KDE_PLASMA_WINDOW_APPLICATION_MENU_SINCE_VERSION) {
        send_application_menu(resource->handle, m_appServiceName, m_appObjectPath);
    }
    send_state_changed(resource->handle, m_state);
    if (!m_themedIconName.isEmpty()) {
        send_themed_icon_name_changed(resource->handle, m_themedIconName);
    } else if (!m_icon.isNull()) {
        if (resource->version() >= ORG_KDE_PLASMA_WINDOW_ICON_CHANGED_SINCE_VERSION) {
            send_icon_changed(resource->handle);
        }
    }

    if (resource->version() >= ORG_KDE_PLASMA_WINDOW_PARENT_WINDOW_SINCE_VERSION) {
        send_parent_window(resource->handle, resourceForParent(parentWindow, resource));
    }

    if (geometry.isValid() && resource->version() >= ORG_KDE_PLASMA_WINDOW_GEOMETRY_SINCE_VERSION) {
        send_geometry(resource->handle, geometry.x(), geometry.y(), geometry.width(), geometry.height());
    }

    if (!m_resourceName.isEmpty()) {
        if (resource->version() >= ORG_KDE_PLASMA_WINDOW_RESOURCE_NAME_CHANGED_SINCE_VERSION) {
            send_resource_name_changed(resource->handle, m_resourceName);
        }
    }

    if (clientGeometry.isValid() && resource->version() >= ORG_KDE_PLASMA_WINDOW_CLIENT_GEOMETRY_SINCE_VERSION) {
        send_client_geometry(resource->handle, clientGeometry.x(), clientGeometry.y(), clientGeometry.width(), clientGeometry.height());
    }

    if (resource->version() >= ORG_KDE_PLASMA_WINDOW_MAPPED_SINCE_VERSION) {
        if (mapped) {
            send_mapped(resource->handle);
        }
    }

    if (resource->version() >= ORG_KDE_PLASMA_WINDOW_INITIAL_STATE_SINCE_VERSION) {
        send_initial_state(resource->handle);
    }
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_get_icon(Resource *resource, int32_t fd)
{
    // A program that doesn't read keeps its thread waiting. So nothing else uses these, and nobody waits for them at the end.
    static const auto threads = new QThreadPool;
    threads->start([fd, icon = m_icon]() {
        const int flags = fcntl(fd, F_GETFL);
        if (flags == -1 || fcntl(fd, F_SETFL, flags & ~O_NONBLOCK) == -1) {
            qCWarning(KWIN_CORE) << Q_FUNC_INFO << "failed to make fd blocking:" << strerror(errno);
            close(fd);
            return;
        }

        QFile file;
        if (!file.open(fd, QIODevice::WriteOnly, QFileDevice::AutoCloseHandle)) {
            close(fd);
            qCWarning(KWIN_CORE) << Q_FUNC_INFO << "failed to open file:" << file.errorString();
            return;
        }
        QDataStream ds(&file);
        ds << icon;
        file.close();
    });
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_request_enter_virtual_desktop(Resource *resource, const QString &id)
{
    Q_EMIT q->enterPlasmaVirtualDesktopRequested(id);
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_request_enter_new_virtual_desktop(Resource *resource)
{
    Q_EMIT q->enterNewPlasmaVirtualDesktopRequested();
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_request_leave_virtual_desktop(Resource *resource, const QString &id)
{
    Q_EMIT q->leavePlasmaVirtualDesktopRequested(id);
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_request_enter_activity(Resource *resource, const QString &id)
{
    Q_EMIT q->enterPlasmaActivityRequested(id);
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_request_leave_activity(Resource *resource, const QString &id)
{
    Q_EMIT q->leavePlasmaActivityRequested(id);
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_send_to_output(Resource *resource, struct wl_resource *output)
{
    // The program may not have heard yet that this screen is gone.
    if (const auto screen = OutputInterface::get(output); screen && screen->handle()) {
        Q_EMIT q->sendToOutput(screen);
    }
}

void PlasmaWindowInterfacePrivate::setState(org_kde_plasma_window_management_state flag, bool set)
{
    if (isNews(m_state, set ? m_state | flag : m_state & ~flag)) {
        tellAll(*this, 1, [&](wl_resource *to) {
            send_state_changed(to, m_state);
        });
    }
}

wl_resource *PlasmaWindowInterfacePrivate::resourceForParent(PlasmaWindowInterface *parent, Resource *child) const
{
    if (!parent) {
        return nullptr;
    }

    const auto parentResource = parent->d->resourceMap();

    for (auto resource : parentResource) {
        if (static_cast<PlasmaWindowResource *>(child)->wmResource == static_cast<PlasmaWindowResource *>(resource)->wmResource) {
            return resource->handle;
        }
    }
    return nullptr;
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_close(Resource *resource)
{
    Q_EMIT q->closeRequested();
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_request_move(Resource *resource)
{
    Q_EMIT q->moveRequested();
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_request_resize(Resource *resource)
{
    Q_EMIT q->resizeRequested();
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_set_virtual_desktop(Resource *resource, uint32_t number)
{
    // This method is intentionally left blank.
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_set_state(Resource *resource, uint32_t flags, uint32_t state)
{
    using Window = PlasmaWindowInterface;
    // In the order in which the window hears of them
    static constexpr std::pair<uint32_t, void (Window::*)(bool)> wishes[] = {
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_ACTIVE, &Window::activeRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_MINIMIZED, &Window::minimizedRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_MAXIMIZED, &Window::maximizedRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_FULLSCREEN, &Window::fullscreenRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_KEEP_ABOVE, &Window::keepAboveRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_KEEP_BELOW, &Window::keepBelowRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_DEMANDS_ATTENTION, &Window::demandsAttentionRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_CLOSEABLE, &Window::closeableRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_MINIMIZABLE, &Window::minimizeableRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_MAXIMIZABLE, &Window::maximizeableRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_FULLSCREENABLE, &Window::fullscreenableRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_SKIPTASKBAR, &Window::skipTaskbarRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_SKIPSWITCHER, &Window::skipSwitcherRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_SHADEABLE, &Window::shadeableRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_SHADED, &Window::shadedRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_MOVABLE, &Window::movableRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_RESIZABLE, &Window::resizableRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_VIRTUAL_DESKTOP_CHANGEABLE, &Window::virtualDesktopChangeableRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_NO_BORDER, &Window::noBorderRequested},
        {ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_EXCLUDE_FROM_CAPTURE, &Window::excludeFromCaptureRequested},
    };
    for (const auto &[flag, wish] : wishes) {
        if (flags & flag) {
            Q_EMIT(q->*wish)(state & flag);
        }
    }
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_set_minimized_geometry(Resource *resource, wl_resource *panel, uint32_t x, uint32_t y, uint32_t width, uint32_t height)
{
    SurfaceInterface *panelSurface = SurfaceInterface::get(panel);
    const Rect geometry(x, y, width, height);
    if (!panelSurface || minimizedGeometries.value(panelSurface) == geometry) {
        return;
    }
    if (!minimizedGeometries.contains(panelSurface)) {
        QObject::connect(panelSurface, &QObject::destroyed, q, [this, panelSurface]() {
            minimizedGeometries.remove(panelSurface);
            Q_EMIT q->minimizedGeometriesChanged();
        });
    }
    minimizedGeometries[panelSurface] = geometry;
    Q_EMIT q->minimizedGeometriesChanged();
}

void PlasmaWindowInterfacePrivate::org_kde_plasma_window_unset_minimized_geometry(Resource *resource, wl_resource *panel)
{
    SurfaceInterface *panelSurface = SurfaceInterface::get(panel);
    if (panelSurface && minimizedGeometries.remove(panelSurface)) {
        QObject::disconnect(panelSurface, &QObject::destroyed, q, nullptr);
        Q_EMIT q->minimizedGeometriesChanged();
    }
}

PlasmaWindowInterface::PlasmaWindowInterface(PlasmaWindowManagementInterface *wm, QObject *parent)
    : QObject(parent)
    , d(new PlasmaWindowInterfacePrivate(wm, this))
{
}

PlasmaWindowInterface::~PlasmaWindowInterface()
{
    tellAll(*d, 1, [&](wl_resource *to) {
        d->send_unmapped(to);
    });
}

void PlasmaWindowInterface::map()
{
    Q_ASSERT(!d->mapped);
    d->mapped = true;

    tellAll(*d, ORG_KDE_PLASMA_WINDOW_MAPPED_SINCE_VERSION, [&](wl_resource *to) {
        d->send_mapped(to);
    });
}

void PlasmaWindowInterface::setAppId(const QString &appId)
{
    if (isNews(d->m_appId, appId)) {
        tellAll(*d, 1, [&](wl_resource *to) {
            d->send_app_id_changed(to, truncate(appId));
        });
    }
}

void PlasmaWindowInterface::setPid(quint32 pid)
{
    if (isNews(d->m_pid, pid)) {
        tellAll(*d, ORG_KDE_PLASMA_WINDOW_PID_CHANGED_SINCE_VERSION, [&](wl_resource *to) {
            d->send_pid_changed(to, pid);
        });
    }
}

void PlasmaWindowInterface::setTitle(const QString &title)
{
    if (isNews(d->m_title, title)) {
        tellAll(*d, 1, [&](wl_resource *to) {
            d->send_title_changed(to, truncate(title));
        });
    }
}

QHash<SurfaceInterface *, Rect> PlasmaWindowInterface::minimizedGeometries() const
{
    return d->minimizedGeometries;
}

void PlasmaWindowInterface::setActive(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_ACTIVE, set);
}

void PlasmaWindowInterface::setFullscreen(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_FULLSCREEN, set);
}

void PlasmaWindowInterface::setKeepAbove(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_KEEP_ABOVE, set);
}

void PlasmaWindowInterface::setKeepBelow(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_KEEP_BELOW, set);
}

void PlasmaWindowInterface::setMaximized(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_MAXIMIZED, set);
}

void PlasmaWindowInterface::setMinimized(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_MINIMIZED, set);
}

void PlasmaWindowInterface::setOnAllDesktops(bool set)
{
    // the deprecated vd management
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_ON_ALL_DESKTOPS, set);
}

void PlasmaWindowInterface::setDemandsAttention(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_DEMANDS_ATTENTION, set);
}

void PlasmaWindowInterface::setCloseable(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_CLOSEABLE, set);
}

void PlasmaWindowInterface::setFullscreenable(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_FULLSCREENABLE, set);
}

void PlasmaWindowInterface::setMaximizeable(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_MAXIMIZABLE, set);
}

void PlasmaWindowInterface::setMinimizeable(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_MINIMIZABLE, set);
}

void PlasmaWindowInterface::setSkipTaskbar(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_SKIPTASKBAR, set);
}

void PlasmaWindowInterface::setSkipSwitcher(bool skip)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_SKIPSWITCHER, skip);
}

void PlasmaWindowInterface::setIcon(const QIcon &icon)
{
    d->m_icon = icon;
    if (isNews(d->m_themedIconName, icon.name())) {
        tellAll(*d, 1, [&](wl_resource *to) {
            d->send_themed_icon_name_changed(to, d->m_themedIconName);
        });
    }
    tellAll(*d, ORG_KDE_PLASMA_WINDOW_ICON_CHANGED_SINCE_VERSION, [&](wl_resource *to) {
        d->send_icon_changed(to);
    });
}

void PlasmaWindowInterface::setResourceName(const QString &resourceName)
{
    if (isNews(d->m_resourceName, resourceName)) {
        tellAll(*d, ORG_KDE_PLASMA_WINDOW_RESOURCE_NAME_CHANGED_SINCE_VERSION, [&](wl_resource *to) {
            d->send_resource_name_changed(to, resourceName);
        });
    }
}

void PlasmaWindowInterface::addPlasmaVirtualDesktop(const QString &id)
{
    // don't add a desktop we're not sure it exists
    if (d->plasmaVirtualDesktops.contains(id)) {
        return;
    }

    if (d->plasmaVirtualDesktops.isEmpty()) {
        setOnAllDesktops(false);
    }

    d->plasmaVirtualDesktops << id;

    tellAll(*d, ORG_KDE_PLASMA_WINDOW_VIRTUAL_DESKTOP_ENTERED_SINCE_VERSION, [&](wl_resource *to) {
        d->send_virtual_desktop_entered(to, id);
    });
}

void PlasmaWindowInterface::removePlasmaVirtualDesktop(const QString &id)
{
    if (!d->plasmaVirtualDesktops.contains(id)) {
        return;
    }

    d->plasmaVirtualDesktops.removeAll(id);
    tellAll(*d, ORG_KDE_PLASMA_WINDOW_VIRTUAL_DESKTOP_LEFT_SINCE_VERSION, [&](wl_resource *to) {
        d->send_virtual_desktop_left(to, id);
    });

    // we went on all desktops
    if (d->plasmaVirtualDesktops.isEmpty()) {
        setOnAllDesktops(true);
    }
}

QStringList PlasmaWindowInterface::plasmaVirtualDesktops() const
{
    return d->plasmaVirtualDesktops;
}

void PlasmaWindowInterface::addPlasmaActivity(const QString &id)
{
    if (d->plasmaActivities.contains(id)) {
        return;
    }

    d->plasmaActivities << id;

    tellAll(*d, ORG_KDE_PLASMA_WINDOW_ACTIVITY_ENTERED_SINCE_VERSION, [&](wl_resource *to) {
        d->send_activity_entered(to, id);
    });
}

void PlasmaWindowInterface::removePlasmaActivity(const QString &id)
{
    if (!d->plasmaActivities.removeOne(id)) {
        return;
    }

    tellAll(*d, ORG_KDE_PLASMA_WINDOW_ACTIVITY_LEFT_SINCE_VERSION, [&](wl_resource *to) {
        d->send_activity_left(to, id);
    });
}

QStringList PlasmaWindowInterface::plasmaActivities() const
{
    return d->plasmaActivities;
}

void PlasmaWindowInterface::setShadeable(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_SHADEABLE, set);
}

void PlasmaWindowInterface::setShaded(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_SHADED, set);
}

void PlasmaWindowInterface::setMovable(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_MOVABLE, set);
}

void PlasmaWindowInterface::setResizable(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_RESIZABLE, set);
}

void PlasmaWindowInterface::setVirtualDesktopChangeable(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_VIRTUAL_DESKTOP_CHANGEABLE, set);
}

void PlasmaWindowInterface::setNoBorder(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_NO_BORDER, set);
}

void PlasmaWindowInterface::setCanSetNoBorder(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_CAN_SET_NO_BORDER, set);
}

void PlasmaWindowInterface::setExcludeFromCapture(bool set)
{
    d->setState(ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_EXCLUDE_FROM_CAPTURE, set);
}

void PlasmaWindowInterface::setParentWindow(PlasmaWindowInterface *parentWindow)
{
    if (d->parentWindow == parentWindow) {
        return;
    }
    disconnect(d->parentWindowDestroyConnection);
    d->parentWindow = parentWindow;
    if (parentWindow) {
        d->parentWindowDestroyConnection = connect(parentWindow, &QObject::destroyed, this, [this] {
            setParentWindow(nullptr);
        });
    }
    const auto resources = d->resourceMap();
    for (const auto resource : resources) {
        if (resource->version() >= ORG_KDE_PLASMA_WINDOW_PARENT_WINDOW_SINCE_VERSION) {
            d->send_parent_window(resource->handle, d->resourceForParent(parentWindow, resource));
        }
    }
}

void PlasmaWindowInterface::setGeometry(const Rect &geometry)
{
    if (isNews(d->geometry, geometry) && geometry.isValid()) {
        tellAll(*d, ORG_KDE_PLASMA_WINDOW_GEOMETRY_SINCE_VERSION, [&](wl_resource *to) {
            d->send_geometry(to, geometry.x(), geometry.y(), geometry.width(), geometry.height());
        });
    }
}

void PlasmaWindowInterface::setApplicationMenuPaths(const QString &serviceName, const QString &objectPath)
{
    // Both, not only the first one that is news
    if (isNews(d->m_appServiceName, serviceName) | isNews(d->m_appObjectPath, objectPath)) {
        tellAll(*d, ORG_KDE_PLASMA_WINDOW_APPLICATION_MENU_SINCE_VERSION, [&](wl_resource *to) {
            d->send_application_menu(to, serviceName, objectPath);
        });
    }
}

quint32 PlasmaWindowInterface::internalId() const
{
    return d->windowId;
}

QString PlasmaWindowInterface::uuid() const
{
    return d->uuid;
}

class PlasmaWindowActivationFeedbackInterfacePrivate : public QtWaylandServer::org_kde_plasma_activation_feedback
{
public:
    explicit PlasmaWindowActivationFeedbackInterfacePrivate(Display *display);

protected:
    void org_kde_plasma_activation_feedback_destroy(Resource *resource) override;
};

class PlasmaWindowActivationInterfacePrivate : public QtWaylandServer::org_kde_plasma_activation
{
public:
    explicit PlasmaWindowActivationInterfacePrivate(PlasmaWindowActivationInterface *q)
        : QtWaylandServer::org_kde_plasma_activation()
        , q(q)
    {
    }

    PlasmaWindowActivationInterface *const q;
};

PlasmaWindowActivationFeedbackInterfacePrivate::PlasmaWindowActivationFeedbackInterfacePrivate(Display *display)
    : QtWaylandServer::org_kde_plasma_activation_feedback(*display, s_activationVersion)
{
}

void PlasmaWindowActivationFeedbackInterfacePrivate::org_kde_plasma_activation_feedback_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

PlasmaWindowActivationFeedbackInterface::PlasmaWindowActivationFeedbackInterface(Display *display, QObject *parent)
    : QObject(parent)
    , d(new PlasmaWindowActivationFeedbackInterfacePrivate(display))
{
}

PlasmaWindowActivationFeedbackInterface::~PlasmaWindowActivationFeedbackInterface()
{
}

std::unique_ptr<PlasmaWindowActivationInterface> PlasmaWindowActivationFeedbackInterface::createActivation(const QString &appid)
{
    std::unique_ptr<PlasmaWindowActivationInterface> activation(new PlasmaWindowActivationInterface());
    const auto resources = d->resourceMap();
    for (auto resource : resources) {
        auto activationResource = activation->d->add(resource->client(), resource->version());
        d->send_activation(resource->handle, activationResource->handle);
    }
    activation->sendAppId(appid);
    return activation;
}

PlasmaWindowActivationInterface::PlasmaWindowActivationInterface()
    : d(new PlasmaWindowActivationInterfacePrivate(this))
{
}

PlasmaWindowActivationInterface::~PlasmaWindowActivationInterface()
{
    tellAll(*d, 1, [&](wl_resource *to) {
        d->send_finished(to);
    });
}

void PlasmaWindowActivationInterface::sendAppId(const QString &appid)
{
    tellAll(*d, 1, [&](wl_resource *to) {
        d->send_app_id(to, appid);
    });
}

void PlasmaWindowInterface::setClientGeometry(const Rect &geometry)
{
    if (isNews(d->clientGeometry, geometry) && geometry.isValid()) {
        tellAll(*d, ORG_KDE_PLASMA_WINDOW_CLIENT_GEOMETRY_SINCE_VERSION, [&](wl_resource *to) {
            d->send_client_geometry(to, geometry.x(), geometry.y(), geometry.width(), geometry.height());
        });
    }
}

}

#include "moc_plasmawindowmanagement.cpp"
