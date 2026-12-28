/*
    SPDX-FileCopyrightText: 2023 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/

#include "wayland/cursorshape_v1.h"
#include "facet/cursornames.h"
#include "wayland/clientconnection.h"
#include "wayland/display.h"
#include "wayland/pointer.h"
#include "wayland/surface.h"
#include "wayland/tablet_v2.h"

#include <QPointer>

#include "qwayland-server-cursor-shape-v1.h"

namespace KWin
{

static constexpr int s_version = 2;

class CursorShapeManagerV1InterfacePrivate : public QtWaylandServer::wp_cursor_shape_manager_v1
{
public:
    CursorShapeManagerV1InterfacePrivate(Display *display);

protected:
    void wp_cursor_shape_manager_v1_destroy(Resource *resource) override;
    void wp_cursor_shape_manager_v1_get_pointer(Resource *resource, uint32_t cursor_shape_device, struct ::wl_resource *pointer) override;
    void wp_cursor_shape_manager_v1_get_tablet_tool_v2(Resource *resource, uint32_t cursor_shape_device, struct ::wl_resource *tablet_tool) override;
};

class CursorShapeDeviceV1Interface : public QtWaylandServer::wp_cursor_shape_device_v1
{
public:
    CursorShapeDeviceV1Interface(PointerInterface *pointer, wl_resource *resource);
    CursorShapeDeviceV1Interface(TabletToolV2Interface *tabletTool, wl_resource *resource);

    QPointer<PointerInterface> pointer;
    QPointer<TabletToolV2Interface> tabletTool;

protected:
    void wp_cursor_shape_device_v1_destroy_resource(Resource *resource) override;
    void wp_cursor_shape_device_v1_destroy(Resource *resource) override;
    void wp_cursor_shape_device_v1_set_shape(Resource *resource, uint32_t serial, uint32_t shape) override;
};

CursorShapeManagerV1InterfacePrivate::CursorShapeManagerV1InterfacePrivate(Display *display)
    : QtWaylandServer::wp_cursor_shape_manager_v1(*display, s_version)
{
}

void CursorShapeManagerV1InterfacePrivate::wp_cursor_shape_manager_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void CursorShapeManagerV1InterfacePrivate::wp_cursor_shape_manager_v1_get_pointer(Resource *resource, uint32_t cursor_shape_device, struct ::wl_resource *pointer)
{
    wl_resource *device = wl_resource_create(resource->client(), &wp_cursor_shape_device_v1_interface, resource->version(), cursor_shape_device);
    if (!device) {
        wl_resource_post_no_memory(resource->handle);
        return;
    }
    new CursorShapeDeviceV1Interface(PointerInterface::get(pointer), device);
}

void CursorShapeManagerV1InterfacePrivate::wp_cursor_shape_manager_v1_get_tablet_tool_v2(Resource *resource, uint32_t cursor_shape_device, struct ::wl_resource *tablet_tool)
{
    wl_resource *device = wl_resource_create(resource->client(), &wp_cursor_shape_device_v1_interface, resource->version(), cursor_shape_device);
    if (!device) {
        wl_resource_post_no_memory(resource->handle);
        return;
    }
    new CursorShapeDeviceV1Interface(TabletToolV2Interface::get(tablet_tool), device);
}

CursorShapeManagerV1Interface::CursorShapeManagerV1Interface(Display *display, QObject *parent)
    : QObject(parent)
    , d(std::make_unique<CursorShapeManagerV1InterfacePrivate>(display))
{
}

CursorShapeManagerV1Interface::~CursorShapeManagerV1Interface()
{
}

CursorShapeDeviceV1Interface::CursorShapeDeviceV1Interface(PointerInterface *pointer, wl_resource *resource)
    : QtWaylandServer::wp_cursor_shape_device_v1(resource)
    , pointer(pointer)
{
}

CursorShapeDeviceV1Interface::CursorShapeDeviceV1Interface(TabletToolV2Interface *tabletTool, wl_resource *resource)
    : QtWaylandServer::wp_cursor_shape_device_v1(resource)
    , tabletTool(tabletTool)
{
}

void CursorShapeDeviceV1Interface::wp_cursor_shape_device_v1_destroy_resource(Resource *resource)
{
    delete this;
}

void CursorShapeDeviceV1Interface::wp_cursor_shape_device_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void CursorShapeDeviceV1Interface::wp_cursor_shape_device_v1_set_shape(Resource *resource, uint32_t serial, uint32_t shape)
{
    const auto [name, size] = Facet::facet_cursor_shape(shape);
    if (!size) {
        wl_resource_post_error(resource->handle, error_invalid_shape, "unknown cursor shape");
        return;
    }
    // Only for who has the pointer or the pen, and in answer to its coming
    const auto choose = [&](auto *from, const SurfaceInterface *surface, quint32 came) {
        if (surface && surface->client()->client() == resource->client() && came == serial) {
            Q_EMIT from->cursorChanged(QByteArray(name, size));
        }
    };
    if (pointer) {
        choose(pointer.data(), pointer->focusedSurface(), pointer->focusedSerial());
    } else if (tabletTool) {
        choose(tabletTool.data(), tabletTool->currentSurface(), tabletTool->proximitySerial());
    }
}

} // namespace KWin
