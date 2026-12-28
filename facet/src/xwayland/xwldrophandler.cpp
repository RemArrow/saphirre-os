/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "xwldrophandler.h"
#include "atoms.h"
#include "dnd.h"
#include "utils/xcbutils.h"
#include "wayland/seat.h"
#include "wayland_server.h"
#include "workspace.h"
#include "x11window.h"

#include <algorithm>

namespace KWin::Xwl
{

XwlDropHandler::XwlDropHandler(Dnd *dnd)
    : AbstractDropHandler(dnd)
    , m_dnd(dnd)
{
}

void XwlDropHandler::run(Visit &visit, const Facet::Steps<Facet::VisitStep> &steps)
{
    for (const Facet::VisitStep &step : steps) {
        switch (step.kind) {
        case Facet::VisitStep::Kind::Send:
            Dnd::sendClientMessage(visit.window, step.what, m_dnd->window(), step.numbers);
            break;
        case Facet::VisitStep::Kind::Here:
            move(visit, waylandServer()->seat()->pointerPos());
            break;
        case Facet::VisitStep::Kind::Kept:
            move(visit, QPoint(visit.state.kept[0], visit.state.kept[1]));
            break;
        case Facet::VisitStep::Kind::Action:
            // As we skip the client data device, we do action negotiation directly then tell the source.
            if (visit.source) {
                visit.source->dndAction(DnDAction(step.what));
            }
            break;
        case Facet::VisitStep::Kind::Received:
            if (visit.source) {
                visit.source->dndFinished();
            }
            break;
        case Facet::VisitStep::Kind::Refused:
            if (visit.source) {
                visit.source->accept(QString());
            }
            break;
        case Facet::VisitStep::Kind::Lost:
            if (visit.source) {
                visit.source->dndCancelled();
            }
            break;
        case Facet::VisitStep::Kind::Finish:
            if (m_currentVisit == &visit) {
                m_currentVisit = nullptr;
            }
            std::erase_if(m_visits, [&visit](const auto &other) {
                return other.get() == &visit;
            });
            return;
        }
    }
}

void XwlDropHandler::updateDragTarget(SurfaceInterface *surface, const QPointF &position, quint32 serial)
{
    const X11Window *window = workspace()->findClient([surface](const X11Window *c) {
        return c->surface() == surface;
    });
    if (m_currentVisit && window && m_currentVisit->window == window->window()) {
        return;
    }
    if (m_currentVisit) {
        run(*m_currentVisit, Facet::facet_visit_leave(m_currentVisit->state, Dnd::names()));
        m_currentVisit = nullptr;
    }
    if (!window) {
        return;
    }

    auto visit = std::make_unique<Visit>(window->window(), waylandServer()->seat()->dragSource());
    const auto version = Selection::readAtoms(false, visit->window, atoms->xdnd_aware, XCB_GET_PROPERTY_TYPE_ANY, 1);
    if (!Facet::facet_visit_meet(visit->state, version.has_value(), version ? version->value(0) : 0)) {
        return;
    }
    offer(*visit);
    if (visit->source) {
        connect(visit->source, &AbstractDataSource::supportedDragAndDropActionsChanged, this, &XwlDropHandler::offerAgain, Qt::UniqueConnection);
    }
    enter(*visit);
    move(*visit, position);
    m_currentVisit = visit.get();
    m_visits.push_back(std::move(visit));
}

void XwlDropHandler::enter(Visit &visit)
{
    QList<xcb_atom_t> types;
    for (const QStringList mimeTypes = visit.source ? visit.source->mimeTypes() : QStringList(); const QString &mimeType : mimeTypes) {
        types << Xcb::mimeTypeToAtom(mimeType);
    }
    const Facet::Steps<Facet::VisitStep> steps = Facet::facet_visit_enter(visit.state, Dnd::names(), types.constData(), types.size());
    if (types.size() > qsizetype(Facet::DragTypesInMessage)) {
        // need to first transfer all available mime types
        types.removeAll(XCB_ATOM_NONE);
        xcb_change_property(kwinApp()->x11Connection(), XCB_PROP_MODE_REPLACE, m_dnd->window(), atoms->xdnd_type_list, XCB_ATOM_ATOM, 32, types.size(), types.constData());
    }
    run(visit, steps);
}

void XwlDropHandler::move(Visit &visit, const QPointF &position)
{
    run(visit, Facet::facet_visit_moved(visit.state, Dnd::names(), Xcb::toXNative(position.x()), Xcb::toXNative(position.y())));
}

void XwlDropHandler::offer(Visit &visit)
{
    run(visit, Facet::facet_visit_offer(visit.state, visit.source ? uint32_t(visit.source->supportedDragAndDropActions().toInt()) : 0));
}

void XwlDropHandler::offerAgain()
{
    for (const auto &visit : m_visits) {
        if (visit->source == sender()) {
            offer(*visit);
        }
    }
}

void XwlDropHandler::motion(const QPointF &position)
{
    if (m_currentVisit) {
        move(*m_currentVisit, position);
    }
}

void XwlDropHandler::drop()
{
    if (m_currentVisit) {
        run(*m_currentVisit, Facet::facet_visit_drop(m_currentVisit->state, Dnd::names()));
    }
}

bool XwlDropHandler::handleClientMessage(xcb_client_message_event_t *event)
{
    const uint32_t *data = event->data.data32;
    const bool isStatus = event->type == atoms->xdnd_status;
    const auto it = std::ranges::find(m_visits, data[0], [](const auto &visit) {
        return visit->window;
    });
    if (it == m_visits.end() || (!isStatus && event->type != atoms->xdnd_finished)) {
        return false;
    }
    Visit &visit = **it;
    if (!isStatus) {
        run(visit, Facet::facet_visit_done(visit.state));
        return true;
    }

    const bool accepts = data[1] & 1;
    if (const QStringList mimeTypes = visit.source ? visit.source->mimeTypes() : QStringList(); !mimeTypes.isEmpty()) {
        visit.source->accept(accepts ? mimeTypes.constFirst() : QString());
    }
    // TODO: we could optimize via rectangle in data[2] and data[3]
    run(visit, Facet::facet_visit_answered(visit.state, Dnd::names(), accepts, data[4]));
    return true;
}

void XwlDropHandler::windowDestroyed(xcb_window_t window)
{
    // This deletes them, one after the other
    for (size_t i = m_visits.size(); i-- > 0;) {
        if (m_visits[i]->window == window) {
            run(*m_visits[i], Facet::facet_visit_gone(m_visits[i]->state));
        }
    }
}

}

#include "moc_xwldrophandler.cpp"
