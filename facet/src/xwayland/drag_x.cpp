/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "drag_x.h"
#include "atoms.h"
#include "databridge.h"
#include "datasource.h"
#include "dnd.h"
#include "wayland/seat.h"
#include "wayland/surface.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"
#include "xwayland.h"

#include <QTimer>

#include <algorithm>
#include <span>

namespace KWin
{
namespace Xwl
{

XToWlDrag::XToWlDrag(XwlDataSource *source, Dnd *dnd)
    : m_dnd(dnd)
    , m_source(source)
{
    // Supported source actions are not known for sure, so we set all actions. When an XdndPosition
    // message arrives, the user action in it will be forced. If the target surface doesn't support
    // the user action, "none" action will be chosen instead.
    source->setSupportedDndActions(DnDAction::Copy | DnDAction::Move | DnDAction::Ask);
    source->setExclusiveAction(DnDAction::None);

    connect(source, &XwlDataSource::dropped, this, [this] {
        if (m_visit) {
            connect(m_visit, &WlVisit::finish, this, &XToWlDrag::tryFinish);

            QTimer::singleShot(2000, this, [this] {
                // The visit may be over by now
                if (m_visit && m_visit->state().entered && m_visit->state().dropped) {
                    m_visit->sendFinished();
                }
                Q_EMIT finish(this);
            });
        }
    });
    connect(source, &XwlDataSource::finished, this, &XToWlDrag::tryFinish);
    connect(source, &XwlDataSource::cancelled, this, [this] {
        if (m_visit && !m_visit->leave()) {
            connect(m_visit, &WlVisit::finish, this, &XToWlDrag::tryFinish);
        }
        tryFinish();
    });
}

bool XToWlDrag::moveFilter(Window *target, const QPointF &position)
{
    auto *seat = waylandServer()->seat();
    if (!seat->isDragPointer()) {
        return false;
    }

    seat->notifyPointerMotion(position);
    seat->notifyDragMotion(position);

    if (m_visit && m_visit->target() == target) {
        // still same Wl target, wait for X events
        return true;
    }
    if (m_visit) {
        if (m_visit->leave()) {
            delete m_visit;
        } else {
            connect(m_visit, &WlVisit::finish, this, [this](WlVisit *visit) {
                m_oldVisits.removeOne(visit);
                delete visit;
            });
            m_oldVisits << m_visit;
        }
    }
    const bool hasCurrent = m_visit;
    m_visit = nullptr;

    if (!target || !target->surface() || target->surface()->client() == waylandServer()->xWaylandConnection()) {
        // currently there is no target or target is an Xwayland window
        // handled here and by X directly
        if (hasCurrent) {
            // last received enter event is now void,
            // wait for the next one
            seat->setDragTarget(nullptr, nullptr, QPointF(), QMatrix4x4());
        }
        return true;
    }
    // new Wl native target
    auto *ac = static_cast<Window *>(target);
    m_visit = new WlVisit(ac, this, m_dnd);
    connect(m_visit, &WlVisit::entered, this, &XToWlDrag::setMimeTypes);
    return true;
}

bool XToWlDrag::handleClientMessage(xcb_client_message_event_t *event)
{
    const auto handles = [event](WlVisit *visit) {
        return visit->handleClientMessage(event);
    };
    return std::ranges::any_of(std::as_const(m_oldVisits), handles) || (m_visit && handles(m_visit));
}

void XToWlDrag::setMimeTypes(const QStringList &mimeTypes)
{
    if (m_source) {
        m_source->setMimeTypes(mimeTypes);
    }
    setDragTarget();
}

void XToWlDrag::setDragTarget()
{
    if (!m_visit) {
        return;
    }

    auto *ac = m_visit->target();

    auto seat = waylandServer()->seat();
    auto dropTarget = seat->dropHandlerForSurface(ac->surface());

    if (!dropTarget || !ac->surface()) {
        return;
    }
    seat->setDragTarget(dropTarget, ac->surface(), seat->pointerPos(), ac->inputTransformation());
}

void XToWlDrag::tryFinish()
{
    switch (Facet::facet_drag_close(m_visit ? &m_visit->state() : nullptr, !m_source || m_source->isDndCancelled(), m_source && m_source->isDndFinished())) {
    case Facet::DragClose::Wait:
        break;
    case Facet::DragClose::TellAndEnd:
        m_visit->sendFinished();
        [[fallthrough]];
    case Facet::DragClose::End:
        Q_EMIT finish(this);
        break;
    }
}

WlVisit::WlVisit(Window *target, XToWlDrag *drag, Dnd *dnd)
    : QObject(drag)
    , m_target(target)
    , m_window(Selection::createWindow(8192)) // TODO: get current screen size and connect to changes
    , m_dnd(dnd)
    , m_source(drag->source())
{
    Dnd::makeAware(m_window);

    xcb_map_window(kwinApp()->x11Connection(), m_window);
    workspace()->addManualOverlay(m_window);
    workspace()->updateStackingOrder(true);
}

WlVisit::~WlVisit()
{
    xcb_destroy_window(kwinApp()->x11Connection(), m_window);
}

bool WlVisit::leave()
{
    unmapProxyWindow();
    return m_state.finished;
}

bool WlVisit::handleClientMessage(xcb_client_message_event_t *event)
{
    if (event->window != m_window) {
        // different window
        return false;
    }

    const uint32_t *data = event->data.data32;
    if (event->type == atoms->xdnd_enter) {
        if (Facet::facet_proxy_enter(m_state, data[0], data[1])) {
            Q_EMIT entered(offeredMimeTypes(data));
        }
    } else if (event->type == atoms->xdnd_position) {
        if (m_target) {
            m_dnd->setTimestamp(data[3]);
        }
        if (Facet::facet_proxy_moved(m_state, data[0], m_target, uint32_t(Dnd::atomToClientAction(data[4])), data[4], atoms->xdnd_action_copy) && m_source) {
            m_source->setExclusiveAction(DnDAction(m_state.action));
        }
        const Facet::ProxyAnswer answer = Facet::facet_proxy_status(m_state, chosenAction());
        Drag::sendClientMessage(m_state.source, atoms->xdnd_status, {m_window, uint32_t(answer.accepted) | 1 << 1, 0, 0, answer.atom});
    } else if (event->type == atoms->xdnd_drop || event->type == atoms->xdnd_leave) {
        const bool dropped = event->type == atoms->xdnd_drop;
        if (dropped) {
            m_dnd->setTimestamp(data[2]);
        }
        // we do nothing more here, a drop is being processed
        // through the XwlDataSource object
        Facet::facet_proxy_finish(m_state, data[0], dropped);
        unmapProxyWindow();
        Q_EMIT finish(this);
    } else {
        return false;
    }
    return true;
}

QStringList WlVisit::offeredMimeTypes(const uint32_t *data)
{
    QStringList mimeTypes;
    // Bit 0 in data[1] indicates whether mime types are stored in the XdndTypeList property or in data[2..5].
    if (!(data[1] & 1)) {
        for (int i = 2; i < 5; i++) {
            mimeTypes += Xcb::atomToMimeTypes(data[i]);
        }
        return mimeTypes;
    }
    xcb_connection_t *xcbConn = kwinApp()->x11Connection();
    xcb_get_property_cookie_t cookie = xcb_get_property(xcbConn, 0, data[0], atoms->xdnd_type_list, XCB_ATOM_ATOM, 0, 0x1fffffff);
    const std::unique_ptr<xcb_get_property_reply_t, decltype(&free)> reply(xcb_get_property_reply(xcbConn, cookie, nullptr), &free);
    if (reply) {
        for (const xcb_atom_t atom : std::span(static_cast<xcb_atom_t *>(xcb_get_property_value(reply.get())), reply->value_len)) {
            mimeTypes += Xcb::atomToMimeTypes(atom);
        }
    }
    return mimeTypes;
}

uint32_t WlVisit::chosenAction() const
{
    return m_source ? uint32_t(m_source->selectedDndAction()) : 0;
}

void WlVisit::sendFinished()
{
    const Facet::ProxyAnswer answer = Facet::facet_proxy_end(m_state, chosenAction());
    Drag::sendClientMessage(m_state.source, atoms->xdnd_finished, {m_window, answer.accepted, answer.atom});
}

void WlVisit::unmapProxyWindow()
{
    if (!m_mapped) {
        return;
    }
    xcb_unmap_window(kwinApp()->x11Connection(), m_window);
    workspace()->removeManualOverlay(m_window);
    workspace()->updateStackingOrder(true);
    m_mapped = false;
}

} // namespace Xwl
} // namespace KWin

#include "moc_drag_x.cpp"
