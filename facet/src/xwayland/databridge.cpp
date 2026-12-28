/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "databridge.h"
#include "clipboard.h"
#include "atoms.h"
#include "dnd.h"
#include "xwldrophandler.h"

#include <xcb/xcb_event.h>

namespace KWin
{
namespace Xwl
{

DataBridge::DataBridge()
    : m_clipboard(new Clipboard(atoms->clipboard, false, this))
    , m_dnd(new Dnd(atoms->xdnd_selection, this))
    , m_primary(new Clipboard(atoms->primary, true, this))
{
}

bool DataBridge::dispatchEvent(xcb_generic_event_t *event)
{
    if ((event->response_type & XCB_EVENT_RESPONSE_TYPE_MASK) == XCB_DESTROY_NOTIFY) {
        m_dnd->dropHandler()->windowDestroyed(reinterpret_cast<xcb_destroy_notify_event_t *>(event)->window);
        return false;
    }
    return m_clipboard->filterEvent(event) || m_dnd->filterEvent(event) || m_primary->filterEvent(event);
}

} // namespace Xwl
} // namespace KWin

#include "moc_databridge.cpp"
