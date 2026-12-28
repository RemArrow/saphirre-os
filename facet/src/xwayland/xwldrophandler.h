/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#pragma once

#include "facet/bridge.h"
#include "wayland/abstract_data_source.h"
#include "wayland/abstract_drop_handler.h"

#include <QPointer>

#include <memory>
#include <vector>
#include <xcb/xcb.h>

namespace KWin
{
namespace Xwl
{

class Dnd;

/**
 * Something from a Wayland program is dragged over X windows, or dropped on one.
 */
class XwlDropHandler : public AbstractDropHandler
{
    Q_OBJECT

public:
    explicit XwlDropHandler(Dnd *dnd);

    void updateDragTarget(SurfaceInterface *surface, const QPointF &position, quint32 serial) override;
    void motion(const QPointF &position) override;
    void drop() override;

    bool handleClientMessage(xcb_client_message_event_t *event);
    // Nothing more comes from this window, if it is one of those that were visited.
    void windowDestroyed(xcb_window_t window);

private:
    // TODO: handle ask action
    struct Visit
    {
        const xcb_window_t window;
        const QPointer<AbstractDataSource> source;
        Facet::Visit state;
    };
    // This deletes the visit when it is over.
    void run(Visit &visit, const Facet::Steps<Facet::VisitStep> &steps);
    void enter(Visit &visit);
    void move(Visit &visit, const QPointF &position);
    // Says what the source can do, at first and when that changes.
    void offer(Visit &visit);
    void offerAgain();

    Dnd *const m_dnd;
    // All but the current one wait for the window to say that it has what was dropped
    std::vector<std::unique_ptr<Visit>> m_visits;
    Visit *m_currentVisit = nullptr;
};

}
}
