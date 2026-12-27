/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "drag.h"
#include "facet/bridge.h"
#include "wayland/abstract_data_source.h"

#include <QList>
#include <QPoint>
#include <QPointer>

namespace KWin
{

class SurfaceInterface;
class Window;
class X11Window;

namespace Xwl
{

class Xvisit;
class Dnd;

class WlToXDrag : public Drag
{
    Q_OBJECT
    using Drag::Drag;

public:
    explicit WlToXDrag(Dnd *dnd);
    bool moveFilter(Window *target, const QPointF &position) override;
    bool handleClientMessage(xcb_client_message_event_t *event) override;

private:
    Dnd *const m_dnd;
    Q_DISABLE_COPY(WlToXDrag)
};

// visit to an X window
class Xvisit : public QObject
{
    Q_OBJECT

public:
    // TODO: handle ask action

    Xvisit(X11Window *target, AbstractDataSource *dataSource, Dnd *dnd, QObject *parent);

    bool handleClientMessage(xcb_client_message_event_t *event);

    void sendPosition(const QPointF &globalPos);
    void enter(const QPointF &globalPos);
    void leave();
    void drop();

    bool isFinished() const
    {
        return m_state.finished;
    }
    X11Window *target() const
    {
        return m_target;
    }

Q_SIGNALS:
    void finished();

private:
    // Whoever hears that the visit is finished deletes it, so nothing can come after this.
    void run(const Facet::Steps<Facet::VisitStep> &steps);
    void send(xcb_atom_t type, uint32_t second = 0, uint32_t third = 0, uint32_t fourth = 0, uint32_t fifth = 0);
    void sendEnter();
    void retrieveSupportedActions();

    Dnd *const m_dnd;
    X11Window *m_target;
    QPointer<AbstractDataSource> m_dataSource;
    Facet::Visit m_state;

    Q_DISABLE_COPY(Xvisit)
};

} // namespace Xwl
} // namespace KWin
