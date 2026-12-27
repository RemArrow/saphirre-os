/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "datasource.h"
#include "drag.h"
#include "facet/bridge.h"
#include "wayland/abstract_data_source.h"

#include <QList>
#include <QPoint>
#include <QPointer>

namespace KWin
{

class Window;

namespace Xwl
{

class XwlDataSource;
class WlVisit;
class Dnd;

class XToWlDrag : public Drag
{
    Q_OBJECT

public:
    explicit XToWlDrag(XwlDataSource *source, Dnd *dnd);

    bool moveFilter(Window *target, const QPointF &position) override;
    bool handleClientMessage(xcb_client_message_event_t *event) override;

    XwlDataSource *source() const
    {
        return m_source;
    }

private:
    void setMimeTypes(const QStringList &offers);
    void setDragTarget();
    void tryFinish();

    Dnd *const m_dnd;
    // The next drag deletes it, although this one may still wait for its X program
    QPointer<XwlDataSource> m_source;

    WlVisit *m_visit = nullptr;
    QList<WlVisit *> m_oldVisits;

    Q_DISABLE_COPY(XToWlDrag)
};

class WlVisit : public QObject
{
    Q_OBJECT

public:
    WlVisit(Window *target, XToWlDrag *drag, Dnd *dnd);
    ~WlVisit() override;

    bool handleClientMessage(xcb_client_message_event_t *event);
    // Whether it is over already. Otherwise, the X program still has to say so.
    bool leave();

    Window *target() const
    {
        return m_target;
    }
    const Facet::Proxy &state() const
    {
        return m_state;
    }
    void sendFinished();

Q_SIGNALS:
    void entered(const QStringList &mimeTypes);
    void finish(WlVisit *self);

private:
    uint32_t chosenAction() const;
    static QStringList offeredMimeTypes(const uint32_t *data);
    void unmapProxyWindow();

    Window *m_target;
    const xcb_window_t m_window;
    Dnd *const m_dnd;
    QPointer<XwlDataSource> m_source;
    Facet::Proxy m_state;
    bool m_mapped = true;

    Q_DISABLE_COPY(WlVisit)
};

} // namespace Xwl
} // namespace KWin
