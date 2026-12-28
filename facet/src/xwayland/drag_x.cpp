/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "drag_x.h"
#include "atoms.h"
#include "dnd.h"
#include "utils/xcbutils.h"
#include "wayland/seat.h"
#include "wayland/surface.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"

#include <QTimer>

#include <algorithm>

namespace KWin
{
namespace Xwl
{

WlVisit::WlVisit(Window *target)
    : window(Selection::createWindow(8192)) // TODO: get current screen size and connect to changes
    , target(target)
{
    Dnd::makeAware(window);
    xcb_map_window(kwinApp()->x11Connection(), window);
    workspace()->addManualOverlay(window);
    workspace()->updateStackingOrder(true);
}

WlVisit::~WlVisit()
{
    xcb_destroy_window(kwinApp()->x11Connection(), window);
}

void WlVisit::unmap()
{
    if (std::exchange(isMapped, false)) {
        xcb_unmap_window(kwinApp()->x11Connection(), window);
        workspace()->removeManualOverlay(window);
        workspace()->updateStackingOrder(true);
    }
}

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
            m_isOver = true;
            QTimer::singleShot(2000, this, [this] {
                if (m_visit && m_visit->state.entered && m_visit->state.dropped) {
                    answer(*m_visit, atoms->xdnd_finished, Facet::facet_proxy_end);
                }
                m_dnd->finish(this);
            });
        }
    });
    connect(source, &XwlDataSource::finished, this, &XToWlDrag::tryFinish);
    connect(source, &XwlDataSource::cancelled, this, [this] {
        m_isOver = true;
        if (m_visit) {
            m_visit->unmap();
        }
        tryFinish();
    });
}

bool XToWlDrag::moveFilter(Window *target, const QPointF &position)
{
    SeatInterface *seat = waylandServer()->seat();
    if (!seat->isDragPointer()) {
        return false;
    }

    seat->notifyPointerMotion(position);
    seat->notifyDragMotion(position);

    if (m_visit && target && m_visit->target == target) {
        // still same Wl target, wait for X events
        return true;
    }
    const bool wasVisiting = m_visit != nullptr;
    if (m_visit) {
        m_visit->unmap();
        if (!m_visit->state.finished) {
            m_oldVisits.push_back(std::move(m_visit));
        }
        m_visit.reset();
    }
    if (target && target->surface() && target->surface()->client() != waylandServer()->xWaylandConnection()) {
        m_visit = std::make_unique<WlVisit>(target);
    } else if (wasVisiting) {
        // X handles its own windows. The last received enter event is now void, wait for the next one.
        seat->setDragTarget(nullptr, nullptr, QPointF(), QMatrix4x4());
    }
    return true;
}

bool XToWlDrag::handleClientMessage(xcb_client_message_event_t *event)
{
    const auto old = std::ranges::find(m_oldVisits, event->window, [](const auto &visit) {
        return visit->window;
    });
    if (old == m_oldVisits.end() && (!m_visit || m_visit->window != event->window)) {
        return false;
    }
    WlVisit &visit = old == m_oldVisits.end() ? *m_visit : **old;
    const Facet::ProxyHeard heard = Facet::facet_proxy_hear(visit.state, Dnd::names(), event->type, event->data.data32, visit.target);
    if (heard.isTimed) {
        m_dnd->setTimestamp(heard.time);
    }
    switch (heard.news) {
    case Facet::ProxyHeard::News::Foreign:
        return false;
    case Facet::ProxyHeard::News::Nothing:
        break;
    case Facet::ProxyHeard::News::Entered:
        entered(event->data.data32);
        break;
    case Facet::ProxyHeard::News::Wants:
        if (m_source) {
            m_source->setExclusiveAction(DnDAction(visit.state.action));
        }
        [[fallthrough]];
    case Facet::ProxyHeard::News::Moved:
        answer(visit, atoms->xdnd_status, Facet::facet_proxy_status);
        break;
    case Facet::ProxyHeard::News::Finished:
        visit.unmap();
        if (old != m_oldVisits.end()) {
            m_oldVisits.erase(old);
        } else if (m_isOver) {
            tryFinish();
        }
        break;
    }
    return true;
}

void XToWlDrag::entered(const uint32_t *data)
{
    QStringList mimeTypes;
    // Bit 0 in data[1] indicates whether mime types are stored in the XdndTypeList property or in data[2..5].
    if (data[1] & 1) {
        for (const auto list = Selection::readAtoms(false, data[0], atoms->xdnd_type_list, XCB_ATOM_ATOM); const xcb_atom_t atom : list.value_or(QList<xcb_atom_t>())) {
            mimeTypes += Xcb::atomToMimeTypes(atom);
        }
    } else {
        for (int i = 2; i < 5; i++) {
            mimeTypes += Xcb::atomToMimeTypes(data[i]);
        }
    }
    if (m_source) {
        m_source->setMimeTypes(mimeTypes);
    }

    SeatInterface *seat = waylandServer()->seat();
    Window *target = m_visit ? m_visit->target.get() : nullptr;
    SurfaceInterface *surface = target ? target->surface() : nullptr;
    if (AbstractDropHandler *handler = surface ? seat->dropHandlerForSurface(surface) : nullptr) {
        seat->setDragTarget(handler, surface, seat->pointerPos(), target->inputTransformation());
    }
}

void XToWlDrag::answer(const WlVisit &visit, xcb_atom_t type, decltype(&Facet::facet_proxy_status) numbers)
{
    uint32_t to[4];
    numbers(visit.state, m_source ? uint32_t(m_source->selectedDndAction()) : 0, to);
    Dnd::sendClientMessage(visit.state.source, type, visit.window, to);
}

void XToWlDrag::programGone()
{
    m_isProgramGone = true;
    if (m_isOver) {
        tryFinish();
    }
}

void XToWlDrag::tryFinish()
{
    switch (Facet::facet_drag_close(m_visit ? &m_visit->state : nullptr, !m_source || m_source->isDndCancelled(), m_source && m_source->isDndFinished(), m_isProgramGone)) {
    case Facet::DragClose::Wait:
        break;
    case Facet::DragClose::TellAndEnd:
        answer(*m_visit, atoms->xdnd_finished, Facet::facet_proxy_end);
        [[fallthrough]];
    case Facet::DragClose::End:
        m_dnd->finish(this);
        break;
    }
}

} // namespace Xwl
} // namespace KWin

#include "moc_drag_x.cpp"
