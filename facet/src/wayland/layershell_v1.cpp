/*
    SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/

#include "layershell_v1.h"
#include "display.h"
#include "facet/layer.h"
#include "output.h"
#include "surface.h"
#include "utils/common.h"
#include "xdgshell_p.h"

#include <QPointer>

#include "qwayland-server-wlr-layer-shell-unstable-v1.h"

namespace KWin
{

static const int s_version = 5;

class LayerShellV1InterfacePrivate : public QtWaylandServer::zwlr_layer_shell_v1
{
public:
    LayerShellV1InterfacePrivate(LayerShellV1Interface *q, Display *display);

    LayerShellV1Interface *q;
    Display *display;

protected:
    void zwlr_layer_shell_v1_get_layer_surface(Resource *resource,
                                               uint32_t id,
                                               struct ::wl_resource *surface_resource,
                                               struct ::wl_resource *output_resource,
                                               uint32_t layer,
                                               const QString &scope) override;
    void zwlr_layer_shell_v1_destroy(Resource *resource) override;
};

class LayerSurfaceV1Commit : public SurfaceAttachedState<LayerSurfaceV1Commit>
{
public:
    uint32_t given = 0; // Facet::LayerPart
    Facet::LayerShape shape;
    std::optional<quint32> acknowledgedConfigure;
};

class LayerSurfaceV1InterfacePrivate : public SurfaceExtension<LayerSurfaceV1InterfacePrivate, LayerSurfaceV1Commit>, public QtWaylandServer::zwlr_layer_surface_v1
{
public:
    LayerSurfaceV1InterfacePrivate(LayerSurfaceV1Interface *q, SurfaceInterface *surface, uint32_t layer);

    void apply(LayerSurfaceV1Commit *commit);
    // Where the next commit collects what it changes, or nothing if the surface is gone, and its commits with it.
    Facet::LayerShape *change(Facet::LayerPart part);

    LayerSurfaceV1Interface *q;
    LayerShellV1Interface *shell;
    QPointer<OutputInterface> output;
    QString scope;
    std::unique_ptr<Facet::Layer, Facet::FreeLayer> state;

protected:
    void zwlr_layer_surface_v1_destroy_resource(Resource *resource) override;
    void zwlr_layer_surface_v1_set_size(Resource *resource, uint32_t width, uint32_t height) override;
    void zwlr_layer_surface_v1_set_anchor(Resource *resource, uint32_t anchor) override;
    void zwlr_layer_surface_v1_set_exclusive_edge(Resource *resource, uint32_t edge) override;
    void zwlr_layer_surface_v1_set_exclusive_zone(Resource *resource, int32_t zone) override;
    void zwlr_layer_surface_v1_set_margin(Resource *resource, int32_t top, int32_t right, int32_t bottom, int32_t left) override;
    void zwlr_layer_surface_v1_set_keyboard_interactivity(Resource *resource, uint32_t keyboard_interactivity) override;
    void zwlr_layer_surface_v1_get_popup(Resource *resource, struct ::wl_resource *popup) override;
    void zwlr_layer_surface_v1_ack_configure(Resource *resource, uint32_t serial) override;
    void zwlr_layer_surface_v1_destroy(Resource *resource) override;
    void zwlr_layer_surface_v1_set_layer(Resource *resource, uint32_t layer) override;
};

LayerShellV1InterfacePrivate::LayerShellV1InterfacePrivate(LayerShellV1Interface *q, Display *display)
    : QtWaylandServer::zwlr_layer_shell_v1(*display, s_version)
    , q(q)
    , display(display)
{
}

void LayerShellV1InterfacePrivate::zwlr_layer_shell_v1_get_layer_surface(Resource *resource,
                                                                         uint32_t id,
                                                                         wl_resource *surface_resource,
                                                                         wl_resource *output_resource,
                                                                         uint32_t layer,
                                                                         const QString &scope)
{
    SurfaceInterface *surface = SurfaceInterface::get(surface_resource);
    OutputInterface *output = OutputInterface::get(output_resource);

    if (!Facet::facet_layer_exists(layer)) {
        wl_resource_post_error(resource->handle, error_invalid_layer, "invalid layer %d", layer);
        return;
    }

    if (const SurfaceRole *role = surface->role()) {
        if (role != LayerSurfaceV1Interface::role()) {
            wl_resource_post_error(resource->handle, error_role,
                                   "the wl_surface already has a role assigned %s", role->name().constData());
            return;
        }
    } else {
        surface->setRole(LayerSurfaceV1Interface::role());
    }

    wl_resource *layerSurfaceResource = wl_resource_create(resource->client(), &zwlr_layer_surface_v1_interface, resource->version(), id);
    if (!layerSurfaceResource) {
        wl_resource_post_no_memory(resource->handle);
        return;
    }

    auto layerSurface = new LayerSurfaceV1Interface(q, surface, output, LayerSurfaceV1Interface::Layer(layer), scope, layerSurfaceResource);
    Q_EMIT q->surfaceCreated(layerSurface);
}

void LayerShellV1InterfacePrivate::zwlr_layer_shell_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

LayerShellV1Interface::LayerShellV1Interface(Display *display, QObject *parent)
    : QObject(parent)
    , d(new LayerShellV1InterfacePrivate(this, display))
{
}

LayerShellV1Interface::~LayerShellV1Interface()
{
}

Display *LayerShellV1Interface::display() const
{
    return d->display;
}

LayerSurfaceV1InterfacePrivate::LayerSurfaceV1InterfacePrivate(LayerSurfaceV1Interface *q, SurfaceInterface *surface, uint32_t layer)
    : SurfaceExtension(surface)
    , q(q)
    , state(Facet::facet_layer_new(layer))
{
}

Facet::LayerShape *LayerSurfaceV1InterfacePrivate::change(Facet::LayerPart part)
{
    if (Q_UNLIKELY(!surface)) {
        return nullptr;
    }
    pending->given |= part;
    return &pending->shape;
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_destroy_resource(Resource *resource)
{
    Q_EMIT q->aboutToBeDestroyed();
    delete q;
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_set_size(Resource *resource, uint32_t width, uint32_t height)
{
    if (auto shape = change(Facet::LayerSize)) {
        shape->size[0] = width / surface->clientToCompositorScale();
        shape->size[1] = height / surface->clientToCompositorScale();
    }
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_set_anchor(Resource *resource, uint32_t anchor)
{
    const uint32_t edges = Facet::facet_layer_edges(anchor);
    if (edges == Facet::NoEdge) {
        wl_resource_post_error(resource->handle, error_invalid_anchor, "invalid anchor %d", anchor);
    } else if (auto shape = change(Facet::LayerAnchor)) {
        shape->anchor = edges;
    }
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_set_exclusive_edge(Resource *resource, uint32_t edge)
{
    const uint32_t single = Facet::facet_layer_single_edge(edge);
    if (single == Facet::NoEdge) {
        wl_resource_post_error(resource->handle, error_invalid_exclusive_edge, "Invalid exclusive edge: %d", edge);
    } else if (auto shape = change(Facet::LayerEdge)) {
        shape->edge = single;
    }
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_set_exclusive_zone(Resource *, int32_t zone)
{
    if (auto shape = change(Facet::LayerZone)) {
        shape->zone = zone / surface->clientToCompositorScale();
    }
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_set_margin(Resource *, int32_t top, int32_t right, int32_t bottom, int32_t left)
{
    if (auto shape = change(Facet::LayerMargins)) {
        const double scale = surface->clientToCompositorScale();
        shape->margins[0] = left / scale;
        shape->margins[1] = top / scale;
        shape->margins[2] = right / scale;
        shape->margins[3] = bottom / scale;
    }
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_set_keyboard_interactivity(Resource *resource, uint32_t keyboard_interactivity)
{
    if (auto shape = change(Facet::LayerFocus)) {
        shape->focus = keyboard_interactivity;
    }
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_get_popup(Resource *resource, struct ::wl_resource *popup_resource)
{
    XdgPopupInterface *popup = XdgPopupInterface::get(popup_resource);
    if (!popup) {
        return;
    }
    XdgPopupInterfacePrivate *popupPrivate = XdgPopupInterfacePrivate::get(popup);

    if (popup->isConfigured()) {
        wl_resource_post_error(resource->handle, error_invalid_surface_state, "xdg_popup surface is already configured");
        return;
    }

    // Without a surface the popup has no parent, which is told as soon as it wants to appear.
    if (surface) {
        popupPrivate->attachTo(surface);
    }
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_ack_configure(Resource *resource, uint32_t serial)
{
    if (!Facet::facet_layer_acknowledge(state.get(), serial)) {
        wl_resource_post_error(resource->handle, error_invalid_surface_state, "invalid configure serial %d", serial);
        return;
    }
    if (surface && !Facet::facet_layer_look(state.get()).closed) {
        pending->acknowledgedConfigure = serial;
    }
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void LayerSurfaceV1InterfacePrivate::zwlr_layer_surface_v1_set_layer(Resource *resource, uint32_t layer)
{
    if (Q_UNLIKELY(!Facet::facet_layer_exists(layer))) {
        wl_resource_post_error(resource->handle, LayerShellV1InterfacePrivate::error_invalid_layer, "invalid layer %d", layer);
    } else if (auto shape = change(Facet::LayerLayer)) {
        shape->layer = layer;
    }
}

void LayerSurfaceV1InterfacePrivate::apply(LayerSurfaceV1Commit *commit)
{
    if (Facet::facet_layer_look(state.get()).closed) {
        return;
    }

    if (commit->acknowledgedConfigure.has_value()) {
        Q_EMIT q->configureAcknowledged(commit->acknowledgedConfigure.value());
    }

    const auto [step, changed] = Facet::facet_layer_apply(state.get(), commit->given, &commit->shape, surface->isMapped());
    switch (step) {
    case Facet::LayerStep::Apply:
        break;
    case Facet::LayerStep::Reset:
        return;
    case Facet::LayerStep::TooEarly:
        wl_resource_post_error(resource()->handle,
                               error_invalid_surface_state,
                               "a buffer has been attached to a layer surface prior "
                               "to the first layer_surface.configure event");
        return;
    case Facet::LayerStep::Width:
        wl_resource_post_error(resource()->handle,
                               error_invalid_size,
                               "the layer surface has a width of 0 but its anchor "
                               "doesn't include the left and the right screen edge");
        return;
    case Facet::LayerStep::Height:
        wl_resource_post_error(resource()->handle,
                               error_invalid_size,
                               "the layer surface has a height of 0 but its anchor "
                               "doesn't include the top and the bottom screen edge");
        return;
    case Facet::LayerStep::Edge:
        wl_resource_post_error(resource()->handle, error_invalid_exclusive_edge, "Exclusive edge is not of the anchors");
        return;
    }

    if (changed & Facet::LayerFocus) {
        Q_EMIT q->acceptsFocusChanged();
    }
    if (changed & Facet::LayerLayer) {
        Q_EMIT q->layerChanged();
    }
    if (changed & Facet::LayerAnchor) {
        Q_EMIT q->anchorChanged();
    }
    if (changed & Facet::LayerSize) {
        Q_EMIT q->desiredSizeChanged();
    }
    if (changed & Facet::LayerZone) {
        Q_EMIT q->exclusiveZoneChanged();
    }
    if (changed & Facet::LayerMargins) {
        Q_EMIT q->marginsChanged();
    }
}

LayerSurfaceV1Interface::LayerSurfaceV1Interface(LayerShellV1Interface *shell,
                                                 SurfaceInterface *surface,
                                                 OutputInterface *output,
                                                 Layer layer,
                                                 const QString &scope,
                                                 wl_resource *resource)
    : d(new LayerSurfaceV1InterfacePrivate(this, surface, layer))
{
    d->shell = shell;
    d->output = output;
    d->scope = scope;

    d->init(resource);
}

LayerSurfaceV1Interface::~LayerSurfaceV1Interface()
{
}

SurfaceRole *LayerSurfaceV1Interface::role()
{
    static SurfaceRole role(QByteArrayLiteral("layer_surface_v1"));
    return &role;
}

bool LayerSurfaceV1Interface::isCommitted() const
{
    return Facet::facet_layer_look(d->state.get()).committed;
}

SurfaceInterface *LayerSurfaceV1Interface::surface() const
{
    return d->surface;
}

Qt::Edges LayerSurfaceV1Interface::anchor() const
{
    return Qt::Edges::fromInt(Facet::facet_layer_look(d->state.get()).shape.anchor);
}

QSizeF LayerSurfaceV1Interface::desiredSize() const
{
    const auto shape = Facet::facet_layer_look(d->state.get()).shape;
    return QSizeF(shape.size[0], shape.size[1]);
}

bool LayerSurfaceV1Interface::acceptsFocus() const
{
    return Facet::facet_layer_look(d->state.get()).shape.focus;
}

LayerSurfaceV1Interface::Layer LayerSurfaceV1Interface::layer() const
{
    return Layer(Facet::facet_layer_look(d->state.get()).shape.layer);
}

QMarginsF LayerSurfaceV1Interface::margins() const
{
    const auto shape = Facet::facet_layer_look(d->state.get()).shape;
    return QMarginsF(shape.margins[0], shape.margins[1], shape.margins[2], shape.margins[3]);
}

qreal LayerSurfaceV1Interface::exclusiveZone() const
{
    return Facet::facet_layer_look(d->state.get()).shape.zone;
}

Qt::Edge LayerSurfaceV1Interface::exclusiveEdge() const
{
    return Qt::Edge(Facet::facet_layer_look(d->state.get()).exclusiveEdge);
}

OutputInterface *LayerSurfaceV1Interface::output() const
{
    return d->output;
}

QString LayerSurfaceV1Interface::scope() const
{
    return d->scope;
}

quint32 LayerSurfaceV1Interface::sendConfigure(const QSizeF &size)
{
    if (Facet::facet_layer_look(d->state.get()).closed) {
        qCWarning(KWIN_CORE) << "Cannot configure a closed layer shell surface";
        return 0;
    }

    const uint32_t serial = d->shell->display()->nextSerial();
    Facet::facet_layer_configure(d->state.get(), serial);

    const QSize nativeSize = (size * d->surface->compositorToClientScale()).toSize();
    d->send_configure(serial, nativeSize.width(), nativeSize.height());

    return serial;
}

void LayerSurfaceV1Interface::sendClosed()
{
    if (!Facet::facet_layer_look(d->state.get()).closed) {
        d->send_closed();
        Facet::facet_layer_close(d->state.get());
    }
}

} // namespace KWin

#include "moc_layershell_v1.cpp"
