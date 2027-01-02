/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "facet/bridge.h"
#include "utils/filedescriptor.h"

#include <QObject>
#include <QSocketNotifier>

#include <xcb/xcb.h>

namespace KWin
{
namespace Xwl
{

/**
 * Represents for an arbitrary selection a data transfer between
 * sender and receiver.
 *
 * Lives for the duration of the transfer and must be cleaned up
 * externally afterwards. For that the owner should connect to the
 * @c finished() signal.
 */
class Transfer : public QObject
{
    Q_OBJECT

public:
    Transfer(FileDescriptor fd, QObject *parent = nullptr);

    virtual bool handlePropertyNotify(xcb_property_notify_event_t *event) = 0;
    /**
     * Has to be called again and again. When nothing happens between two calls, the transfer ends.
     */
    virtual void timeout();

Q_SIGNALS:
    void finished();

protected:
    void endTransfer();

    FileDescriptor m_fd;
    std::unique_ptr<QSocketNotifier> m_notifier;
    bool m_timeout = false;

    Q_DISABLE_COPY(Transfer)
};

/**
 * Represents a transfer from a Wayland native source to an X window.
 */
class TransferWltoX : public Transfer
{
    Q_OBJECT

public:
    TransferWltoX(const xcb_selection_request_event_t &request, FileDescriptor fd, QObject *parent = nullptr);

    void startTransferFromSource();
    bool handlePropertyNotify(xcb_property_notify_event_t *event) override;

private:
    void run(const Facet::Steps<Facet::OutgoingStep> &steps);
    void announce();
    void readWlSource();
    void setProperty(xcb_atom_t type, uint8_t format, uint32_t length, const void *data);

    xcb_selection_request_event_t m_request;
    const std::unique_ptr<Facet::Outgoing, decltype(&Facet::facet_outgoing_free)> m_state{Facet::facet_outgoing_new(), Facet::facet_outgoing_free};

    Q_DISABLE_COPY(TransferWltoX)
};

/**
 * Represents a transfer from an X window to a Wayland native client.
 */
class TransferXtoWl : public Transfer
{
    Q_OBJECT

public:
    TransferXtoWl(xcb_atom_t selection, xcb_atom_t target, FileDescriptor fd, xcb_timestamp_t timestamp, xcb_window_t parentWindow, QObject *parent = nullptr);
    ~TransferXtoWl() override;

    void timeout() override;
    bool handleSelectionNotify(xcb_selection_notify_event_t *event);
    bool handlePropertyNotify(xcb_property_notify_event_t *event) override;

private:
    void run(Facet::IncomingNext next);
    void fetch(bool first);
    void write();

    xcb_window_t m_window;
    // The property, for as long as it is not written completely
    std::unique_ptr<xcb_get_property_reply_t, decltype(&free)> m_property{nullptr, &free};
    Facet::Incoming m_state;

    Q_DISABLE_COPY(TransferXtoWl)
};

} // namespace Xwl
} // namespace KWin
