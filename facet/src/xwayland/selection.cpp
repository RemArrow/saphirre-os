/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "selection.h"
#include "atoms.h"
#include "datasource.h"
#include "transfer.h"
#include "utils/pipe.h"
#include "utils/xcbutils.h"
#include "wayland/abstract_data_source.h"
#include "workspace.h"
#include "x11window.h"
#include "xwayland_logging.h"

#include <algorithm>
#include <fcntl.h>
#include <xcb/xcb_event.h>
#include <xcb/xfixes.h>

#include <QTimer>

namespace KWin
{
namespace Xwl
{

static Facet::SelectionSpecial specialTargets()
{
    return {
        .targets = atoms->targets,
        .multiple = atoms->multiple,
        .timestamp = atoms->timestamp,
        .saveTargets = atoms->save_targets,
        .deleteAtom = atoms->delete_atom,
    };
}

Selection::Selection(xcb_atom_t atom, uint16_t size, QObject *parent)
    : QObject(parent)
    , m_atom(atom)
{
    m_state.window = createWindow(size);
    const uint32_t mask = XCB_XFIXES_SELECTION_EVENT_MASK_SET_SELECTION_OWNER | XCB_XFIXES_SELECTION_EVENT_MASK_SELECTION_WINDOW_DESTROY | XCB_XFIXES_SELECTION_EVENT_MASK_SELECTION_CLIENT_CLOSE;
    xcb_xfixes_select_selection_input(kwinApp()->x11Connection(), window(), m_atom, mask);
}

xcb_window_t Selection::createWindow(uint16_t size)
{
    xcb_connection_t *xcbConn = kwinApp()->x11Connection();
    const xcb_window_t window = xcb_generate_id(xcbConn);
    const uint32_t values[] = {XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY | XCB_EVENT_MASK_PROPERTY_CHANGE};
    xcb_create_window(xcbConn,
                      XCB_COPY_FROM_PARENT,
                      window,
                      kwinApp()->x11RootWindow(),
                      0, 0,
                      size, size,
                      0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT,
                      XCB_COPY_FROM_PARENT,
                      XCB_CW_EVENT_MASK,
                      values);
    return window;
}

std::optional<QList<xcb_atom_t>> Selection::readAtoms(bool deletes, xcb_window_t window, xcb_atom_t property, xcb_atom_t type, uint32_t most)
{
    xcb_connection_t *xcbConn = kwinApp()->x11Connection();
    const xcb_get_property_cookie_t cookie = xcb_get_property(xcbConn, deletes, window, property, type, 0, most);
    const std::unique_ptr<xcb_get_property_reply_t, decltype(&free)> reply(xcb_get_property_reply(xcbConn, cookie, nullptr), &free);
    if (!reply || reply->type != XCB_ATOM_ATOM || reply->format != 32) {
        qCDebug(KWIN_XWL) << (reply ? "Wrong reply type" : "Failed to get selection property");
        return std::nullopt;
    }
    const auto *first = static_cast<const xcb_atom_t *>(xcb_get_property_value(reply.get()));
    return QList<xcb_atom_t>(first, first + reply->value_len);
}

bool Selection::x11ClientsCanAccessSelection()
{
    return qobject_cast<X11Window *>(workspace()->activeWindow()) != nullptr;
}

bool Selection::ownsDataSource(AbstractDataSource *dataSource) const
{
    return dataSource && m_xSource.get() == dataSource;
}

bool Selection::handleXfixesNotify(xcb_xfixes_selection_notify_event_t *event)
{
    if (event->window != window() || event->selection != m_atom) {
        return false;
    }
    switch (Facet::facet_selection_owned(m_state, event->owner, event->timestamp)) {
    case Facet::SelectionNews::Claimed:
        selectionClaimed();
        break;
    case Facet::SelectionNews::Disowned:
        selectionDisowned();
        break;
    case Facet::SelectionNews::Nothing:
        break;
    }
    return true;
}

bool Selection::filterEvent(xcb_generic_event_t *event)
{
    switch (event->response_type & XCB_EVENT_RESPONSE_TYPE_MASK) {
    case XCB_SELECTION_NOTIFY:
        return handleSelectionNotify(reinterpret_cast<xcb_selection_notify_event_t *>(event));
    case XCB_PROPERTY_NOTIFY:
        return handlePropertyNotify(reinterpret_cast<xcb_property_notify_event_t *>(event));
    case XCB_SELECTION_REQUEST:
        return handleSelectionRequest(reinterpret_cast<xcb_selection_request_event_t *>(event));
    case XCB_CLIENT_MESSAGE:
        return handleClientMessage(reinterpret_cast<xcb_client_message_event_t *>(event));
    default:
        if (event->response_type == Xcb::Extensions::self()->fixesSelectionNotifyEvent()) {
            return handleXfixesNotify(reinterpret_cast<xcb_xfixes_selection_notify_event_t *>(event));
        }
        return false;
    }
}

void Selection::sendSelectionNotify(xcb_selection_request_event_t *event, bool success)
{
    // Every X11 event is 32 bytes (see man xcb_send_event), so XCB will copy
    // 32 unconditionally. Use a union to ensure we don't disclose stack memory.
    union {
        xcb_selection_notify_event_t notify;
        char buffer[32];
    } u{};
    static_assert(sizeof(u.notify) < 32, "wouldn't need the union otherwise");
    u.notify.response_type = XCB_SELECTION_NOTIFY;
    u.notify.sequence = 0;
    u.notify.time = event->time;
    u.notify.requestor = event->requestor;
    u.notify.selection = event->selection;
    u.notify.target = event->target;
    u.notify.property = success ? event->property : xcb_atom_t(XCB_ATOM_NONE);

    xcb_connection_t *xcbConn = kwinApp()->x11Connection();
    xcb_send_event(xcbConn, 0, event->requestor, XCB_EVENT_MASK_NO_EVENT, (const char *)&u);
}

void Selection::setWlSource(AbstractDataSource *source)
{
    if (m_waylandSource == source) {
        return;
    }

    m_waylandSource = source;
    if (source) {
        m_xSource.reset();
    }
    if (uint32_t owner, time; Facet::facet_selection_give(m_state, source, owner, time)) {
        xcb_set_selection_owner(kwinApp()->x11Connection(), owner, m_atom, time);
        // An X program may ask as soon as it has the focus, over a connection of its own. If this still waited for the event
        // loop to send it, as in KWin's original, the X server could hear the program first, and refuse or ask the old owner.
        xcb_flush(kwinApp()->x11Connection());
    }
}

void Selection::requestTargets()
{
    Facet::facet_selection_ask(m_state);
    // will lead to a selection request event for the new owner
    xcb_convert_selection(kwinApp()->x11Connection(), window(), m_atom, atoms->targets, atoms->wl_selection, m_state.since);
}

bool Selection::handleSelectionRequest(xcb_selection_request_event_t *event)
{
    if (event->selection != m_atom || event->owner != window()) {
        return false;
    }

    const auto answer = [event](xcb_atom_t type, uint32_t length, const void *data) {
        xcb_change_property(kwinApp()->x11Connection(), XCB_PROP_MODE_REPLACE, event->requestor, event->property, type, 32, length, data);
    };
    bool success = true;
    switch (Facet::facet_selection_reply(event->target, specialTargets(), x11ClientsCanAccessSelection(), m_waylandSource)) {
    case Facet::SelectionReply::Targets: {
        const QStringList mimeTypes = m_waylandSource->mimeTypes();
        QList<xcb_atom_t> targets;
        targets.reserve(mimeTypes.size() + 2);
        targets << atoms->timestamp << atoms->targets;
        for (const QString &mimeType : mimeTypes) {
            targets.append(Xcb::mimeTypeToAtom(mimeType));
        }
        answer(XCB_ATOM_ATOM, targets.size(), targets.constData());
        break;
    }
    case Facet::SelectionReply::Timestamp:
        answer(XCB_ATOM_INTEGER, 1, &m_state.since);
        break;
    case Facet::SelectionReply::Data:
        if (startTransferToX(event)) {
            // It says itself when the data is there
            return true;
        }
        success = false;
        break;
    case Facet::SelectionReply::Yes:
        break;
    case Facet::SelectionReply::No:
        success = false;
        break;
    }
    sendSelectionNotify(event, success);
    return true;
}

bool Selection::handleSelectionNotify(xcb_selection_notify_event_t *event)
{
    if (event->selection != m_atom) {
        return false;
    }

    if (event->target == atoms->targets && handleSelectionTargets(event)) {
        return true;
    }

    // A transfer can be removed from the m_xToWlTransfers list while processing a SelectionNotify event,
    // so avoid iterating directly on m_xToWlTransfers.
    const auto xToWlTransfers = m_xToWlTransfers;
    for (TransferXtoWl *transfer : xToWlTransfers) {
        if (transfer->handleSelectionNotify(event)) {
            return true;
        }
    }
    return false;
}

bool Selection::handlePropertyNotify(xcb_property_notify_event_t *event)
{
    // A transfer can be removed from the corresponding list while processing a PropertyNotify event,
    // so avoid iterating directly on m_xToWlTransfers and m_wlToXTransfers.
    const auto handles = [event](Transfer *transfer) {
        return transfer->handlePropertyNotify(event);
    };
    const auto xToWlTransfers = m_xToWlTransfers;
    const auto wlToXTransfers = m_wlToXTransfers;
    return std::ranges::any_of(xToWlTransfers, handles) || std::ranges::any_of(wlToXTransfers, handles);
}

bool Selection::handleSelectionTargets(xcb_selection_notify_event_t *event)
{
    if (event->requestor != window()) {
        return false;
    }
    if (event->property == XCB_ATOM_NONE || !Facet::facet_selection_is_answer(m_state, event->time)) {
        return true;
    }

    const auto targets = readAtoms(true, window(), atoms->wl_selection, XCB_GET_PROPERTY_TYPE_ANY);
    if (!targets) {
        return true;
    }
    QStringList mimeTypes;
    for (const xcb_atom_t atom : *targets) {
        if (!Facet::facet_selection_is_no_type(specialTargets(), atom)) {
            mimeTypes += Xcb::atomToMimeTypes(atom);
        }
    }
    targetsReceived(mimeTypes);
    return true;
}

template<typename T>
T *Selection::follow(QList<T *> &transfers, T *transfer)
{
    transfers.append(transfer);
    connect(transfer, &Transfer::finished, this, [this, &transfers, transfer]() {
        transfer->deleteLater();
        transfers.removeOne(transfer);
        if (m_xToWlTransfers.isEmpty() && m_wlToXTransfers.isEmpty()) {
            m_timeoutTransfers.reset();
        }
    });
    if (!m_timeoutTransfers) {
        m_timeoutTransfers = std::make_unique<QTimer>();
        connect(m_timeoutTransfers.get(), &QTimer::timeout, this, &Selection::timeoutTransfers);
        m_timeoutTransfers->start(5000);
    }
    return transfer;
}

void Selection::startTransferToWayland(const QString &mimeType, FileDescriptor fd)
{
    Q_ASSERT(m_xSource);
    const xcb_atom_t mimeAtom = Xcb::mimeTypeToAtom(mimeType);
    if (mimeAtom == XCB_ATOM_NONE) {
        qCDebug(KWIN_XWL) << "Sending X11 clipboard to Wayland failed: unsupported MIME.";
        return;
    }

    if (fcntl(fd.get(), F_SETFL, O_NONBLOCK) == -1) {
        qCWarning(KWIN_XWL) << "Failed to set O_NONBLOCK flag for the write endpoint of an X11 to Wayland transfer pipe:" << strerror(errno);
    }

    follow(m_xToWlTransfers, new TransferXtoWl(m_atom, mimeAtom, std::move(fd), m_state.since, window(), this));
}

bool Selection::startTransferToX(xcb_selection_request_event_t *event)
{
    Q_ASSERT(m_waylandSource);

    const auto targets = Xcb::atomToMimeTypes(event->target);
    if (targets.isEmpty()) {
        qCDebug(KWIN_XWL) << "Unknown selection atom. Ignoring request.";
        return false;
    }

    const QStringList available = m_waylandSource->mimeTypes();
    const auto mimeType = std::ranges::find_if(targets, [&available](const QString &target) {
        return available.contains(target);
    });
    if (mimeType == targets.end() || mimeType->isEmpty()) {
        return false;
    }

    std::optional<Pipe> pipe = Pipe::create(O_CLOEXEC);
    if (!pipe) {
        qCWarning(KWIN_XWL) << "Pipe failed, not sending selection:" << strerror(errno);
        return false;
    }

    if (fcntl(pipe->readEndpoint.get(), F_SETFL, O_NONBLOCK) == -1) {
        qCWarning(KWIN_XWL) << "Failed to set O_NONBLOCK flag for the read endpoint of a Wayland to X11 transfer pipe:" << strerror(errno);
    }

    m_waylandSource->requestData(*mimeType, std::move(pipe->writeEndpoint));

    follow(m_wlToXTransfers, new TransferWltoX(*event, std::move(pipe->readEndpoint), this))->startTransferFromSource();
    return true;
}

void Selection::timeoutTransfers()
{
    // A transfer can be removed from the corresponding list on timeout, so avoid iterating directly
    // on m_xToWlTransfers and m_wlToXTransfers.

    const auto xToWlTransfers = m_xToWlTransfers;
    const auto wlToXTransfers = m_wlToXTransfers;
    std::ranges::for_each(xToWlTransfers, &Transfer::timeout);
    std::ranges::for_each(wlToXTransfers, &Transfer::timeout);
}

} // namespace Xwl
} // namespace KWin

#include "moc_selection.cpp"
