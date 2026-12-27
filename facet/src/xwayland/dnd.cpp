/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "dnd.h"
#include "atoms.h"
#include "databridge.h"
#include "drag_wl.h"
#include "drag_x.h"
#include "wayland/seat.h"
#include "wayland/surface.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"
#include "xwayland.h"
#include "xwldrophandler.h"

#include <xcb/xcb.h>

namespace KWin
{
namespace Xwl
{

XwlDropHandler *Dnd::dropHandler() const
{
    return m_dropHandler;
}

// TODO: get current screen size and connect to changes
Dnd::Dnd(xcb_atom_t atom, QObject *parent)
    : Selection(atom, 8192, parent)
    , m_dropHandler(new XwlDropHandler(this))
{
    makeAware(window());

    connect(waylandServer()->seat(), &SeatInterface::dragStarted, this, &Dnd::startDrag);
    connect(waylandServer()->seat(), &SeatInterface::dragEnded, this, &Dnd::endDrag);
}

void Dnd::makeAware(xcb_window_t window)
{
    xcb_change_property(kwinApp()->x11Connection(), XCB_PROP_MODE_REPLACE, window, atoms->xdnd_aware, XCB_ATOM_ATOM, 32, 1, &Facet::DragVersion);
}

Dnd::~Dnd()
{
    // If there is current dnd originating from an x client, we do not want to process the dragEnded()
    // signal while the Dnd is already partially destroyed.
    disconnect(waylandServer()->seat(), &SeatInterface::dragStarted, this, &Dnd::startDrag);
    disconnect(waylandServer()->seat(), &SeatInterface::dragEnded, this, &Dnd::endDrag);
    m_xSource.reset();
    // A drag that still waits for its X program would do something in two seconds, without a connection to the X server
    delete m_currentDrag;
    qDeleteAll(m_oldDrags);
}

void Dnd::selectionClaimed()
{
    if (m_currentDrag) {
        return;
    }

    m_xSource.reset();

    SeatInterface *seat = waylandServer()->seat();
    auto *originSurface = seat->focusedPointerSurface();
    if (!originSurface || originSurface->client() != waylandServer()->xWaylandConnection()) {
        return;
    }
    if (!seat->isPointerButtonPressed(Qt::LeftButton)) {
        // we only allow drags to be started on (left) pointer button being
        // pressed for now
        return;
    }

    m_xSource = std::make_unique<XwlDataSource>(this);
    seat->startPointerDrag(m_xSource.get(), seat->focusedPointerSurface(), seat->pointerPos(), seat->focusedPointerSurfaceTransformation(), seat->pointerButtonSerial(Qt::LeftButton));
}

bool Dnd::handleClientMessage(xcb_client_message_event_t *event)
{
    const auto handles = [event](Drag *drag) {
        return drag->handleClientMessage(event);
    };
    return std::ranges::any_of(std::as_const(m_oldDrags), handles) || (m_currentDrag && handles(m_currentDrag));
}

bool Dnd::dragMoveFilter(Window *target, const QPointF &position)
{
    Q_ASSERT(m_currentDrag);
    return m_currentDrag->moveFilter(target, position);
}

void Dnd::startDrag()
{
    Q_ASSERT(!m_currentDrag);

    auto dragSource = waylandServer()->seat()->dragSource();
    if (ownsDataSource(dragSource)) {
        m_currentDrag = new XToWlDrag(m_xSource.get(), this);
        setWlSource(nullptr);
    } else {
        m_currentDrag = new WlToXDrag(this);
        connect(dragSource, &AbstractDataSource::aboutToBeDestroyed, this, [this, dragSource] {
            if (dragSource == m_waylandSource) {
                setWlSource(nullptr);
            }
        });
        setWlSource(dragSource);
    }
}

void Dnd::endDrag()
{
    Q_ASSERT(m_currentDrag);

    connect(m_currentDrag, &Drag::finish, this, &Dnd::clearOldDrag);
    m_oldDrags << m_currentDrag;

    m_currentDrag = nullptr;
}

void Dnd::clearOldDrag(Drag *drag)
{
    m_oldDrags.removeOne(drag);
    delete drag;
}

// There is also XdndActionAsk, but we currently do not support it, and need some test client first.
DnDAction Dnd::atomToClientAction(xcb_atom_t atom)
{
    return atom == atoms->xdnd_action_copy ? DnDAction::Copy : atom == atoms->xdnd_action_move ? DnDAction::Move
                                                                                               : DnDAction::None;
}

xcb_atom_t Dnd::clientActionToAtom(DnDAction action)
{
    return action == DnDAction::Copy ? atoms->xdnd_action_copy : action == DnDAction::Move ? atoms->xdnd_action_move
                                                                                           : xcb_atom_t(XCB_ATOM_NONE);
}

} // namespace Xwl
} // namespace KWin

#include "moc_dnd.cpp"
