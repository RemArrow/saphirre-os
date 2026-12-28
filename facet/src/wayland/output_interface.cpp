/*
    SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/
#include "output.h"
#include "clientconnection.h"
#include "display.h"
#include "display_p.h"
#include "tellall.h"
#include "utils/resource.h"

#include "core/backendoutput.h"

#include "qwayland-server-wayland.h"

#include <QList>
#include <QPointer>
#include <QTimer>

#include <cmath>

namespace KWin
{

static const int s_version = 4;

class OutputInterfacePrivate : public QtWaylandServer::wl_output
{
public:
    explicit OutputInterfacePrivate(Display *display, OutputInterface *q, LogicalOutput *handle);

    void sendScale(Resource *resource);
    void sendGeometry(Resource *resource);
    void sendMode(Resource *resource);
    void sendDescription(Resource *resource);
    void sendDone(Resource *resource);
    // What is known of the screen, which programs are told again whenever it changes.
    template<typename Value>
    void watch(void (LogicalOutput::*changed)(), Value &known, auto read, void (OutputInterfacePrivate::*send)(Resource *));

    OutputInterface *q;
    QPointer<Display> display;
    QPointer<LogicalOutput> handle;
    const QSize physicalSize = handle->physicalSize();
    const QString manufacturer = handle->manufacturer();
    const QString model = handle->model();
    const QString name = handle->name();
    // The protocol has the same numbers for these and for the ways to turn a screen.
    const int32_t subPixel = int32_t(handle->backendOutput()->subPixel());
    QPoint globalPosition;
    int scale;
    OutputTransform::Kind transform;
    std::pair<QSize, int> mode; // with its refresh rate
    QString description;
    QTimer doneTimer;

private:
    void output_destroy_global() override;
    void output_bind_resource(Resource *resource) override;
    void output_release(Resource *resource) override;
};

OutputInterfacePrivate::OutputInterfacePrivate(Display *display, OutputInterface *q, LogicalOutput *handle)
    : QtWaylandServer::wl_output(*display, s_version)
    , q(q)
    , display(display)
    , handle(handle)
{
}

void OutputInterfacePrivate::sendMode(Resource *resource)
{
    send_mode(resource->handle, mode_current, mode.first.width(), mode.first.height(), mode.second);
}

void OutputInterfacePrivate::sendDescription(Resource *resource)
{
    if (resource->version() >= WL_OUTPUT_DESCRIPTION_SINCE_VERSION) {
        send_description(resource->handle, description);
    }
}

void OutputInterfacePrivate::sendScale(Resource *resource)
{
    if (resource->version() >= WL_OUTPUT_SCALE_SINCE_VERSION) {
        send_scale(resource->handle, scale);
    }
}

void OutputInterfacePrivate::sendGeometry(Resource *resource)
{
    send_geometry(resource->handle, globalPosition.x(), globalPosition.y(), physicalSize.width(), physicalSize.height(), subPixel, manufacturer, model, int32_t(transform));
}

void OutputInterfacePrivate::sendDone(Resource *resource)
{
    if (resource->version() >= WL_OUTPUT_DONE_SINCE_VERSION) {
        send_done(resource->handle);
    }
}

void OutputInterfacePrivate::output_destroy_global()
{
    delete q;
}

void OutputInterfacePrivate::output_release(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void OutputInterfacePrivate::output_bind_resource(Resource *resource)
{
    if (isGlobalRemoved()) {
        return; // We are waiting for the wl_output global to be destroyed.
    }

    if (resource->version() >= WL_OUTPUT_NAME_SINCE_VERSION) {
        send_name(resource->handle, name);
    }
    sendDescription(resource);
    sendMode(resource);
    sendScale(resource);
    sendGeometry(resource);
    sendDone(resource);

    Q_EMIT q->bound(ClientConnection::get(resource->client()), resource->handle);
}

template<typename Value>
void OutputInterfacePrivate::watch(void (LogicalOutput::*changed)(), Value &known, auto read, void (OutputInterfacePrivate::*send)(Resource *))
{
    known = read();
    QObject::connect(handle, changed, q, [this, &known, read, send] {
        if (isNews(known, read())) {
            const auto resources = resourceMap();
            for (auto resource : resources) {
                (this->*send)(resource);
            }
            q->scheduleDone();
        }
    });
}

OutputInterface::OutputInterface(Display *display, LogicalOutput *handle, QObject *parent)
    : QObject(parent)
    , d(new OutputInterfacePrivate(display, this, handle))
{
    DisplayPrivate *displayPrivate = DisplayPrivate::get(display);
    displayPrivate->outputs.append(this);

    // Delay the done event to batch property updates.
    d->doneTimer.setSingleShot(true);
    d->doneTimer.setInterval(0);
    connect(&d->doneTimer, &QTimer::timeout, this, [this]() {
        const auto resources = d->resourceMap();
        for (auto resource : resources) {
            d->sendDone(resource);
        }
    });

    using Private = OutputInterfacePrivate;
    d->watch(&LogicalOutput::geometryChanged, d->globalPosition, [handle] {
        return handle->geometry().topLeft();
    }, &Private::sendGeometry);
    d->watch(&LogicalOutput::descriptionChanged, d->description, [handle] {
        return handle->description();
    }, &Private::sendDescription);
    d->watch(&LogicalOutput::scaleChanged, d->scale, [handle] {
        return int(std::ceil(handle->scale()));
    }, &Private::sendScale);
    d->watch(&LogicalOutput::transformChanged, d->transform, [handle] {
        return handle->transform().kind();
    }, &Private::sendGeometry);
    d->watch(&LogicalOutput::currentModeChanged, d->mode, [handle] {
        return std::pair(handle->modeSize(), int(handle->refreshRate()));
    }, &Private::sendMode);
}

OutputInterface::~OutputInterface()
{
    remove();
}

Display *OutputInterface::display() const
{
    return d->display;
}

LogicalOutput *OutputInterface::handle() const
{
    return d->handle;
}

bool OutputInterface::isRemoved() const
{
    return d->isGlobalRemoved();
}

void OutputInterface::remove()
{
    if (d->isGlobalRemoved()) {
        return;
    }

    d->doneTimer.stop();
    if (d->handle) {
        disconnect(d->handle, nullptr, this, nullptr);
    }

    if (d->display) {
        DisplayPrivate *displayPrivate = DisplayPrivate::get(d->display);
        displayPrivate->outputs.removeOne(this);
    }

    Q_EMIT removed();
    d->globalRemove();
}

QList<wl_resource *> OutputInterface::clientResources(wl_client *client) const
{
    const auto outputResources = d->resourceMap().values(client);
    QList<wl_resource *> ret;
    ret.reserve(outputResources.count());

    for (OutputInterfacePrivate::Resource *resource : outputResources) {
        ret.append(resource->handle);
    }

    return ret;
}

void OutputInterface::scheduleDone()
{
    if (!d->isGlobalRemoved()) {
        d->doneTimer.start();
    }
}

void OutputInterface::done(wl_client *client)
{
    // The program may have let go of the screen and kept its xdg_output.
    if (auto resource = d->resourceMap().value(client); resource && !d->isGlobalRemoved()) {
        d->sendDone(resource);
    }
}

OutputInterface *OutputInterface::get(wl_resource *native)
{
    if (auto outputPrivate = resource_cast<OutputInterfacePrivate *>(native)) {
        return outputPrivate->q;
    }
    return nullptr;
}

} // namespace KWin

#include "wayland/moc_output.cpp"
