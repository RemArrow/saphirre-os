/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "clipboard.h"
#include "datasource.h"
#include "wayland/display.h"
#include "wayland/seat.h"
#include "wayland_server.h"
#include "workspace.h"

namespace KWin
{
namespace Xwl
{

Clipboard::Clipboard(xcb_atom_t atom, bool primary, QObject *parent)
    : Selection(atom, 10, parent)
    , m_primary(primary)
{
    connect(waylandServer()->seat(), primary ? &SeatInterface::primarySelectionChanged : &SeatInterface::selectionChanged, this, &Clipboard::onSelectionChanged);
    connect(workspace(), &Workspace::windowActivated, this, &Clipboard::onActiveWindowChanged);
}

Clipboard::~Clipboard()
{
    // If m_xSource is the current selection, we do not want onSelectionChanged() to get called
    // while the Clipboard is already partially destroyed.
    disconnect(waylandServer()->seat(), nullptr, this, nullptr);
    m_xSource.reset();
}

void Clipboard::offer(bool changed)
{
    SeatInterface *seat = waylandServer()->seat();
    AbstractDataSource *current = m_primary ? seat->primarySelection() : seat->selection();
    switch (Facet::facet_selection_offer(current, ownsDataSource(current), x11ClientsCanAccessSelection(), changed)) {
    case Facet::SelectionOffer::Current:
        setWlSource(current);
        break;
    case Facet::SelectionOffer::Nothing:
        setWlSource(nullptr);
        break;
    case Facet::SelectionOffer::Keep:
        break;
    }
}

void Clipboard::onSelectionChanged()
{
    offer(true);
}

void Clipboard::onActiveWindowChanged()
{
    offer(false);
}

void Clipboard::selectionDisowned()
{
    m_xSource.reset();
}

void Clipboard::selectionClaimed()
{
    requestTargets();
}

void Clipboard::targetsReceived(const QStringList &mimeTypes)
{
    auto newSelection = std::make_unique<XwlDataSource>(this);
    newSelection->setMimeTypes(mimeTypes);

    // we keep the old selection around because the seat needs it to be still alive
    std::swap(m_xSource, newSelection);
    SeatInterface *seat = waylandServer()->seat();
    const quint32 serial = waylandServer()->display()->nextSerial();
    if (m_primary) {
        seat->setPrimarySelection(m_xSource.get(), serial);
    } else {
        seat->setSelection(m_xSource.get(), serial);
    }
}

} // namespace Xwl
} // namespace KWin

#include "moc_clipboard.cpp"
