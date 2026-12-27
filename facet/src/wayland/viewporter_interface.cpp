/*
    SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/

#include "viewporter.h"
#include "display.h"
#include "facet/picture.h"
#include "surface_p.h"
#include "viewporter_p.h"

static const int s_version = 1;

namespace KWin
{

class ViewporterInterfacePrivate : public QtWaylandServer::wp_viewporter
{
protected:
    void wp_viewporter_destroy(Resource *resource) override;
    void wp_viewporter_get_viewport(Resource *resource, uint32_t id, struct ::wl_resource *surface) override;
};

void ViewporterInterfacePrivate::wp_viewporter_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void ViewporterInterfacePrivate::wp_viewporter_get_viewport(Resource *resource, uint32_t id, struct ::wl_resource *surface_resource)
{
    SurfaceInterface *surface = SurfaceInterface::get(surface_resource);
    ViewportInterface *viewport = ViewportInterface::get(surface);

    if (viewport) {
        wl_resource_post_error(resource->handle, error_viewport_exists, "the specified surface already has a viewport");
        return;
    }

    wl_resource *viewportResource = wl_resource_create(resource->client(), &wp_viewport_interface, resource->version(), id);
    if (!viewportResource) {
        wl_resource_post_no_memory(resource->handle);
        return;
    }
    new ViewportInterface(surface, viewportResource);
}

ViewportInterface::ViewportInterface(SurfaceInterface *surface, wl_resource *resource)
    : QtWaylandServer::wp_viewport(resource)
    , surface(surface)
{
    SurfaceInterfacePrivate *surfacePrivate = SurfaceInterfacePrivate::get(surface);
    surfacePrivate->viewportExtension = this;
}

ViewportInterface::~ViewportInterface()
{
    if (surface) {
        SurfaceInterfacePrivate *surfacePrivate = SurfaceInterfacePrivate::get(surface);
        surfacePrivate->viewportExtension = nullptr;
    }
}

ViewportInterface *ViewportInterface::get(SurfaceInterface *surface)
{
    return SurfaceInterfacePrivate::get(surface)->viewportExtension;
}

void ViewportInterface::wp_viewport_destroy_resource(Resource *resource)
{
    delete this;
}

void ViewportInterface::setSource(const RectF &source)
{
    SurfaceState *pending = SurfaceInterfacePrivate::get(surface)->pending.get();
    pending->viewport.sourceGeometry = source;
    pending->committed |= SurfaceState::Field::SourceGeometry;
}

void ViewportInterface::setDestination(const QSizeF &destination)
{
    SurfaceState *pending = SurfaceInterfacePrivate::get(surface)->pending.get();
    pending->viewport.destinationSize = destination;
    pending->committed |= SurfaceState::Field::DestinationSize;
}

void ViewportInterface::wp_viewport_destroy(Resource *resource)
{
    if (surface) {
        setSource(RectF());
        setDestination(QSizeF());
    }

    wl_resource_destroy(resource->handle);
}

void ViewportInterface::wp_viewport_set_source(Resource *resource, wl_fixed_t x, wl_fixed_t y, wl_fixed_t width, wl_fixed_t height)
{
    if (!surface) {
        wl_resource_post_error(resource->handle, error_no_surface, "the wl_surface for this viewport no longer exists");
        return;
    }
    switch (Facet::facet_picture_source(x, y, width, height)) {
    case Facet::PictureCut::Whole:
        setSource(RectF());
        break;
    case Facet::PictureCut::Part:
        setSource(RectF(wl_fixed_to_double(x), wl_fixed_to_double(y), wl_fixed_to_double(width), wl_fixed_to_double(height)).scaled(1.0 / surface->clientToCompositorScale()));
        break;
    case Facet::PictureCut::Wrong:
        wl_resource_post_error(resource->handle, error_bad_value, "invalid source geometry");
        break;
    }
}

void ViewportInterface::wp_viewport_set_destination(Resource *resource, int32_t width, int32_t height)
{
    if (!surface) {
        wl_resource_post_error(resource->handle, error_no_surface, "the wl_surface for this viewport no longer exists");
        return;
    }
    switch (Facet::facet_picture_destination(width, height)) {
    case Facet::PictureCut::Whole:
        setDestination(QSizeF());
        break;
    case Facet::PictureCut::Part:
        setDestination(QSizeF(width, height) / surface->clientToCompositorScale());
        break;
    case Facet::PictureCut::Wrong:
        wl_resource_post_error(resource->handle, error_bad_value, "invalid destination size");
        break;
    }
}

ViewporterInterface::ViewporterInterface(Display *display, QObject *parent)
    : QObject(parent)
    , d(new ViewporterInterfacePrivate)
{
    d->init(*display, s_version);
}

ViewporterInterface::~ViewporterInterface()
{
}

} // namespace KWin

#include "moc_viewporter.cpp"
