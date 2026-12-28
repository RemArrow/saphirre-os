/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "dnd.h"
#include "atoms.h"
#include "drag_x.h"
#include "wayland/seat.h"
#include "wayland/surface.h"
#include "wayland_server.h"
#include "xwldrophandler.h"

#include <QTimer>

#include <algorithm>

namespace KWin
{
namespace Xwl
{

Dnd::Dnd(xcb_atom_t atom, QObject *parent)
    : Selection(atom, 8192, parent)
    , m_dropHandler(new XwlDropHandler(this))
{
    makeAware(window());

    connect(waylandServer()->seat(), &SeatInterface::dragStarted, this, &Dnd::startDrag);
    connect(waylandServer()->seat(), &SeatInterface::dragEnded, this, &Dnd::endDrag);
}

Dnd::~Dnd()
{
    // If there is current dnd originating from an x client, we do not want to process the dragEnded()
    // signal while the Dnd is already partially destroyed.
    disconnect(waylandServer()->seat(), nullptr, this, nullptr);
    m_xSource.reset();
}

Facet::DragNames Dnd::names()
{
    return {
        .enter = atoms->xdnd_enter,
        .position = atoms->xdnd_position,
        .status = atoms->xdnd_status,
        .leave = atoms->xdnd_leave,
        .drop = atoms->xdnd_drop,
        .finished = atoms->xdnd_finished,
        .copy = atoms->xdnd_action_copy,
        .move = atoms->xdnd_action_move,
    };
}

void Dnd::makeAware(xcb_window_t window)
{
    xcb_change_property(kwinApp()->x11Connection(), XCB_PROP_MODE_REPLACE, window, atoms->xdnd_aware, XCB_ATOM_ATOM, 32, 1, &Facet::DragVersion);
}

void Dnd::sendClientMessage(xcb_window_t target, xcb_atom_t type, xcb_window_t from, const uint32_t (&numbers)[4])
{
    const xcb_client_message_event_t event{
        .response_type = XCB_CLIENT_MESSAGE,
        .format = 32,
        .sequence = 0,
        .window = target,
        .type = type,
        .data = {.data32 = {from, numbers[0], numbers[1], numbers[2], numbers[3]}},
    };
    static_assert(sizeof(event) == 32, "Would leak stack data otherwise");
    xcb_send_event(kwinApp()->x11Connection(), 0, target, XCB_EVENT_MASK_NO_EVENT, reinterpret_cast<const char *>(&event));
}

void Dnd::selectionClaimed()
{
    if (m_isDragging) {
        return;
    }

    m_xSource.reset();

    // Drags only start with the left pointer button, from an X window
    SeatInterface *seat = waylandServer()->seat();
    SurfaceInterface *origin = seat->focusedPointerSurface();
    if (!origin || origin->client() != waylandServer()->xWaylandConnection() || !seat->isPointerButtonPressed(Qt::LeftButton)) {
        return;
    }
    m_xSource = std::make_unique<XwlDataSource>(this);
    seat->startPointerDrag(m_xSource.get(), origin, seat->pointerPos(), seat->focusedPointerSurfaceTransformation(), seat->pointerButtonSerial(Qt::LeftButton));
}

void Dnd::selectionDisowned()
{
    if (m_currentDrag) {
        m_currentDrag->programGone();
    }
    // This can end them, one after the other
    for (size_t i = m_oldDrags.size(); i-- > 0;) {
        m_oldDrags[i]->programGone();
    }
}

bool Dnd::handleClientMessage(xcb_client_message_event_t *event)
{
    const auto handles = [event](const std::unique_ptr<XToWlDrag> &drag) {
        return drag->handleClientMessage(event);
    };
    return std::ranges::any_of(m_oldDrags, handles) || (m_currentDrag && handles(m_currentDrag)) || m_dropHandler->handleClientMessage(event);
}

bool Dnd::dragMoveFilter(Window *target, const QPointF &position)
{
    return m_currentDrag && m_currentDrag->moveFilter(target, position);
}

void Dnd::startDrag()
{
    m_isDragging = true;
    AbstractDataSource *source = waylandServer()->seat()->dragSource();
    if (ownsDataSource(source)) {
        m_currentDrag = std::make_unique<XToWlDrag>(m_xSource.get(), this);
        setWlSource(nullptr);
        return;
    }
    if (source) {
        connect(source, &AbstractDataSource::aboutToBeDestroyed, this, [this, source] {
            if (source == m_waylandSource) {
                setWlSource(nullptr);
            }
        });
    }
    setWlSource(source);
}

void Dnd::endDrag()
{
    m_isDragging = false;
    if (m_currentDrag && !m_isCurrentOver) {
        m_oldDrags.push_back(std::move(m_currentDrag));
    }
    m_currentDrag.reset();
    m_isCurrentOver = false;
}

void Dnd::finish(XToWlDrag *drag)
{
    if (drag == m_currentDrag.get()) {
        m_isCurrentOver = true;
        return;
    }
    std::erase_if(m_oldDrags, [drag](const auto &old) {
        return old.get() == drag;
    });
}

} // namespace Xwl
} // namespace KWin

#include "moc_dnd.cpp"
