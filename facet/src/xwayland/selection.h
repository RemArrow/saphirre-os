/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "facet/bridge.h"
#include "utils/filedescriptor.h"

#include <QList>
#include <QObject>

#include <optional>
#include <xcb/xcb.h>

struct xcb_xfixes_selection_notify_event_t;

class QTimer;

namespace KWin
{

class AbstractDataSource;

namespace Xwl
{

class TransferWltoX;
class TransferXtoWl;
class XwlDataSource;

/**
 * The Selection class represents an X selection. Three selections are supported by us: the clipboard,
 * the primary selection, and the XDND selection.
 *
 * At any moment in time, a selection can have either a Wayland source or an X11 source.
 *
 * If a Wayland source is attached to the selection, we will claim the ownership of the selection. If
 * the selection is claimed by another X client, a proxy data source will be created and set as the current
 * data source.
 *
 * Note that with the clipboard and the primary selection, an X11 client can read Wayland data sources
 * only if it is focused. X11 clients can write to the clipboard and the primary selection regardless of
 * whether they are focused or not.
 */
class Selection : public QObject
{
    Q_OBJECT

public:
    static void sendSelectionNotify(xcb_selection_request_event_t *event, bool success);
    // A window of ours that is never shown, or only to get the events for something else.
    static xcb_window_t createWindow(uint16_t size);
    // A list of atoms, if that is what the property of a window has. Whoever wrote it, it may be anything.
    static std::optional<QList<xcb_atom_t>> readAtoms(bool deletes, xcb_window_t window, xcb_atom_t property, xcb_atom_t type, uint32_t most = Facet::SelectionMostTypes);

    bool filterEvent(xcb_generic_event_t *event);

    xcb_window_t window() const
    {
        return m_state.window;
    }
    void setTimestamp(xcb_timestamp_t timestamp)
    {
        m_state.since = timestamp;
    }

    bool ownsDataSource(AbstractDataSource *dataSource) const;

    void startTransferToWayland(const QString &mimeType, FileDescriptor fd);

protected:
    Selection(xcb_atom_t atom, uint16_t size, QObject *parent);

    static bool x11ClientsCanAccessSelection();

    // Called when the selection is claimed or disowned by somebody else, not us.
    virtual void selectionClaimed() = 0;
    virtual void selectionDisowned()
    {
    }

    void requestTargets();
    virtual void targetsReceived(const QStringList &mimeTypes)
    {
    }

    virtual bool handleClientMessage(xcb_client_message_event_t *event)
    {
        return false;
    }
    // sets the current provider of the selection
    void setWlSource(AbstractDataSource *source);

    // Active source, if any. Only one of them at max can exist
    // at the same time.
    AbstractDataSource *m_waylandSource = nullptr;
    std::unique_ptr<XwlDataSource> m_xSource;

private:
    bool handleXfixesNotify(xcb_xfixes_selection_notify_event_t *event);
    bool handleSelectionRequest(xcb_selection_request_event_t *event);
    bool handleSelectionNotify(xcb_selection_notify_event_t *event);
    bool handlePropertyNotify(xcb_property_notify_event_t *event);
    bool handleSelectionTargets(xcb_selection_notify_event_t *event);

    bool startTransferToX(xcb_selection_request_event_t *event);
    template<typename T>
    T *follow(QList<T *> &transfers, T *transfer);
    // Timeout transfers, which have become inactive due to client errors.
    void timeoutTransfers();

    const xcb_atom_t m_atom;
    Facet::SelectionState m_state;

    // active transfers
    QList<TransferWltoX *> m_wlToXTransfers;
    QList<TransferXtoWl *> m_xToWlTransfers;
    std::unique_ptr<QTimer> m_timeoutTransfers;

    Q_DISABLE_COPY(Selection)
};

} // namespace Xwl
} // namespace KWin
