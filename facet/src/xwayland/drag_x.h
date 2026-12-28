/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "datasource.h"
#include "facet/bridge.h"

#include <QPointer>

#include <memory>
#include <vector>
#include <xcb/xcb.h>

namespace KWin
{

class Window;

namespace Xwl
{

class Dnd;

// The window of ours that lies over everything while the pointer is over a Wayland window. The X program only sees this one.
struct WlVisit
{
    explicit WlVisit(Window *target);
    ~WlVisit();
    void unmap();

    const xcb_window_t window;
    const QPointer<Window> target;
    Facet::Proxy state;
    bool isMapped = true;

    Q_DISABLE_COPY(WlVisit)
};

/**
 * Something from an X program is dragged.
 */
class XToWlDrag : public QObject
{
    Q_OBJECT

public:
    explicit XToWlDrag(XwlDataSource *source, Dnd *dnd);

    bool moveFilter(Window *target, const QPointF &position);
    bool handleClientMessage(xcb_client_message_event_t *event);
    // The program does not have the selection any more, and may not exist any more.
    void programGone();

private:
    void entered(const uint32_t *data);
    void answer(const WlVisit &visit, xcb_atom_t type, decltype(&Facet::facet_proxy_status) numbers);
    void tryFinish();

    Dnd *const m_dnd;
    // The next drag deletes it, although this one may still wait for its X program
    const QPointer<XwlDataSource> m_source;
    std::unique_ptr<WlVisit> m_visit;
    // The pointer has left, but the program has not said that it knows
    std::vector<std::unique_ptr<WlVisit>> m_oldVisits;
    // Dropped or cancelled
    bool m_isOver = false;
    bool m_isProgramGone = false;

    Q_DISABLE_COPY(XToWlDrag)
};

} // namespace Xwl
} // namespace KWin
