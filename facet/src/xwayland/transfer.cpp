/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "transfer.h"
#include "atoms.h"
#include "selection.h"
#include "xwayland.h"

#include <xcb/xcb_event.h>
#include <xcb/xfixes.h>

#include <cerrno>
#include <unistd.h>

#include <xwayland_logging.h>

namespace KWin
{
namespace Xwl
{

Transfer::Transfer(FileDescriptor fd, QObject *parent)
    : QObject(parent)
    , m_fd(std::move(fd))
{
}

void Transfer::timeout()
{
    if (m_timeout) {
        endTransfer();
    }
    m_timeout = true;
}

void Transfer::endTransfer()
{
    m_notifier.reset();
    m_fd.reset();
    Q_EMIT finished();
}

TransferWltoX::TransferWltoX(const xcb_selection_request_event_t &request, FileDescriptor fd, QObject *parent)
    : Transfer(std::move(fd), parent)
    , m_request(request)
{
}

void TransferWltoX::startTransferFromSource()
{
    m_notifier = std::make_unique<QSocketNotifier>(m_fd.get(), QSocketNotifier::Read);
    connect(m_notifier.get(), &QSocketNotifier::activated, this, &TransferWltoX::readWlSource);
}

void TransferWltoX::setProperty(xcb_atom_t type, uint8_t format, uint32_t length, const void *data)
{
    xcb_change_property(kwinApp()->x11Connection(), XCB_PROP_MODE_REPLACE, m_request.requestor, m_request.property, type, format, length, data);
}

void TransferWltoX::run(const Facet::Steps<Facet::OutgoingStep> &steps)
{
    for (const Facet::OutgoingStep step : steps) {
        switch (step) {
        case Facet::OutgoingStep::Send: {
            uint32_t size;
            const char *chunk = Facet::facet_outgoing_oldest(*m_state, size);
            setProperty(m_request.target, 8, size, chunk);
            m_timeout = false;
            break;
        }
        case Facet::OutgoingStep::Announce:
            announce();
            break;
        case Facet::OutgoingStep::Notify:
            Selection::sendSelectionNotify(&m_request, true);
            break;
        case Facet::OutgoingStep::Pause:
        case Facet::OutgoingStep::Resume:
            m_notifier->setEnabled(step == Facet::OutgoingStep::Resume);
            break;
        case Facet::OutgoingStep::StopReading:
            m_notifier.reset();
            break;
        case Facet::OutgoingStep::SendEnd:
            setProperty(m_request.target, 8, 0, nullptr);
            break;
        case Facet::OutgoingStep::End:
            endTransfer();
            break;
        }
    }
}

void TransferWltoX::announce()
{
    xcb_connection_t *xcbConn = kwinApp()->x11Connection();

    // Note that m_request.requestor can be one of the managed windows. In which case, the event mask
    // should not be overwritten with only the PropertyChange flag, otherwise we can stop receiving
    // the WM-relevant events, for example FocusIn events.
    xcb_get_window_attributes_cookie_t cookie = xcb_get_window_attributes(xcbConn, m_request.requestor);
    if (xcb_get_window_attributes_reply_t *reply = xcb_get_window_attributes_reply(xcbConn, cookie, nullptr)) {
        if (!(reply->your_event_mask & XCB_EVENT_MASK_PROPERTY_CHANGE)) {
            uint32_t mask = reply->your_event_mask | XCB_EVENT_MASK_PROPERTY_CHANGE;
            xcb_change_window_attributes(xcbConn, m_request.requestor, XCB_CW_EVENT_MASK, &mask);
        }

        free(reply);
    }

    setProperty(atoms->incr, 32, 1, &Facet::OutgoingAnnounced);
}

void TransferWltoX::readWlSource()
{
    size_t size;
    char *space = Facet::facet_outgoing_space(*m_state, size);
    const ssize_t length = read(m_fd.get(), space, size);
    if (length == -1) {
        // TODO: cleanup X side?
        qCWarning(KWIN_XWL) << "Error reading in Wl data.";
    }
    run(Facet::facet_outgoing_read(*m_state, length));
    m_timeout = false;
}

bool TransferWltoX::handlePropertyNotify(xcb_property_notify_event_t *event)
{
    if (event->window != m_request.requestor) {
        return false;
    }
    if (event->state == XCB_PROPERTY_DELETE && event->atom == m_request.property) {
        run(Facet::facet_outgoing_taken(*m_state));
    }
    return true;
}

TransferXtoWl::TransferXtoWl(xcb_atom_t selection, xcb_atom_t target, FileDescriptor fd, xcb_timestamp_t timestamp, xcb_window_t parentWindow, QObject *parent)
    : Transfer(std::move(fd), parent)
{
    // create transfer window
    xcb_connection_t *xcbConn = kwinApp()->x11Connection();
    m_window = xcb_generate_id(xcbConn);
    const uint32_t values[] = {XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY | XCB_EVENT_MASK_PROPERTY_CHANGE};
    xcb_create_window(xcbConn,
                      XCB_COPY_FROM_PARENT,
                      m_window,
                      parentWindow,
                      0, 0,
                      10, 10,
                      0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT,
                      XCB_COPY_FROM_PARENT,
                      XCB_CW_EVENT_MASK,
                      values);
    // convert selection
    xcb_convert_selection(xcbConn,
                          m_window,
                          selection,
                          target,
                          atoms->wl_selection,
                          timestamp);
}

TransferXtoWl::~TransferXtoWl()
{
    xcb_connection_t *xcbConn = kwinApp()->x11Connection();
    xcb_destroy_window(xcbConn, m_window);
}

void TransferXtoWl::timeout()
{
    // The Wayland program may read as slowly as it wants. If it is gone, writing fails.
    if (!m_notifier) {
        Transfer::timeout();
    }
}

bool TransferXtoWl::handlePropertyNotify(xcb_property_notify_event_t *event)
{
    if (event->window != m_window) {
        return false;
    }
    if (event->state == XCB_PROPERTY_NEW_VALUE && event->atom == atoms->wl_selection) {
        run(Facet::facet_incoming_changed(m_state));
    }
    return true;
}

bool TransferXtoWl::handleSelectionNotify(xcb_selection_notify_event_t *event)
{
    if (event->requestor != m_window) {
        return false;
    }
    run(Facet::facet_incoming_answer(m_state, event->property != XCB_ATOM_NONE, event->target == atoms->targets));
    return true;
}

void TransferXtoWl::run(Facet::IncomingNext next)
{
    switch (next) {
    case Facet::IncomingNext::Nothing:
        break;
    case Facet::IncomingNext::Take:
        fetch(true);
        break;
    case Facet::IncomingNext::Look:
        fetch(false);
        break;
    case Facet::IncomingNext::Write:
        write();
        break;
    case Facet::IncomingNext::WriteLater:
        if (!m_notifier) {
            m_notifier = std::make_unique<QSocketNotifier>(m_fd.get(), QSocketNotifier::Write);
            connect(m_notifier.get(), &QSocketNotifier::activated, this, &TransferXtoWl::write);
        }
        break;
    case Facet::IncomingNext::Ask:
        m_notifier.reset();
        m_property.reset();
        xcb_delete_property(kwinApp()->x11Connection(), m_window, atoms->wl_selection);
        break;
    case Facet::IncomingNext::Refused:
        qCWarning(KWIN_XWL) << "Incoming X selection conversion failed";
        endTransfer();
        break;
    case Facet::IncomingNext::TooLate:
        qCWarning(KWIN_XWL) << "Received targets too late";
        endTransfer();
        break;
    case Facet::IncomingNext::End:
        endTransfer();
        break;
    }
}

void TransferXtoWl::fetch(bool first)
{
    xcb_connection_t *xcbConn = kwinApp()->x11Connection();
    auto cookie = xcb_get_property(xcbConn,
                                   first,
                                   m_window,
                                   atoms->wl_selection,
                                   XCB_GET_PROPERTY_TYPE_ANY,
                                   0,
                                   0x1fffffff);

    xcb_get_property_reply_t *reply = xcb_get_property_reply(xcbConn, cookie, nullptr);
    if (!reply) {
        qCWarning(KWIN_XWL) << "Can't get selection property.";
        endTransfer();
        return;
    }
    const Facet::IncomingNext next = Facet::facet_incoming_arrived(m_state, xcb_get_property_value_length(reply), reply->type == atoms->incr, first);
    if (next == Facet::IncomingNext::Write) {
        m_property.reset(reply);
    } else {
        free(reply);
    }
    run(next);
}

void TransferXtoWl::write()
{
    const char *data = static_cast<const char *>(xcb_get_property_value(m_property.get()));
    ssize_t length = ::write(m_fd.get(), data + m_state.written, m_state.length - m_state.written);
    if (length == -1 && (errno == EAGAIN || errno == EINTR)) {
        // The pipe is still full of the last part
        length = 0;
    } else if (length == -1) {
        qCWarning(KWIN_XWL) << "X11 to Wayland write error on fd:" << m_fd.get();
    }
    run(Facet::facet_incoming_wrote(m_state, length));
    m_timeout = false;
}

} // namespace Xwl
} // namespace KWin

#include "moc_transfer.cpp"
