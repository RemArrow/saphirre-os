/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "screenedgehandler.h"

#include "facet/scripting.h"
#include "screenedge.h"
#include "workspace.h"

#include <QAction>

namespace KWin
{

ScreenEdgeHandler::ScreenEdgeHandler(QObject *parent)
    : QObject(parent)
    , m_enabled(true)
    , m_edge(NoEdge)
    , m_action(new QAction(this))
{
    connect(m_action, &QAction::triggered, this, &ScreenEdgeHandler::activated);
}

ScreenEdgeHandler::~ScreenEdgeHandler()
{
}

void ScreenEdgeHandler::hold(bool on)
{
    ScreenEdges *edges = workspace()->screenEdges();
    const auto border = static_cast<ElectricBorder>(m_edge);
    switch (Facet::facet_script_hold(m_enabled, m_edge, int(m_mode))) {
    case Facet::EdgeHold::Nothing:
        break;
    case Facet::EdgeHold::Pointer:
        on ? edges->reserve(border, this, "borderActivated") : edges->unreserve(border, this);
        break;
    case Facet::EdgeHold::Touch:
        on ? edges->reserveTouch(border, m_action) : edges->unreserveTouch(border, m_action);
        break;
    }
}

template<typename T>
bool ScreenEdgeHandler::change(T &what, T to)
{
    if (what == to) {
        return false;
    }
    hold(false);
    what = to;
    hold(true);
    return true;
}

void ScreenEdgeHandler::setEnabled(bool enabled)
{
    if (change(m_enabled, enabled)) {
        Q_EMIT enabledChanged();
    }
}

void ScreenEdgeHandler::setEdge(Edge edge)
{
    if (change(m_edge, edge)) {
        Q_EMIT edgeChanged();
    }
}

void ScreenEdgeHandler::setMode(Mode mode)
{
    if (change(m_mode, mode)) {
        Q_EMIT modeChanged();
    }
}

bool ScreenEdgeHandler::borderActivated(ElectricBorder edge)
{
    if (edge != static_cast<ElectricBorder>(m_edge) || !m_enabled) {
        return false;
    }
    Q_EMIT activated();
    return true;
}

} // namespace

#include "moc_screenedgehandler.cpp"
