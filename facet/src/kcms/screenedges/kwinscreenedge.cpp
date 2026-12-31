/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
    SPDX-FileCopyrightText: 2020 Cyril Rossi <cyril.rossi@enioka.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "kwinscreenedge.h"

#include "monitor.h"

namespace KWin
{

// Where the edges are in the monitor, by ElectricBorder
static constexpr int s_places[ELECTRIC_COUNT] = {Monitor::Top, Monitor::TopRight, Monitor::Right, Monitor::BottomRight, Monitor::Bottom, Monitor::BottomLeft, Monitor::Left, Monitor::TopLeft};

KWinScreenEdge::KWinScreenEdge(QWidget *parent)
    : QWidget(parent)
{
    m_reference.fill(-1);
    m_default.fill(-1);
    QMetaObject::invokeMethod(this, &KWinScreenEdge::createConnection, Qt::QueuedConnection);
}

KWinScreenEdge::~KWinScreenEdge()
{
}

void KWinScreenEdge::monitorHideEdge(ElectricBorder border, bool hidden)
{
    monitor()->setEdgeHidden(s_places[border], hidden);
}

void KWinScreenEdge::monitorEnableEdge(ElectricBorder border, bool enabled)
{
    monitor()->setEdgeEnabled(s_places[border], enabled);
}

void KWinScreenEdge::monitorAddItem(const QString &item)
{
    for (int place : s_places) {
        monitor()->addEdgeItem(place, item);
    }
}

void KWinScreenEdge::monitorItemSetEnabled(int index, bool enabled)
{
    for (int place : s_places) {
        monitor()->setEdgeItemEnabled(place, index, enabled);
    }
}

KWinScreenEdge::Edges KWinScreenEdge::selected() const
{
    Edges edges;
    for (int border = 0; border < int(ELECTRIC_COUNT); ++border) {
        edges[border] = monitor()->selectedEdgeItem(s_places[border]);
    }
    return edges;
}

void KWinScreenEdge::select(const Edges &edges)
{
    for (int border = 0; border < int(ELECTRIC_COUNT); ++border) {
        if (edges[border] >= 0) {
            monitor()->selectEdgeItem(s_places[border], edges[border]);
        }
    }
}

void KWinScreenEdge::setReference(const Edges &reference, const Edges &defaults)
{
    m_reference = reference;
    m_default = defaults;
    select(m_reference);
}

void KWinScreenEdge::reload()
{
    select(m_reference);
    onChanged();
}

void KWinScreenEdge::setDefaults()
{
    select(m_default);
    onChanged();
}

void KWinScreenEdge::onChanged()
{
    const auto shows = [now = selected()](const Edges &edges) {
        for (int border = 0; border < int(ELECTRIC_COUNT); ++border) {
            if (edges[border] >= 0 && edges[border] != now[border]) {
                return false;
            }
        }
        return true;
    };
    Q_EMIT saveNeededChanged(isSaveNeeded() || !shows(m_reference));
    Q_EMIT defaultChanged(isDefault() && shows(m_default));
}

void KWinScreenEdge::createConnection()
{
    connect(monitor(),
            &Monitor::changed,
            this,
            &KWinScreenEdge::onChanged);
}

bool KWinScreenEdge::isSaveNeeded() const
{
    return false;
}

bool KWinScreenEdge::isDefault() const
{
    return true;
}

} // namespace

#include "moc_kwinscreenedge.cpp"
