/*
    SPDX-FileCopyrightText: 2016 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/

#pragma once

#include "clientconnection.h"
#include "pointer.h"
#include "seat.h"
#include "surface.h"

#include "qwayland-server-pointer-gestures-unstable-v1.h"

#include <QPointer>

namespace KWin
{

class Display;
class PointerInterfacePrivate;

class PointerGesturesV1InterfacePrivate : public QtWaylandServer::zwp_pointer_gestures_v1
{
public:
    explicit PointerGesturesV1InterfacePrivate(Display *display);

private:
    void add(Resource *resource, uint32_t id, wl_resource *pointerResource, auto PointerInterfacePrivate::*gesture);

protected:
    void zwp_pointer_gestures_v1_get_swipe_gesture(Resource *resource, uint32_t id, struct ::wl_resource *pointer_resource) override;
    void zwp_pointer_gestures_v1_get_pinch_gesture(Resource *resource, uint32_t id, struct ::wl_resource *pointer_resource) override;
    void zwp_pointer_gestures_v1_get_hold_gesture(Resource *resource, uint32_t id, struct ::wl_resource *pointer_resource) override;
    void zwp_pointer_gestures_v1_release(Resource *resource) override;
};

// A swipe, a pinch or fingers that rest: the program that has the pointer when it begins hears of all the rest.
template<typename Protocol>
class PointerGestureV1 : public Protocol
{
public:
    explicit PointerGestureV1(PointerInterface *pointer)
        : pointer(pointer)
    {
    }

    void sendBegin(quint32 serial, quint32 fingerCount)
    {
        const SurfaceInterface *surface = pointer->focusedSurface();
        if (focusedClient || !surface) {
            return;
        }
        focusedClient = surface->client();
        forEach([&](wl_resource *resource, quint32 time) {
            this->send_begin(resource, serial, time, surface->resource(), fingerCount);
        });
    }

    void sendUpdate(auto... values)
    {
        forEach([&](wl_resource *resource, quint32 time) {
            this->send_update(resource, time, wl_fixed_from_double(values)...);
        });
    }

    void sendEnd(quint32 serial, bool cancelled)
    {
        forEach([&](wl_resource *resource, quint32 time) {
            this->send_end(resource, serial, time, cancelled);
        });
        focusedClient = nullptr;
    }

private:
    void forEach(auto send)
    {
        if (focusedClient) {
            const auto resources = this->resourceMap().values(focusedClient->client());
            for (const auto resource : resources) {
                send(resource->handle, pointer->seat()->timestamp().count());
            }
        }
    }

    PointerInterface *pointer;
    QPointer<ClientConnection> focusedClient;
};

class PointerSwipeGestureV1Interface : public PointerGestureV1<QtWaylandServer::zwp_pointer_gesture_swipe_v1>
{
public:
    using PointerGestureV1::PointerGestureV1;

protected:
    void zwp_pointer_gesture_swipe_v1_destroy(Resource *resource) override { wl_resource_destroy(resource->handle); }
};

class PointerPinchGestureV1Interface : public PointerGestureV1<QtWaylandServer::zwp_pointer_gesture_pinch_v1>
{
public:
    using PointerGestureV1::PointerGestureV1;

protected:
    void zwp_pointer_gesture_pinch_v1_destroy(Resource *resource) override { wl_resource_destroy(resource->handle); }
};

class PointerHoldGestureV1Interface : public PointerGestureV1<QtWaylandServer::zwp_pointer_gesture_hold_v1>
{
public:
    using PointerGestureV1::PointerGestureV1;

protected:
    void zwp_pointer_gesture_hold_v1_destroy(Resource *resource) override { wl_resource_destroy(resource->handle); }
};

} // namespace KWin
