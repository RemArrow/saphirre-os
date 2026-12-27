/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "drag_wl.h"

#include "databridge.h"
#include "dnd.h"
#include "xwayland.h"
#include "xwldrophandler.h"

#include "atoms.h"
#include "wayland/seat.h"
#include "wayland_server.h"
#include "workspace.h"
#include "x11window.h"

#include <algorithm>

namespace KWin
{
namespace Xwl
{

WlToXDrag::WlToXDrag(Dnd *dnd)
    : m_dnd(dnd)
{
}

bool WlToXDrag::moveFilter(Window *target, const QPointF &position)
{
    return false;
}

bool WlToXDrag::handleClientMessage(xcb_client_message_event_t *event)
{
    return m_dnd->dropHandler()->handleClientMessage(event);
}

Xvisit::Xvisit(X11Window *target, AbstractDataSource *dataSource, Dnd *dnd, QObject *parent)
    : QObject(parent)
    , m_dnd(dnd)
    , m_target(target)
    , m_dataSource(dataSource)
{
    xcb_connection_t *xcbConn = kwinApp()->x11Connection();
    xcb_get_property_cookie_t cookie = xcb_get_property(xcbConn,
                                                        0,
                                                        m_target->window(),
                                                        atoms->xdnd_aware,
                                                        XCB_GET_PROPERTY_TYPE_ANY,
                                                        0, 1);
    const std::unique_ptr<xcb_get_property_reply_t, decltype(&free)> reply(xcb_get_property_reply(xcbConn, cookie, nullptr), &free);
    const bool aware = reply && reply->type == XCB_ATOM_ATOM && xcb_get_property_value_length(reply.get()) >= int(sizeof(xcb_atom_t));
    if (Facet::facet_visit_meet(m_state, aware, aware ? *static_cast<xcb_atom_t *>(xcb_get_property_value(reply.get())) : 0)) {
        retrieveSupportedActions();
        connect(m_dataSource, &AbstractDataSource::supportedDragAndDropActionsChanged,
                this, &Xvisit::retrieveSupportedActions);
    }
}

void Xvisit::run(const Facet::Steps<Facet::VisitStep> &steps)
{
    for (const Facet::VisitStep &step : steps) {
        switch (step.kind) {
        case Facet::VisitStep::Kind::Here:
            sendPosition(waylandServer()->seat()->pointerPos());
            break;
        case Facet::VisitStep::Kind::Kept:
            sendPosition(QPoint(m_state.kept[0], m_state.kept[1]));
            break;
        case Facet::VisitStep::Kind::Action:
            // As we skip the client data device, we do action negotiation directly then tell the source.
            if (m_dataSource) {
                m_dataSource->dndAction(DnDAction(step.action));
            }
            break;
        case Facet::VisitStep::Kind::Leave:
            send(atoms->xdnd_leave);
            break;
        case Facet::VisitStep::Kind::Drop:
            send(atoms->xdnd_drop, 0, XCB_CURRENT_TIME);
            break;
        case Facet::VisitStep::Kind::Received:
            if (m_dataSource) {
                m_dataSource->dndFinished();
            }
            break;
        case Facet::VisitStep::Kind::Finish:
            Q_EMIT finished();
            break;
        }
    }
}

void Xvisit::send(xcb_atom_t type, uint32_t second, uint32_t third, uint32_t fourth, uint32_t fifth)
{
    Drag::sendClientMessage(m_target->window(), type, {m_dnd->window(), second, third, fourth, fifth});
}

bool Xvisit::handleClientMessage(xcb_client_message_event_t *event)
{
    const uint32_t *data = event->data.data32;
    const bool status = event->type == atoms->xdnd_status;
    if ((!status && event->type != atoms->xdnd_finished) || data[0] != m_target->window()) {
        return false;
    }
    if (!status) {
        run(Facet::facet_visit_done(m_state));
        return true;
    }

    const bool accepts = data[1] & 1;
    if (m_dataSource) {
        if (const QStringList mimeTypes = m_dataSource->mimeTypes(); !mimeTypes.isEmpty()) {
            m_dataSource->accept(accepts ? mimeTypes.constFirst() : QString());
        }
    }
    // TODO: we could optimize via rectangle in data[2] and data[3]
    run(Facet::facet_visit_answered(m_state, accepts, uint32_t(Dnd::atomToClientAction(data[4]))));
    return true;
}

void Xvisit::sendPosition(const QPointF &globalPos)
{
    const int16_t x = Xcb::toXNative(globalPos.x());
    const int16_t y = Xcb::toXNative(globalPos.y());
    if (Facet::facet_visit_moved(m_state, x, y)) {
        send(atoms->xdnd_position, 0, Facet::facet_visit_packed(x, y), XCB_CURRENT_TIME, Dnd::clientActionToAtom(DnDAction(m_state.proposed)));
    }
}

void Xvisit::leave()
{
    run(Facet::facet_visit_leave(m_state));
}

void Xvisit::enter(const QPointF &globalPos)
{
    m_state.entered = true;

    sendEnter();
    sendPosition(globalPos);
}

void Xvisit::sendEnter()
{
    if (!m_dataSource) {
        return;
    }

    const QStringList mimeTypes = m_dataSource->mimeTypes();
    const auto known = [](const QStringList &mimeTypes) {
        QList<xcb_atom_t> atoms;
        for (const QString &mimeType : mimeTypes) {
            if (const xcb_atom_t atom = Xcb::mimeTypeToAtom(mimeType); atom != XCB_ATOM_NONE) {
                atoms << atom;
            }
        }
        return atoms;
    };
    // 3 mimes and less can be sent directly in the XdndEnter message
    const QList<xcb_atom_t> first = known(mimeTypes.first(std::min<qsizetype>(mimeTypes.size(), 3)));
    if (mimeTypes.size() > 3) {
        // need to first transfer all available mime types
        const QList<xcb_atom_t> all = known(mimeTypes);
        xcb_change_property(kwinApp()->x11Connection(), XCB_PROP_MODE_REPLACE, m_dnd->window(), atoms->xdnd_type_list, XCB_ATOM_ATOM, 32, all.size(), all.constData());
    }
    send(atoms->xdnd_enter, Facet::facet_visit_greeting(m_state.version, mimeTypes.size()), first.value(0), first.value(1), first.value(2));
}

void Xvisit::retrieveSupportedActions()
{
    run(Facet::facet_visit_offer(m_state, m_dataSource ? uint32_t(m_dataSource->supportedDragAndDropActions().toInt()) : 0));
}

void Xvisit::drop()
{
    run(Facet::facet_visit_drop(m_state));
}

} // namespace Xwl
} // namespace KWin

#include "moc_drag_wl.cpp"
