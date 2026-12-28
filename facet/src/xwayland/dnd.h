/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "selection.h"

#include <memory>
#include <vector>

namespace KWin
{

class Window;

namespace Xwl
{

class XToWlDrag;
class XwlDropHandler;

/**
 * Represents the drag and drop mechanism, on X side this is the XDND protocol.
 * For more information on XDND see: https://johnlindal.wixsite.com/xdnd
 */
class Dnd : public Selection
{
    Q_OBJECT

public:
    explicit Dnd(xcb_atom_t atom, QObject *parent);
    ~Dnd() override;

    static Facet::DragNames names();
    // Says that a window understands the protocol.
    static void makeAware(xcb_window_t window);
    // The numbers come after our own window.
    static void sendClientMessage(xcb_window_t target, xcb_atom_t type, xcb_window_t from, const uint32_t (&numbers)[4]);

    XwlDropHandler *dropHandler() const
    {
        return m_dropHandler;
    }
    bool dragMoveFilter(Window *target, const QPointF &position);
    // This drag is over, and is deleted, at once or when the seat is done with it.
    void finish(XToWlDrag *drag);

private:
    void selectionClaimed() override;
    void selectionDisowned() override;
    bool handleClientMessage(xcb_client_message_event_t *event) override;

    void startDrag();
    void endDrag();

    bool m_isDragging = false;
    bool m_isCurrentOver = false;
    // Only if it comes from an X program
    std::unique_ptr<XToWlDrag> m_currentDrag;
    // They wait for the program that they come from, or for the one that they were dropped on
    std::vector<std::unique_ptr<XToWlDrag>> m_oldDrags;
    XwlDropHandler *const m_dropHandler;

    Q_DISABLE_COPY(Dnd)
};

} // namespace Xwl
} // namespace KWin
